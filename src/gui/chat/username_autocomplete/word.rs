use steel_core::string_utils::UsernameString;

pub fn word_at_cursor(input: &str, cursor_char_idx: usize) -> Option<(usize, String)> {
    let chars: Vec<char> = input.chars().collect();
    if cursor_char_idx > chars.len() || cursor_char_idx == 0 {
        return None;
    }
    let mut start = cursor_char_idx;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    if start == cursor_char_idx {
        return None;
    }
    Some((start, chars[start..cursor_char_idx].iter().collect()))
}

pub fn query_and_at(word: &str) -> (&str, bool) {
    if let Some(striased) = word.strip_prefix('@') {
        (striased, true)
    } else {
        (word, false)
    }
}

pub fn has_at(input: &str, cursor_char_idx: usize) -> bool {
    word_at_cursor(input, cursor_char_idx)
        .map(|(_, w)| query_and_at(&w).1)
        .unwrap_or(false)
}

pub fn completion_suffix(
    input: &str,
    start: usize,
    cursor_char_idx: usize,
    has_at: bool,
) -> &'static str {
    let next_is_space = input
        .chars()
        .nth(cursor_char_idx)
        .is_some_and(|c| c.is_whitespace());
    if has_at {
        if next_is_space {
            ""
        } else {
            " "
        }
    } else if start == 0 {
        if next_is_space {
            ":"
        } else {
            ": "
        }
    } else if next_is_space {
        ""
    } else {
        " "
    }
}

pub fn complete_word(
    input: &str,
    start: usize,
    cursor_char_idx: usize,
    username: &str,
    has_at: bool,
) -> String {
    let mut chars: Vec<char> = input.chars().collect();
    let prefix = if has_at { "@" } else { "" };
    let replacement: Vec<char> = format!("{prefix}{username}")
        .chars()
        .chain(completion_suffix(input, start, cursor_char_idx, has_at).chars())
        .collect();
    chars.splice(start..cursor_char_idx, replacement);
    chars.into_iter().collect()
}

pub fn word_is_complete(input: &str, cursor_char_idx: usize, username: &str) -> bool {
    let Some((_, word)) = word_at_cursor(input, cursor_char_idx) else {
        return false;
    };
    query_and_at(&word).0.normalize() == username.normalize()
}
