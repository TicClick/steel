use futures::{SinkExt, StreamExt};
use rosu_v2::model::chat::ChannelType;

use steel_core::{
    chat::{ChatType, ConnectionStatus},
    ipc::server::{AppMessageIn, ChatEvent, ConnectionDetails},
};
use tokio::sync::mpsc::UnboundedSender;
use tokio_tungstenite::{
    tungstenite::{Message, Utf8Bytes},
    WebSocketStream,
};

use crate::core::http::{
    api::{
        messages::{backfill_missed_messages, convert_message, register_user, resolve_username},
        Client,
    },
    send_progress,
    websocket::{ChatMessageNewData, EventType, GeneralWebsocketEvent},
    APISettings,
};

pub(super) enum SessionEnd {
    Shutdown,
    AuthFailure,
    ConnectionLost,
}

enum TextMessageOutcome {
    Ready,
    Logout,
    Nothing,
}

async fn fetch_initial_data(
    tx: &UnboundedSender<AppMessageIn>,
    client: &Client,
) -> (Option<String>, Option<u32>) {
    let mut own_username = None;
    let mut own_user_id = None;

    match client.own_data().await {
        Ok(user) => {
            log::info!("Logged in as: {} (ID: {})", user.username, user.user_id);
            own_username = Some(user.username.clone().into_string());
            own_user_id = Some(user.user_id);

            tx.send(AppMessageIn::own_username_detected(
                user.username.to_string(),
            ))
            .unwrap_or_else(|e| log::error!("Failed to send own username: {e}"));
        }
        Err(e) => {
            log::error!("Failed to fetch own user data: {e}");
        }
    }

    match client.chat_channels().await {
        Ok(channels) => {
            log::info!("Fetched {} existing channels", channels.len());
            for channel in channels.iter() {
                client.insert_channel(channel);
                if let Some(last_message_id) = channel.last_message_id {
                    client
                        .message_ranges()
                        .anchor(channel.channel_id, last_message_id);
                }
            }

            for channel in channels {
                let channel_type = match channel.channel_type {
                    ChannelType::Private => ChatType::Person,
                    ChannelType::Public => ChatType::Channel,
                    _ => {
                        log::error!(
                            "Unrecognized channel type: {:?} (fetch_initial_data)",
                            channel
                        );
                        ChatType::Channel
                    }
                };
                tx.send(AppMessageIn::channel_joined(channel.name, channel_type))
                    .unwrap_or_else(|e| log::error!("Failed to send channel join: {e}"));
            }
        }
        Err(e) => {
            log::error!("Failed to fetch existing channels: {e}");
        }
    }

    (own_username, own_user_id)
}

async fn run_keepalive(tx: &UnboundedSender<AppMessageIn>, client: &Client) {
    match client.chat_keepalive().await {
        Ok(silences) => {
            if !silences.is_empty() {
                tx.send(AppMessageIn::Chat(ChatEvent::UserSilenced(silences)))
                    .unwrap_or_else(|e| log::error!("Failed to send silences: {e}"));
            }
        }
        Err(e) => log::error!("Failed to send keepalive: {e}"),
    }
}

pub(super) async fn run_session(
    mut ws: WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    tx: &UnboundedSender<AppMessageIn>,
    settings: &APISettings,
    client: &Client,
    refresh_attempted: &mut bool,
) -> SessionEnd {
    let mut shutdown_interval = tokio::time::interval(std::time::Duration::from_millis(100));
    let mut keepalive_interval = tokio::time::interval(std::time::Duration::from_secs(30));

    loop {
        if client.is_shutdown_requested() {
            log::info!("WS: Shutdown requested, closing connection gracefully");
            if let Err(e) = ws.send(Message::Close(None)).await {
                log::error!("Failed to send close frame: {e}");
            }
            return SessionEnd::Shutdown;
        }

        tokio::select! {
            _ = shutdown_interval.tick() => {
                continue;
            }

            _ = keepalive_interval.tick() => {
                run_keepalive(tx, client).await;
            }

            msg_result = ws.next() => {
                let Some(msg) = msg_result else {
                    log::info!("WS: Stream ended");
                    return SessionEnd::ConnectionLost;
                };

                let utcnow = chrono::Utc::now();

                tx.send(AppMessageIn::connection_activity())
                    .unwrap_or_else(|e| log::error!("Failed to send activity: {e}"));

                match msg {
                    Err(e) => {
                        let error_msg = e.to_string();
                        log::error!("WS: received error from the server, leaving: {error_msg}");

                        return match super::is_auth_error(&error_msg) {
                            true => SessionEnd::AuthFailure,
                            false => SessionEnd::ConnectionLost,
                        };
                    }

                    Ok(msg) => match msg {
                        Message::Text(t) => {
                            match handle_text_message(t, tx, client).await {
                                TextMessageOutcome::Ready => {
                                    *refresh_attempted = false;

                                    send_progress(tx, "authenticated, fetching account information");
                                    let (username, user_id) = fetch_initial_data(tx, client).await;

                                    if let (Some(ref username), Some(user_id)) = (username, user_id) {
                                        client.set_own_user(username.clone(), user_id);
                                    }

                                    let chat_start = serde_json::to_string(&GeneralWebsocketEvent::new(
                                        EventType::ChatStart,
                                    ))
                                    .unwrap();
                                    if let Err(e) = ws.send(Message::Text(chat_start.into())).await {
                                        log::error!("Failed to send chat.start: {e}");
                                    } else {
                                        log::info!("Sent chat.start message");
                                    }

                                    // Only send this after fetching information about oneself to avoid cache misses
                                    // and errors caused by queued join-on-connect requests.
                                    tx.send(AppMessageIn::connection_changed(
                                        ConnectionStatus::Connected,
                                    ))
                                        .unwrap_or_else(|e| log::error!("Failed to send connection status: {e}"));

                                    tx.send(AppMessageIn::connection_details_changed(
                                        ConnectionDetails::API {
                                            server: settings.ws_base_uri.clone(),
                                            token_expires_at: client.get_token_expires_at(),
                                            refresh_token_expires_at: client.get_refresh_token_expires_at(),
                                        },
                                    ))
                                        .unwrap_or_else(|e| log::error!("Failed to send connection details: {e}"));

                                    run_keepalive(tx, client).await;

                                    backfill_missed_messages(tx, client).await;
                                }

                                TextMessageOutcome::Logout => {
                                    return SessionEnd::AuthFailure;
                                }

                                TextMessageOutcome::Nothing => {}
                            }
                        }

                        Message::Ping(_) => {
                            run_keepalive(tx, client).await;
                        }

                        Message::Pong(_) => {}

                        Message::Close(frame) => {
                            log::info!("WS: Server closed connection: {frame:?}");
                            return SessionEnd::ConnectionLost;
                        }

                        _ => log::debug!("[{utcnow}] WS: unknown message {msg:?}"),
                    },
                }
            }
        }
    }
}

