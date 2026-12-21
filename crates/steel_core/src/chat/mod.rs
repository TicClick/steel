pub mod irc;
pub mod links;

use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::hash::Hash;

use crate::string_utils::{ChatKey, UsernameKey, UsernameString};

use super::DATETIME_FORMAT_WITH_TZ;
pub use links::MessageChunk;

pub type MessageSeq = i64;

#[derive(Clone, Debug, Hash, PartialEq)]
pub enum MessageType {
    Text,
    Action,
    System,
}

#[derive(Clone, Debug)]
pub struct User {
    pub id: i32,
    pub name: String,
}

#[derive(Clone, Debug, Hash)]
pub struct Message {
    pub time: chrono::DateTime<chrono::Local>,
    pub r#type: MessageType,
    pub username: UsernameKey,
    pub username_display: String,
    pub text: String,

    // Cached lowercase version for performance
    pub text_lowercase: String,
    // Cached "HH:MM:SS" -- the chat view shows it on every repaint
    pub time_formatted: String,

    // Chat-oriented metadata, which is only used by UI.
    pub chunks: Option<Vec<MessageChunk>>,
    pub id: Option<MessageSeq>,
    pub is_highlight: bool,
    pub user_id: Option<u32>,
    pub is_silenced: bool,

    pub original_chat: Option<String>,
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub enum ChatType {
    Channel,
    Person,
    System,
}

impl fmt::Display for ChatType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                ChatType::Channel => "channel",
                ChatType::Person => "person",
                ChatType::System => "system",
            }
        )
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.time.format(DATETIME_FORMAT_WITH_TZ)).and_then(|_| match self.r#type {
            MessageType::Text => {
                write!(f, " <{}> {}", self.username_display, self.text)
            }
            MessageType::Action => {
                write!(f, " * {} {}", self.username_display, self.text)
            }
            MessageType::System => {
                write!(f, " {}", self.text)
            }
        })
    }
}

impl Message {
    pub fn new(username: &str, text: &str, r#type: MessageType) -> Self {
        let time = chrono::Local::now();
        let mut msg = Self {
            time,
            r#type,
            username: username.as_username_key(),
            username_display: username.to_owned(),
            text: text.to_string(),
            text_lowercase: text.to_lowercase(),
            time_formatted: time.format(crate::DEFAULT_TIME_FORMAT).to_string(),

            chunks: None,
            id: None,
            is_highlight: false,
            user_id: None,
            is_silenced: false,

            original_chat: None,
        };
        msg.parse_for_links();
        msg
    }

    pub fn with_time(mut self, dt: chrono::DateTime<chrono::Local>) -> Self {
        self.time = dt;
        self.time_formatted = dt.format(crate::DEFAULT_TIME_FORMAT).to_string();
        self
    }

    pub fn with_user_id(mut self, user_id: u32) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub fn with_is_silenced(mut self, is_silenced: bool) -> Self {
        self.is_silenced = is_silenced;
        self
    }

    pub fn new_text(username: &str, text: &str) -> Self {
        Self::new(username, text, MessageType::Text)
    }

    pub fn new_action(username: &str, text: &str) -> Self {
        Self::new(username, text, MessageType::Action)
    }

    pub fn new_system(text: &str) -> Self {
        Self::new("", text, MessageType::System)
    }

    pub fn set_original_chat(&mut self, origin: &str) {
        self.original_chat = Some(origin.to_owned());
    }

