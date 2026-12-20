use std::collections::HashSet;

use steel_core::chat::{Chat, ChatLike, ChatState, ConnectionStatus, Message, MessageType};
use steel_core::ipc::updater::UpdateState;
use steel_core::ipc::{client::CoreClient, server::AppMessageIn, server::SettingsPatch};
use steel_core::settings::NotificationParams;

use eframe::egui;
use steel_core::string_utils::UsernameString;
use tokio::sync::mpsc::UnboundedSender;

use crate::core::settings::Settings;
use crate::gui::chat::username_autocomplete::UsernameCache;
use crate::gui::HIGHLIGHTS_TAB_NAME;

use super::HIGHLIGHTS_SEPARATOR;
use crate::gui::widgets::connection_indicator::ConnectionIndicator;

mod window_attention;
use window_attention::WindowAttention;

#[derive(Debug, Clone)]
pub struct ReportDialogState {
    pub username: String,
    pub chat_name: String,
    pub reason: String,
    pub just_opened: bool,
}

#[derive(Debug)]
pub struct UIState {
    pub connection: ConnectionStatus,
    pub connection_progress: Vec<String>,
    pub settings: Settings,
    chats: Vec<Chat>,
    pub active_chat_tab_name: String,

    pub core: CoreClient,

    pub update_state: UpdateState,
    pub sound_player: crate::core::sound::SoundPlayerHandle,
    pub original_exe_path: Option<std::path::PathBuf>,

    pub detached_chats: HashSet<String>,

    #[cfg(feature = "glass")]
    pub glass: glass::Glass,

    pub highlights: HashSet<String>,

    pub connection_indicator: ConnectionIndicator,
    pub window_attention: WindowAttention,

    pub report_dialog: Option<ReportDialogState>,

    pub own_username: Option<String>,

    pub username_cache: UsernameCache,
}

