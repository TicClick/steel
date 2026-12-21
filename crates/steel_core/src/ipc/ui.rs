use std::error::Error;

use crate::chat::ConnectionStatus;
use crate::chat::{ChatState, Message, MessageSeq};
use crate::ipc::server::{ConnectionDetails, SettingsPatch};
use crate::ipc::updater::UpdateState;
use crate::settings::Settings;

#[derive(Debug)]
pub enum UIMessageIn {
    SettingsChanged(Box<Settings>),
    SettingsPatched(SettingsPatch),
    ConnectionStatusChanged(ConnectionStatus),
    ConnectionProgress(String),
    ConnectionActivity,
    NewSystemMessage {
        target: String,
        message: Message,
    },
    NewMessageReceived {
        target: String,
        message: Message,
    },
    MissedMessagesReceived {
        target: String,
        messages: Vec<Message>,
    },
    OlderMessagesReceived {
        target: String,
        messages: Vec<Message>,
    },
    NewServerMessageReceived(String),
    NewChatStateReceived {
        target: String,
        state: ChatState,
    },
    NewChatRequested {
        target: String,
        switch: bool,
    },
    WindowTitleRefreshRequested,
    ChatSwitchRequested(String, Option<MessageSeq>),
    ChatClosed(String),
    ChatCleared(String),
    ChatModeratorAdded(String),
    UserSilenced {
        user_ids: Vec<u32>,
    },
    UIUserMentionRequested(String),
    UsageWindowRequested,
    ChatFilterRequested,
    UpdateStateChanged(UpdateState),
    BackendError {
        error: Box<dyn Error + Send + Sync>,
        is_fatal: bool,
    },

    // Pass raw settings to avoid depending on the glass module.
    GlassSettingsChanged {
        settings_data_yaml: String,
    },

    ReportDialogRequested {
        username: String,
        chat_name: String,
    },

    OwnUsernameChanged(String),
    ConnectionDetailsChanged(ConnectionDetails),

    Shutdown,
}
