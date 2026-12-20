use radix_trie::{Trie, TrieCommon};
use steel_core::string_utils::UsernameString;

pub const SUGGESTION_LIMIT: usize = 7;

#[derive(Default, Debug)]
pub struct UsernameCache {
    trie: Trie<String, String>,
}

impl UsernameCache {
    pub fn add(&mut self, message: &steel_core::chat::Message) {
        let display = &message.username_display;
        if display.is_empty() {
            return;
        }
        let key = message.username.as_str().to_owned();
        if self.trie.get(&key).is_none() {
            self.trie.insert(key, display.clone());
        }
    }

    pub fn matches_for(&self, query: &str) -> Vec<String> {
        let normalized = query.strip_prefix('@').unwrap_or(query).normalize();
        self.trie
            .get_raw_descendant(&normalized)
            .map(|sub| sub.values().take(SUGGESTION_LIMIT).cloned().collect())
            .unwrap_or_default()
    }
}