    pub fn detect_highlights(&mut self, keywords: &HashSet<String>, username: Option<&String>) {
        let full_message_text = self.text_lowercase.trim();

        #[allow(unused_assignments)]
        let mut kw: HashSet<String> = HashSet::new();
        let keywords = if let Some(u) = username {
            kw = keywords.clone();

            kw.insert(u.to_lowercase());
            kw.insert(u.normalize());

            &kw
        } else {
            keywords
        };

        'iterate_over_keywords: for keyword in keywords {
            let keyword_lowercase = keyword.to_lowercase();
            let mut starting_pos = 0;
            while starting_pos < full_message_text.len() {
                let message_substring = &full_message_text[starting_pos..];
                if let Some(keyword_start_pos) = message_substring.find(&keyword_lowercase) {
                    if Self::highlight_found(
                        full_message_text,
                        &keyword_lowercase,
                        keyword_start_pos + starting_pos,
                    ) {
                        self.is_highlight = true;
                        break 'iterate_over_keywords;
                    } else {
                        starting_pos += keyword_start_pos + 1;
                        while !full_message_text.is_char_boundary(starting_pos) {
                            starting_pos += 1;
                        }
                    }
                } else {
                    continue 'iterate_over_keywords;
                }
            }
        }
    }

    fn highlight_found(text: &str, keyword: &str, keyword_start_pos: usize) -> bool {
        let is_message_prefix_matched = keyword_start_pos == 0;
        let is_keyword_prefix_alphanumeric = keyword.starts_with(|ch: char| ch.is_alphanumeric());
        let is_left_end_alphanumeric = keyword_start_pos > 0
            && text[..keyword_start_pos].ends_with(|ch: char| ch.is_alphanumeric());

        let keyword_end_pos = keyword_start_pos + keyword.len();
        let is_message_suffix_matched = keyword_end_pos == text.len();
        let is_keyword_suffix_alphanumeric = keyword.ends_with(|ch: char| ch.is_alphanumeric());
        let is_right_end_alphanumeric =
            text[keyword_end_pos..].starts_with(|ch: char| ch.is_alphanumeric());

        (is_message_prefix_matched || !is_keyword_prefix_alphanumeric || !is_left_end_alphanumeric)
            && (is_message_suffix_matched
                || !is_keyword_suffix_alphanumeric
                || !is_right_end_alphanumeric)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub enum ChatState {
    #[default]
    Left,
    JoinInProgress,
    Joined,
    Disconnected,
}

#[derive(Debug)]
pub enum TabState {
    Read,
    Unread,
    Highlight,
}

#[derive(Clone, Debug, Hash)]
pub struct Chat {
    pub name: String,
    pub chat_key: ChatKey,
    pub messages: VecDeque<Message>,
    pub state: ChatState,
    pub category: ChatType,

    // First message's identifier (becomes negative when older history is prepended)
    first_seq: MessageSeq,

    pub unread_pointer: usize,
    pub prev_unread_pointer: usize,
    pub highlights: Vec<usize>,
}

impl Chat {
    pub fn new(name: &str) -> Self {
        Self {
            name: match name.strip_prefix('$') {
                Some(trimmed) => trimmed.to_owned(),
                None => name.to_owned(),
            },
            chat_key: ChatKey::new(name),
            messages: VecDeque::new(),
            state: ChatState::Left,
            category: name.chat_type(),
            first_seq: 0,
            unread_pointer: 0,
            prev_unread_pointer: 0,
            highlights: Vec::new(),
        }
    }

    pub fn seq_of(&self, index: usize) -> MessageSeq {
        self.first_seq + index as MessageSeq
    }

    pub fn next_seq(&self) -> MessageSeq {
        self.seq_of(self.messages.len())
    }

    pub fn index_of(&self, seq: MessageSeq) -> Option<usize> {
        let index = seq - self.first_seq;
        (0..self.messages.len() as MessageSeq)
            .contains(&index)
            .then_some(index as usize)
    }

    pub fn message_by_seq(&self, seq: MessageSeq) -> Option<&Message> {
        self.messages.get(self.index_of(seq)?)
    }

    pub fn push(&mut self, msg: Message, is_chat_active: bool) {
        let idx = self.messages.len();
        let is_highlight = msg.is_highlight;
        let is_system_message = msg.r#type == MessageType::System;

        self.messages.push_back(msg);

        if is_highlight && self.category != ChatType::System {
            self.highlights.push(idx)
        }
        if is_chat_active || is_system_message {
            if self.unread_pointer == self.prev_unread_pointer {
                self.prev_unread_pointer += 1;
            }
            self.unread_pointer += 1;
        }
    }

    pub fn set_state(&mut self, state: ChatState) {
        self.state = state;
    }

    pub fn mark_silenced(&mut self, user_ids: &HashSet<u32>) {
        for message in self.messages.iter_mut() {
            if !message.is_silenced && message.user_id.is_some_and(|id| user_ids.contains(&id)) {
                message.is_silenced = true;
            }
        }
    }

    pub fn tab_state(&self) -> TabState {
        if self.unread_pointer == self.messages.len() {
            TabState::Read
        } else {
            match self.category {
                ChatType::Person => TabState::Highlight,
                ChatType::Channel | ChatType::System => match self.highlights.last() {
                    None => TabState::Unread,
                    Some(last_highlight) => {
                        if *last_highlight >= self.unread_pointer {
                            TabState::Highlight
                        } else {
                            TabState::Unread
                        }
                    }
                },
            }
        }
    }

    pub fn mark_as_read(&mut self) {
        self.prev_unread_pointer = self.unread_pointer;
        self.unread_pointer = self.messages.len();
    }

    pub fn insert_missed_messages(&mut self, messages: Vec<Message>) -> usize {
        if messages.is_empty() {
            return self.messages.len();
        }
        let batch_start_time = messages[0].time;

        let mut insert_pos = self.messages.len();
        while insert_pos > 0 {
            let preceding = &self.messages[insert_pos - 1];
            if preceding.r#type == MessageType::System && preceding.time > batch_start_time {
                insert_pos -= 1;
            } else {
                break;
            }
        }

        let shift = messages.len();
        let highlight_split = self.highlights.partition_point(|&idx| idx < insert_pos);
        for highlight_idx in self.highlights[highlight_split..].iter_mut() {
            *highlight_idx += shift;
        }

        let mut batch_highlights = Vec::new();
        for (offset, mut message) in messages.into_iter().enumerate() {
            let index = insert_pos + offset;
            message.id = Some(self.first_seq + index as MessageSeq);
            if message.is_highlight && self.category != ChatType::System {
                batch_highlights.push(index);
            }
            self.messages.insert(index, message);
        }
        self.highlights
            .splice(highlight_split..highlight_split, batch_highlights);

        for index in (insert_pos + shift)..self.messages.len() {
            self.messages[index].id = Some(self.first_seq + index as MessageSeq);
        }

        for pointer in [&mut self.unread_pointer, &mut self.prev_unread_pointer] {
            if *pointer > insert_pos {
                *pointer = insert_pos;
            }
        }

        insert_pos
    }

    pub fn insert_older_messages(&mut self, mut messages: Vec<Message>) {
        if messages.is_empty() {
            return;
        }
        let shift = messages.len();
        self.first_seq -= shift as MessageSeq;

        let mut older_highlights = Vec::new();
        for (index, message) in messages.iter_mut().enumerate() {
            message.id = Some(self.first_seq + index as MessageSeq);
            if message.is_highlight && self.category != ChatType::System {
                older_highlights.push(index);
            }
        }

        for highlight_idx in self.highlights.iter_mut() {
            *highlight_idx += shift;
        }
        self.highlights.splice(0..0, older_highlights);

        for message in messages.into_iter().rev() {
            self.messages.push_front(message);
        }
        self.unread_pointer += shift;
        self.prev_unread_pointer += shift;
    }

    pub fn clear(&mut self) {
        self.first_seq = self.next_seq();
        self.unread_pointer = 0;
        self.prev_unread_pointer = 0;
        self.messages.clear();
        self.highlights.clear();
    }
}

