use super::cache::UsernameCache;
use super::word::{completion_suffix, complete_word, has_at, word_at_cursor, word_is_complete};
use eframe::egui;

#[derive(Default)]
pub struct UsernameAutocomplete {
    active: bool,
    matches: Vec<String>,
    selection: usize,
    text_field_id: Option<egui::Id>,
}

impl UsernameAutocomplete {
    pub fn matches_for_input(
        &self,
        cache: &UsernameCache,
        input: &str,
        cursor_char_idx: usize,
    ) -> Vec<String> {
        let Some((_, word)) = word_at_cursor(input, cursor_char_idx) else {
            return Vec::new();
        };
        cache.matches_for(super::word::query_and_at(&word).0)
    }

    fn set_matches(&mut self, matches: Vec<String>) {
        self.matches = matches;
        self.selection = 0;
        self.active = !self.matches.is_empty();
    }

    fn refresh_matches(&mut self, matches: Vec<String>) {
        if self.matches != matches {
            self.selection = 0;
        }
        self.matches = matches;
        self.active = !self.matches.is_empty();
    }

    fn cycle(&mut self, delta: isize) {
        if self.matches.is_empty() {
            return;
        }
        let len = self.matches.len() as isize;
        self.selection = ((self.selection as isize + delta).rem_euclid(len)) as usize;
    }

    fn selected(&self) -> Option<String> {
        self.matches.get(self.selection).cloned()
    }

    fn deactivate(&mut self) {
        self.active = false;
        self.matches.clear();
        self.selection = 0;
    }

    fn cursor_char_idx(
        ctx: &egui::Context,
        input: &str,
        text_field_id: &egui::Id,
    ) -> usize {
        egui::TextEdit::load_state(ctx, *text_field_id)
            .and_then(|state| state.cursor.char_range())
            .map_or(input.chars().count(), |cc| {
                std::cmp::min(cc.primary.index, cc.secondary.index).into()
            })
    }

    fn set_cursor(ctx: &egui::Context, text_field_id: &egui::Id, char_idx: usize) {
        if let Some(mut state) = egui::TextEdit::load_state(ctx, *text_field_id) {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(char_idx),
                )));
            state.store(ctx, *text_field_id);
        }
    }

    fn apply_completion(
        &mut self,
        ctx: &egui::Context,
        input: &mut String,
        text_field_id: &egui::Id,
        username: String,
        has_at: bool,
    ) {
        let cursor_idx = Self::cursor_char_idx(ctx, input, text_field_id);
        if let Some((start, _)) = word_at_cursor(input, cursor_idx) {
            let suffix_len = completion_suffix(input, start, cursor_idx, has_at).len();
            *input = complete_word(input, start, cursor_idx, &username, has_at);
            let new_idx = start + usize::from(has_at) + username.chars().count() + suffix_len;
            Self::set_cursor(ctx, text_field_id, new_idx);
        }
    }

    fn handle_tab(
        &mut self,
        ctx: &egui::Context,
        cache: &UsernameCache,
        input: &mut String,
        text_field_id: &egui::Id,
    ) {
        let mut cursor_idx = Self::cursor_char_idx(ctx, input, text_field_id);
        if cursor_idx > 0 && input.chars().nth(cursor_idx - 1) == Some('\t') {
            let mut chars: Vec<char> = input.chars().collect();
            chars.remove(cursor_idx - 1);
            *input = chars.into_iter().collect();
            cursor_idx -= 1;
            Self::set_cursor(ctx, text_field_id, cursor_idx);
        }

        let matches = self.matches_for_input(cache, input, cursor_idx);
        match matches.len() {
            1 => {
                let username = matches[0].clone();
                let has_at = has_at(input, cursor_idx);
                self.apply_completion(ctx, input, text_field_id, username, has_at);
                self.deactivate();
            }
            _ if !matches.is_empty() => {
                if self.active {
                    self.refresh_matches(matches);
                    self.cycle(1);
                } else {
                    self.set_matches(matches);
                }
            }
            _ => self.deactivate(),
        }
    }

    fn handle_arrow(
        &mut self,
        ctx: &egui::Context,
        cache: &UsernameCache,
        input: &mut str,
        text_field_id: &egui::Id,
        delta: isize,
    ) {
        if !self.active {
            return;
        }
        let cursor_idx = Self::cursor_char_idx(ctx, input, text_field_id);
        let matches = self.matches_for_input(cache, input, cursor_idx);
        self.refresh_matches(matches);
        self.cycle(delta);
    }

    fn handle_enter(
        &mut self,
        ctx: &egui::Context,
        input: &mut String,
        text_field_id: &egui::Id,
    ) -> bool {
        if !self.active {
            return false;
        }
        let Some(selected) = self.selected() else {
            return false;
        };
        let cursor_idx = Self::cursor_char_idx(ctx, input, text_field_id);
        let has_at = has_at(input, cursor_idx);
        self.apply_completion(ctx, input, text_field_id, selected, has_at);
        self.deactivate();
        true
    }

    fn update(
        &mut self,
        ctx: &egui::Context,
        cache: &UsernameCache,
        input: &mut String,
        text_field_id: &egui::Id,
    ) {
        if !self.active {
            return;
        }
        let cursor_idx = Self::cursor_char_idx(ctx, input, text_field_id);
        let matches = self.matches_for_input(cache, input, cursor_idx);
        match matches.len() {
            1 => {
                if !word_is_complete(input, cursor_idx, &matches[0]) {
                    let has_at = has_at(input, cursor_idx);
                    self.apply_completion(ctx, input, text_field_id, matches[0].clone(), has_at);
                }
                self.deactivate();
            }
            _ if !matches.is_empty() => {
                self.refresh_matches(matches);
            }
            _ => self.deactivate(),
        }
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        cache: &UsernameCache,
        input: &mut String,
        text_field_id: &egui::Id,
        focused: bool,
    ) -> bool {
        self.text_field_id = Some(*text_field_id);
        if focused {
            if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
                self.handle_tab(ctx, cache, input, text_field_id);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.handle_arrow(ctx, cache, input, text_field_id, 1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.handle_arrow(ctx, cache, input, text_field_id, -1);
            }
        }

        let enter_applied = ctx.input(|i| i.key_pressed(egui::Key::Enter))
            && self.handle_enter(ctx, input, text_field_id);
        self.update(ctx, cache, input, text_field_id);
        enter_applied
    }

    pub fn show_popup(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        input: &mut String,
        window_title: String,
    ) {
        if !self.active {
            return;
        }
        let Some(text_field_id) = self.text_field_id else {
            return;
        };
        let matches = self.matches.clone();
        let selection = self.selection;
        egui::Window::new(window_title)
            .title_bar(false)
            .resizable(false)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(ui.available_rect_before_wrap().left_bottom())
            .show(ctx, |ui| {
                for (idx, candidate) in matches.iter().enumerate() {
                    let is_active = idx == selection;
                    if ui.selectable_label(is_active, candidate).clicked() {
                        self.apply_completion(
                            ctx,
                            input,
                            &text_field_id,
                            candidate.clone(),
                            has_at(input, Self::cursor_char_idx(ctx, input, &text_field_id)),
                        );
                        self.deactivate();
                    }
                }
            });
    }
}