impl UIState {
    pub fn new(
        app_queue_handle: UnboundedSender<AppMessageIn>,
        settings: Settings,
        original_exe_path: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            connection: ConnectionStatus::default(),
            connection_progress: Vec::new(),
            settings,
            chats: Vec::new(),
            active_chat_tab_name: String::new(),
            core: CoreClient::new(app_queue_handle),
            update_state: UpdateState::default(),
            sound_player: crate::core::sound::SoundPlayerHandle::spawn(),
            original_exe_path,

            detached_chats: HashSet::new(),

            #[cfg(feature = "glass")]
            glass: glass::Glass::default(),

            highlights: HashSet::new(),

            connection_indicator: ConnectionIndicator::default(),
            window_attention: WindowAttention::default(),

            report_dialog: None,

            own_username: None,

            username_cache: UsernameCache::default(),
        }
    }

    pub fn chats(&self) -> &Vec<Chat> {
        &self.chats
    }

    pub fn chats_mut(&mut self) -> &mut Vec<Chat> {
        &mut self.chats
    }

    fn index_username(&mut self, message: &Message) {
        self.username_cache.add(message);
    }

    pub fn name_to_chat(&self, name: &str) -> Option<usize> {
        for (idx, chat) in self.chats.iter().enumerate() {
            if chat.chat_key.as_str() == name {
                return Some(idx);
            }
        }
        None
    }

    pub fn update_settings(&mut self, settings: &Settings) {
        let detached_chat_windows =
            std::mem::take(&mut self.settings.application.detached_chat_windows);
        self.settings = settings.clone();
        self.settings.application.detached_chat_windows = detached_chat_windows;
        self.update_highlights(
            &self
                .settings
                .notifications
                .highlights
                .words
                .join(HIGHLIGHTS_SEPARATOR),
        );
    }

    pub fn apply_settings_patch(&mut self, patch: SettingsPatch) {
        match patch {
            SettingsPatch::UserIgnored(username) => {
                if !self.settings.chat.ignored_users.contains(&username) {
                    self.settings.chat.ignored_users.push(username);
                }
            }
            SettingsPatch::UserUnignored(username) => {
                self.settings.chat.ignored_users.retain(|u| u != &username);
            }
            SettingsPatch::AutojoinAdded(channel) => {
                self.settings.chat.autojoin.push(channel);
            }
            SettingsPatch::AutojoinRemoved(channel) => {
                self.settings.chat.autojoin.retain(|s| s != &channel);
            }
            SettingsPatch::ThemeChanged {
                theme,
                follow_system_theme,
            } => {
                self.settings.ui.theme = theme;
                self.settings.ui.follow_system_theme = follow_system_theme;
            }
        }
    }

    pub fn update_highlights(&mut self, words: &str) {
        let trimmed_words: Vec<String> = words
            .trim()
            .split(HIGHLIGHTS_SEPARATOR)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();

        self.highlights = trimmed_words.iter().map(|el| el.to_lowercase()).collect();

        self.settings.notifications.highlights.words = trimmed_words;
    }

    pub fn active_chat(&self) -> Option<&Chat> {
        self.find_chat(&self.active_chat_tab_name)
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.connection, ConnectionStatus::Connected)
    }

    pub fn is_disconnected(&self) -> bool {
        matches!(
            self.connection,
            ConnectionStatus::Disconnected { .. } | ConnectionStatus::Scheduled(..)
        )
    }

    pub fn add_new_chat(&mut self, name: String, switch_to_chat: bool) -> Option<&Chat> {
        self.chats.push(Chat::new(&name));
        if let Some(chat) = self.chats.last() {
            if switch_to_chat {
                self.active_chat_tab_name = chat.chat_key.as_str().to_owned();
            }
        }
        self.chats.last()
    }

    pub fn chat_count(&self) -> usize {
        self.chats.len()
    }

    pub fn is_active_tab(&self, target: &str) -> bool {
        self.active_chat_tab_name == target
    }

    pub fn set_chat_state(&mut self, target: &str, state: ChatState) {
        if let Some(ch) = self.find_chat_mut(&target.normalize()) {
            ch.set_state(state)
        }
    }

    fn is_detached_window_focused(&self, ctx: &egui::Context, chat_key: &str) -> bool {
        self.is_detached(chat_key)
            && ctx.input(|i| {
                i.raw
                    .viewports
                    .get(&crate::gui::chat::detached::viewport_id(chat_key))
                    .is_some_and(|v| v.focused.unwrap_or(false))
            })
    }

    #[allow(unused_variables)] // glass
    fn detect_message_highlights(&self, normalized_chat_name: &str, message: &mut Message) {
        #[allow(unused_mut)] // glass
        let mut current_username = self
            .own_username
            .as_ref()
            .or(Some(&self.settings.chat.irc.username));

        #[cfg(feature = "glass")]
        if self
            .glass
            .is_username_highlight_suppressed(normalized_chat_name, message)
        {
            current_username = None;
        }

        if message.r#type != MessageType::System {
            message.detect_highlights(&self.highlights, current_username);
        }
    }

    pub fn push_chat_message(&mut self, target: &str, mut message: Message, ctx: &egui::Context) {
        let normalized = target.normalize();
        let is_tab_active =
            self.is_active_tab(&normalized) || self.is_detached_window_focused(ctx, &normalized);
        let is_system_message = matches!(message.r#type, MessageType::System);

        self.detect_message_highlights(&normalized, &mut message);

        let mut should_rename_chat = false;
        if let Some(chat) = self.find_chat_mut(&normalized) {
            message.id = Some(chat.next_seq());
            if chat.name != target && !is_system_message {
                chat.name = target.to_string();
                should_rename_chat = true;
            }
            chat.push(message.clone(), is_tab_active);
            self.index_username(&message);
        }

        if should_rename_chat {
            self.core.update_window_title();
        }

        self.maybe_notify(ctx, &message, &normalized);

        if message.is_highlight {
            message.set_original_chat(target);
            if let Some(highlights) = self.find_chat_mut(HIGHLIGHTS_TAB_NAME) {
                highlights.push(message, false);
            }
        }
    }

    pub fn push_missed_messages(
        &mut self,
        target: &str,
        mut messages: Vec<Message>,
        ctx: &egui::Context,
    ) {
        if messages.is_empty() {
            return;
        }
        let normalized = target.normalize();
        let is_tab_active =
            self.is_active_tab(&normalized) || self.is_detached_window_focused(ctx, &normalized);

        for message in messages.iter_mut() {
            self.detect_message_highlights(&normalized, message);
        }

        let batch_len = messages.len();
        let mut highlight_copies;
        let last_inserted;
        {
            for message in &messages {
                self.index_username(message);
            }

            let Some(chat) = self.find_chat_mut(&normalized) else {
                return;
            };
            let insert_pos = chat.insert_missed_messages(messages);
            if is_tab_active {
                chat.mark_as_read();
            }

            highlight_copies = chat
                .messages
                .iter()
                .skip(insert_pos)
                .take(batch_len)
                .filter(|message| message.is_highlight)
                .cloned()
                .collect::<Vec<Message>>();
            last_inserted = chat.messages.get(insert_pos + batch_len - 1).cloned();
        }
        for message in highlight_copies.iter_mut() {
            message.set_original_chat(target);
        }

        // notify at most once per batch
        let notification_trigger =
            highlight_copies
                .first()
                .cloned()
                .or_else(|| match normalized.is_person() {
                    true => last_inserted,
                    false => None,
                });
        if let Some(message) = notification_trigger {
            self.maybe_notify(ctx, &message, &normalized);
        }

        if let Some(highlights_tab) = self.find_chat_mut(HIGHLIGHTS_TAB_NAME) {
            for message in highlight_copies {
                highlights_tab.push(message, false);
            }
        }
    }

    pub fn insert_older_messages(&mut self, target: &str, mut messages: Vec<Message>) -> usize {
        if messages.is_empty() {
            return 0;
        }
        let normalized = target.normalize();

        // only done for display purposes (no double highlighting happens)
        for message in messages.iter_mut() {
            self.detect_message_highlights(&normalized, message);
        }

        let inserted = messages.len();

        for message in &messages {
            self.index_username(message);
        }

        let Some(chat) = self.find_chat_mut(&normalized) else {
            return 0;
        };
        chat.insert_older_messages(messages);

        inserted
    }

    pub fn maybe_notify(
        &mut self,
        ctx: &egui::Context,
        message: &Message,
        normalized_chat_name: &str,
    ) {
        let is_window_focused =
            ctx.input(|i| i.raw.viewports.values().any(|v| v.focused.unwrap_or(false)));
        let is_system_message = message.r#type == MessageType::System;
        let is_own_message = message.username.is_same_username(
            self.own_username
                .as_ref()
                .unwrap_or(&self.settings.chat.irc.username),
        );
        let outcome = self.settings.notifications.evaluate(&NotificationParams {
            is_private_message: normalized_chat_name.is_person(),
            is_message_highlighted: message.is_highlight,
            is_window_focused,
            is_sound_configured: self.settings.notifications.highlights.sound.is_some(),
            is_system_message,
            is_own_message,
        });

        if outcome.flash_window {
            self.window_attention
                .request(ctx, self.settings.notifications.notification_style.clone());
        }

        if outcome.play_sound {
            if let Some(sound) = &self.settings.notifications.highlights.sound {
                self.sound_player.play(sound);
            }
        }
    }

    pub fn validate_reference(
        &self,
        chat_name: &str,
        message_seq: steel_core::chat::MessageSeq,
    ) -> bool {
        self.find_chat(chat_name)
            .is_some_and(|c| c.message_by_seq(message_seq).is_some())
    }

    pub fn remove_chat(&mut self, target: String) {
        let normalized = target.normalize();
        let is_active_chat = self.is_active_tab(&normalized);

        if let Some(pos) = self.name_to_chat(&normalized) {
            self.chats.remove(pos);
        }
        self.detached_chats.remove(&normalized);
        self.settings
            .application
            .detached_chat_windows
            .remove(&normalized);

        if is_active_chat {
            self.switch_to_first_chat();
        }
    }

    pub fn switch_to_first_chat(&mut self) {
        let first_attached_chat = self
            .chats
            .iter()
            .map(|chat| chat.chat_key.as_str())
            .find(|key| !self.detached_chats.contains(*key))
            .map(|key| key.to_owned());
        match first_attached_chat {
            Some(key) => self.active_chat_tab_name = key,
            None => self.active_chat_tab_name.clear(),
        }
    }

    pub fn is_detached(&self, chat_key: &str) -> bool {
        self.detached_chats.contains(chat_key)
    }

    pub fn detach_chat(&mut self, chat_key: &str) {
        self.detached_chats.insert(chat_key.to_owned());
        self.settings
            .application
            .detached_chat_windows
            .entry(chat_key.to_owned())
            .or_default();
        if self.is_active_tab(chat_key) {
            self.switch_to_first_chat();
        }
    }

    pub fn reattach_chat(&mut self, chat_key: &str) {
        self.detached_chats.remove(chat_key);
        self.settings
            .application
            .detached_chat_windows
            .remove(chat_key);
    }

    pub fn repaint_detached_windows(&self, ctx: &egui::Context) {
        for chat_key in &self.detached_chats {
            ctx.request_repaint_of(crate::gui::chat::detached::viewport_id(chat_key));
        }
    }

    pub fn clear_chat(&mut self, target: &str) {
        if let Some(chat) = self.find_chat_mut(target) {
            chat.clear();
        }
    }

    pub fn has_chat(&self, target: &str) -> bool {
        self.find_chat(&target.normalize()).is_some()
    }

    pub fn find_chat(&self, target: &str) -> Option<&Chat> {
        self.chats.iter().find(|ch| ch.chat_key.as_str() == target)
    }

    pub fn find_chat_mut(&mut self, target: &str) -> Option<&mut Chat> {
        self.chats
            .iter_mut()
            .find(|ch| ch.chat_key.as_str() == target)
    }

    #[cfg(feature = "glass")]
    pub fn update_glass_settings(&mut self, settings: glass::config::GlassSettings) {
        self.glass.set_settings(settings);
    }

    pub fn update_window_attention(&mut self, ctx: &egui::Context) {
        self.window_attention
            .check_timeout(ctx, &self.settings.notifications);
        self.window_attention.on_focus_changed(ctx);
    }
}