pub trait ChatLike {
    fn chat_type(&self) -> ChatType;
    fn is_channel(&self) -> bool;
    fn is_person(&self) -> bool;
    fn is_system(&self) -> bool;
}

impl ChatLike for &str {
    fn chat_type(&self) -> ChatType {
        if self.starts_with('#') {
            ChatType::Channel
        } else if self.starts_with('$') {
            ChatType::System
        } else {
            ChatType::Person
        }
    }

    fn is_channel(&self) -> bool {
        matches!(self.chat_type(), ChatType::Channel)
    }

    fn is_person(&self) -> bool {
        matches!(self.chat_type(), ChatType::Person)
    }

    fn is_system(&self) -> bool {
        matches!(self.chat_type(), ChatType::System)
    }
}

impl ChatLike for String {
    fn chat_type(&self) -> ChatType {
        self.as_str().chat_type()
    }

    fn is_channel(&self) -> bool {
        self.as_str().is_channel()
    }

    fn is_person(&self) -> bool {
        self.as_str().is_person()
    }

    fn is_system(&self) -> bool {
        self.as_str().is_system()
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ConnectionStatus {
    Disconnected { by_user: bool, auth_failed: bool },
    InProgress,
    Connected,
    Scheduled(chrono::DateTime<chrono::Local>),
}

impl Default for ConnectionStatus {
    fn default() -> Self {
        Self::Disconnected {
            by_user: false,
            auth_failed: false,
        }
    }
}

impl fmt::Display for ConnectionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Connected => "connected".into(),
                Self::InProgress => "connecting".into(),
                Self::Disconnected { .. } => "disconnected".into(),
                Self::Scheduled(when) => format!("connecting in {}s", *when - chrono::Local::now()),
            }
        )
    }
}

#[rustfmt::skip]
#[cfg(test)]
mod tests {
    use super::*;

    fn hls(words: &[&str]) -> HashSet<String> {
        HashSet::from_iter(words.iter().map(|w| w.to_string()))
    }