async fn handle_text_message(
    t: Utf8Bytes,
    tx: &UnboundedSender<AppMessageIn>,
    client: &Client,
) -> TextMessageOutcome {
    log::debug!("WS message arrived: {}", t.as_str());
    let evt: GeneralWebsocketEvent = match serde_json::from_str(t.as_str()) {
        Ok(e) => e,
        Err(e) => {
            log::error!("Failed to parse websocket event: {e}");
            log::error!("Unparsed event: {}", t.as_str());
            return TextMessageOutcome::Nothing;
        }
    };

    if let Some(error_msg) = evt.error {
        log::error!("WebSocket error: {error_msg}");
        if !error_msg.contains("authentication failed") {
            tx.send(AppMessageIn::ui_show_error(
                Box::new(std::io::Error::other(error_msg)),
                false,
            ))
            .unwrap_or_else(|e| log::error!("Failed to send error: {e}"));
        }
        return TextMessageOutcome::Nothing;
    }

    let mut outcome = TextMessageOutcome::Nothing;
    match evt.event {
        Some(EventType::ChatMessageNew) => {
            if let Some(data) = evt.data {
                match serde_json::from_value::<ChatMessageNewData>(data) {
                    Ok(chat_update) => {
                        for user in chat_update.users.iter() {
                            register_user(client, tx, user);
                        }

                        for message in chat_update.messages {
                            if client
                                .message_ranges()
                                .is_seen(message.channel_id, message.message_id)
                            {
                                continue;
                            }
                            client
                                .message_ranges()
                                .observe(message.channel_id, message.message_id);

                            let username = resolve_username(client, &message);

                            let target = match client.get_or_fetch_channel(message.channel_id).await
                            {
                                Ok(channel) => channel.name,
                                Err(e) => {
                                    log::error!(
                                        "Failed to read information about a channel #{}: {}",
                                        message.channel_id,
                                        e
                                    );
                                    format!("(id={})", message.channel_id)
                                }
                            };

                            let msg = convert_message(client, &message, &username);

                            tx.send(AppMessageIn::chat_message_received(target, msg))
                                .unwrap_or_else(|e| log::error!("Failed to send message: {e}"));
                        }
                    }
                    Err(e) => log::error!("Failed to parse chat message: {e}"),
                }
            }
        }

        Some(EventType::ConnectionReady) => {
            log::info!("WebSocket connection ready");
            outcome = TextMessageOutcome::Ready;
        }

        Some(EventType::ChatChannelJoin) => log::info!("Received join event from server"),
        Some(EventType::ChatChannelPart) => log::info!("Received part event from server"),

        Some(EventType::Logout) => {
            log::warn!("Received logout event from server - authentication failure");
            outcome = TextMessageOutcome::Logout;
        }

        Some(EventType::New) => {
            if let Some(data) = evt.data {
                log::debug!("New notification received: {data}");
            }
        }

        Some(EventType::Read) => {
            // Read notifications - no action needed.
        }

        Some(EventType::ChatStart) | Some(EventType::ChatStop) => {
            // Client-side events, should not be received from server.
            log::warn!("Received client-side event from server: {:?}", evt.event);
        }

        None => {
            // No event type - this might be just an error response.
            log::warn!("Received message without event type");
        }
    }

    outcome
}