    #[test]
    fn positive_highlights() {
        for (message_text, keywords, active_username) in [

            // One-word highlight, space delimiters.
            ("fullmatch", vec!["fullmatch"], None),
            ("apples and oranges", vec!["apples"], None),
            ("apples and oranges", vec!["and"], None),
            ("apples and oranges", vec!["oranges"], None),
            ("hell upside down is 1134", vec!["1134"], None),
            ("what do ты have to offer?", vec!["ты"], None),

            // One-word highlight, message contains punctuation.
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["apples"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["and"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["oranges"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["are"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["both"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["fruits"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["im"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["telling"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["you"], None),
            ("apples,and!oranges#are[both]fruits??im_telling(you)so..", vec!["so"], None),
            ("раз,два,три!четыре", vec!["три"], None),

            // Username in a message.
            ("oliver twist, c'mere boy!", vec![], Some(&"Oliver".to_string())),

            // Case-insensitive matching.
            ("over the rainbow", vec!["OVER"], None),
            ("ЗАПРЕЩЕНО ЗАПРЕЩАТЬ", vec!["запрещено"], None),

            // Several words in a highlight.
            ("jackdaws love my big sphinx of quartz", vec!["jackdaws love"], None),
            ("jackdaws love my big sphinx of quartz", vec!["love my"], None),
            ("jackdaws love my big sphinx of quartz", vec!["sphinx of quartz"], None),
            ("Белая гвардия, белый снег, белая музыка революций", vec!["белый снег"], None),

            // Punctuation in a highlight.
            ("Players of.the.world, unite!", vec!["of.the.world"], None),
            ("?of.the.world!", vec!["of.the.world"], None),
            ("the match has finished!", vec!["finished!"], None),

            // Several highlights, only one matches.
            ("the match has finished!", vec!["no", "one", "has", "lived", "forever"], None),

            // Several occurrences, but only a standalone word should match.
            ("airlock is sealed against air", vec!["air"], None),
            ("одна сорока, да ещё сорок сороко̀в соро̀к", vec!["сорок"], None),
        ] {
            let mut message = Message::new_text("Someone", message_text);
            message.detect_highlights(&hls(&keywords), active_username);
            assert!(message.is_highlight, "{message_text:?} did not match {keywords:?}");
        }
    }

    #[test]
    fn negative_highlights() {
        for (message_text, keywords, active_username) in [

            // Substrings of a single word.
            ("jackdaws love my big sphinx of quartz", vec!["jack"], None),
            ("jackdaws love my big sphinx of quartz", vec!["aws"], None),
            ("jackdaws love my big sphinx of quartz", vec!["phi"], None),
            ("jackdaws love my big sphinx of quartz", vec!["artz"], None),

            // Unicode.
            ("он посмотрел видео", vec!["вид"], None),
            ("я не курю", vec!["рю"], None),

            // Punctuation must match.
            ("clickers(of.the.world)unite", vec![".of.the.world."], None),
        ] {
            let mut message = Message::new_text("Someone", message_text);
            message.detect_highlights(&hls(&keywords), active_username);
            assert!(!message.is_highlight, "{message_text:?} matched {keywords:?} (it shouldn't have)");
        }
    }

    fn plain_msg() -> Message {
        Message::new_text("user", "hello")
    }

    fn highlighted_msg() -> Message {
        let mut m = Message::new_text("user", "hello");
        m.is_highlight = true;
        m
    }

    #[test]
    fn tab_state_read_when_chat_is_active() {
        let mut chat = Chat::new("#channel");
        chat.push(plain_msg(), true);
        assert!(matches!(chat.tab_state(), TabState::Read));
    }

    #[test]
    fn tab_state_unread_channel_no_highlight_inactive() {
        let mut chat = Chat::new("#channel");
        chat.push(plain_msg(), false);
        assert!(matches!(chat.tab_state(), TabState::Unread));
    }

    #[test]
    fn tab_state_highlight_channel_highlighted_inactive() {
        let mut chat = Chat::new("#channel");
        chat.push(highlighted_msg(), false);
        assert!(matches!(chat.tab_state(), TabState::Highlight));
    }

    #[test]
    fn tab_state_highlight_private_any_message_inactive() {
        // Private chats (Person type) always show Highlight when unread.
        let mut chat = Chat::new("nick");
        chat.push(plain_msg(), false);
        assert!(matches!(chat.tab_state(), TabState::Highlight));
    }

    #[test]
    fn tab_state_read_after_mark_as_read() {
        let mut chat = Chat::new("#channel");
        chat.push(highlighted_msg(), false);
        chat.mark_as_read();
        assert!(matches!(chat.tab_state(), TabState::Read));
    }

    #[test]
    fn tab_state_unread_after_highlight_read_then_plain_msg() {
        // Highlighted message was read, then a new plain message arrives -> Unread (not Highlight).
        let mut chat = Chat::new("#channel");
        chat.push(highlighted_msg(), false);
        chat.mark_as_read();
        chat.push(plain_msg(), false);
        assert!(matches!(chat.tab_state(), TabState::Unread));
    }
}
