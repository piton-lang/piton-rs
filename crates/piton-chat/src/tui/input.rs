//! Keys, the mouse and paste. The order of a key: the menu, a dialog, the
//! question, an open view, the search, the global keys, the selection, the
//! completion and the composer. Esc acts on the first of them that is open.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::complete::{self, Kind as ItemKind};
use super::transcript::{Body, Search};
use super::{clipboard, panels, views, App, Drag, Focus};
use crate::permissions::{Answer, Mode};

impl App {
    pub async fn on_terminal(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => self.on_key(key).await,
            Event::Paste(text) => self.on_paste(&text),
            Event::Mouse(mouse) => self.on_mouse(mouse),
            _ => {}
        }
    }

    fn on_paste(&mut self, text: &str) {
        if let Some(overlay) = &mut self.overlay {
            overlay.paste(text);
        } else if let Some(search) = &mut self.transcript.search {
            search.query.push_str(text.lines().next().unwrap_or(""));
            self.transcript.find();
            self.jump_to_match();
        } else if self.sheet_open() {
            if self.panels.open == Some(panels::Kind::Sessions) || self.panels.filtering {
                self.panels.filter.push_str(text.lines().next().unwrap_or(""));
            } else if self.sidebar.filtering {
                self.sidebar.filter.push_str(text.lines().next().unwrap_or(""));
            }
        } else if self.approval.is_none() {
            self.focus = Focus::Composer;
            self.composer.paste(text);
            self.update_completion();
        }
    }

    /// The view moves to the current match.
    pub fn jump_to_match(&mut self) {
        if let Some(line) = self.transcript.current_match() {
            let height = self.page;
            let top = line.saturating_sub(height / 3);
            let current = self.transcript.top(height);
            if line < current || line >= current + height {
                self.transcript.scroll(top as isize - current as isize, height);
            }
        }
    }

    // piton: Chat.interface
    pub async fn on_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if !(ctrl && key.code == KeyCode::Char('c')) {
            self.disarm();
        }
        // piton: Workstation.interaction
        // An open menu takes the keys first, then an overlay. A question
        // waits below them.
        if self.menu.is_open() {
            if ctrl && key.code == KeyCode::Char('c') {
                self.menu.open = None;
                return;
            }
            self.menu_key(key);
            return;
        }
        if self.overlay.is_none() && self.approval.is_none() {
            if let Some(id) = function_key(&key).or_else(|| command_key(&key)) {
                self.run(id);
                return;
            }
            if self.menu_mnemonic(&key) {
                return;
            }
        }
        if let Some(overlay) = &mut self.overlay {
            if ctrl && key.code == KeyCode::Char('c') {
                self.overlay = None;
                self.settings_closed().await;
                return;
            }
            let outcome = overlay.on_key(key);
            self.on_outcome(outcome).await;
            if self.overlay.is_none() {
                self.settings_closed().await;
            }
            return;
        }
        if self.approval.is_some() {
            self.question_key(key);
            return;
        }
        if self.sheet_open() && self.sheet_key(key) {
            return;
        }
        if self.transcript.search.is_some() && self.search_key(key) {
            return;
        }
        let height = self.page;
        // The global keys of the conversation and the composer.
        match key.code {
            KeyCode::Char('c') if ctrl => return self.ctrl_c(),
            // An open completion moves with Ctrl-N.
            // piton: Workstation.keys
            KeyCode::Char('n') if ctrl && self.completion.items.is_empty() => return self.run("new"),
            KeyCode::Char('r') if ctrl => return self.run("sessions"),
            KeyCode::Char('f') if ctrl => {
                self.transcript.search = Some(Search::default());
                return;
            }
            KeyCode::Char('o') if ctrl => {
                self.transcript.expand_all = !self.transcript.expand_all;
                return;
            }
            KeyCode::Char('l') if ctrl => {
                self.transcript.touch_all();
                return;
            }
            KeyCode::PageUp if self.focus == Focus::Composer => return self.transcript.scroll(-(height as isize - 2).max(1), height),
            KeyCode::PageDown if self.focus == Focus::Composer => return self.transcript.scroll((height as isize - 2).max(1), height),
            KeyCode::Home if ctrl => return self.transcript.to_top(height),
            KeyCode::End if ctrl => return self.transcript.to_bottom(),
            KeyCode::Up if shift && !ctrl && self.composer.selection().is_none() && self.composer.is_empty() => return self.transcript.scroll(-1, height),
            KeyCode::Down if shift && !ctrl && self.composer.selection().is_none() && self.composer.is_empty() => return self.transcript.scroll(1, height),
            KeyCode::Up if ctrl => return self.move_selection(-1),
            KeyCode::Down if ctrl => return self.move_selection(1),
            _ => {}
        }
        self.focus = Focus::Composer;
        if self.selected.is_some() && self.selection_key(key) {
            return;
        }
        if !self.completion.items.is_empty() && self.completion_key(key).await {
            return;
        }
        self.composer_key(key).await;
        self.update_completion();
    }

    fn question_key(&mut self, key: KeyEvent) {
        if !matches!(key.code, KeyCode::Char('f' | 'F')) {
            self.full_asked = false;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let persistent = self.approval.as_ref().is_some_and(|(action, _, _)| action.saved_rule().is_some());
        let modes = self.offered_modes();
        let height = self.page;
        match key.code {
            KeyCode::Char('y' | 'Y') => self.answer(Answer::Once),
            KeyCode::Char('s' | 'S') => self.answer(Answer::Session),
            KeyCode::Char('a' | 'A') if modes.contains(&Mode::Auto) => self.answer(Answer::Mode(Mode::Auto)),
            // Full access needs a second press.
            // piton: Workstation.keys
            KeyCode::Char('f' | 'F') if modes.contains(&Mode::Full) => {
                if std::mem::take(&mut self.full_asked) {
                    self.answer(Answer::Mode(Mode::Full));
                } else {
                    self.full_asked = true;
                    self.info("Press f again to give the agent full access for this session.");
                }
                return;
            }
            KeyCode::Char('p' | 'P') if persistent => self.answer(Answer::Always),
            KeyCode::Char('n' | 'N') | KeyCode::Esc => self.answer(Answer::Deny),
            KeyCode::Char('c') if ctrl => self.ctrl_c(),
            KeyCode::PageUp => self.transcript.scroll(-(height as isize - 2).max(1), height),
            KeyCode::PageDown => self.transcript.scroll((height as isize - 2).max(1), height),
            _ => {}
        }
    }

    /// The keys of the search. Returns false for a key that it does not
    /// use.
    fn search_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let Some(search) = &mut self.transcript.search else { return false };
        let count = search.matches.len();
        match key.code {
            KeyCode::Esc => {
                self.transcript.search = None;
                return true;
            }
            KeyCode::Enter if shift => search.current = (search.current + count.max(1) - 1) % count.max(1),
            KeyCode::Up => search.current = (search.current + count.max(1) - 1) % count.max(1),
            KeyCode::Char('p') if ctrl => search.current = (search.current + count.max(1) - 1) % count.max(1),
            KeyCode::Enter | KeyCode::Down => search.current = (search.current + 1) % count.max(1),
            KeyCode::Char('n') if ctrl => search.current = (search.current + 1) % count.max(1),
            KeyCode::Backspace => {
                search.query.pop();
                self.transcript.find();
            }
            KeyCode::Char(c) if !ctrl => {
                search.query.push(c);
                self.transcript.find();
            }
            KeyCode::Char('c') if ctrl => {
                self.transcript.search = None;
                return true;
            }
            _ => return false,
        }
        self.jump_to_match();
        true
    }

    /// Ctrl-Up and Ctrl-Down: the selection moves between entries.
    fn move_selection(&mut self, step: isize) {
        let selectable: Vec<usize> = self.transcript.entries.iter().enumerate().filter(|(_, e)| e.selectable()).map(|(i, _)| i).collect();
        if selectable.is_empty() {
            return;
        }
        let next = match (self.selected, step < 0) {
            (None, true) => selectable.last().copied(),
            (None, false) => None,
            (Some(current), true) => selectable.iter().rev().find(|i| **i < current).copied().or(Some(current)),
            (Some(current), false) => selectable.iter().find(|i| **i > current).copied(),
        };
        self.select(next);
        if let Some(index) = next {
            self.transcript.reveal(index, self.page);
        }
    }

    pub fn select(&mut self, index: Option<usize>) {
        let previous = self.selected;
        self.selected = index;
        for i in [previous, index].into_iter().flatten() {
            self.transcript.touch(i);
        }
    }

    fn toggle_expanded(&mut self, index: usize) {
        if let Some(entry) = self.transcript.entries.get_mut(index) {
            entry.expanded = !entry.expanded;
            self.transcript.touch(index);
            self.transcript.reveal(index, self.page);
        }
    }

    /// The keys of a selected entry. Returns false for a key that it does
    /// not use.
    fn selection_key(&mut self, key: KeyEvent) -> bool {
        let Some(index) = self.selected else { return false };
        let plain = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        let empty = self.composer.is_empty();
        match key.code {
            KeyCode::Enter | KeyCode::Char(' ') if empty => self.toggle_expanded(index),
            KeyCode::Char('y') if plain && empty => {
                let text = self.transcript.entries[index].copy_text();
                clipboard::copy(&text);
                self.info(format!("Copied {} to the clipboard of the terminal.", super::text::plural(text.lines().count().max(1), "line")));
            }
            KeyCode::Char('c') if plain && empty => match self.transcript.entries[index].code_blocks().pop() {
                Some(code) => {
                    clipboard::copy(&code);
                    self.info(format!("Copied {} of code.", super::text::plural(code.lines().count().max(1), "line")));
                }
                None => self.info("That entry has no code."),
            },
            KeyCode::Esc => self.select(None),
            _ => {
                self.select(None);
                return false;
            }
        }
        true
    }

    /// Recomputes the completion for the text before the cursor.
    pub fn update_completion(&mut self) {
        let text = self.composer.text().to_string();
        if self.completion.dismissed.as_deref() == Some(text.as_str()) {
            self.completion.items.clear();
            return;
        }
        self.completion.dismissed = None;
        let (start, items) = complete::items(&text, self.composer.cursor, &self.sources);
        // A complete command with no more to offer needs no list.
        let exact = items.len() == 1 && items[0].insert.trim_end() == text.trim_end();
        let previous = self.completion.items.first().map(|i| i.label.clone());
        self.completion.items = if exact { Vec::new() } else { items };
        self.completion.start = start;
        if self.completion.items.first().map(|i| i.label.clone()) != previous {
            self.completion.selected = 0;
        }
        self.completion.selected = self.completion.selected.min(self.completion.items.len().saturating_sub(1));
    }

    fn accept_completion(&mut self) -> Option<complete::Item> {
        let item = self.completion.items.get(self.completion.selected)?.clone();
        let insert = if matches!(item.kind, ItemKind::File | ItemKind::Declaration | ItemKind::Value) { format!("{} ", item.insert) } else { item.insert.clone() };
        let insert = if item.kind == ItemKind::Directory { item.insert.clone() } else { insert };
        self.composer.replace_back(self.completion.start, &insert);
        self.completion.items.clear();
        Some(item)
    }

    /// The keys of the completion list. Returns false for a key that it
    /// does not use.
    async fn completion_key(&mut self, key: KeyEvent) -> bool {
        let count = self.completion.items.len();
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Up => self.completion.selected = (self.completion.selected + count - 1) % count,
            KeyCode::Down => self.completion.selected = (self.completion.selected + 1) % count,
            KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => self.completion.selected = (self.completion.selected + count - 1) % count,
            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => self.completion.selected = (self.completion.selected + 1) % count,
            KeyCode::Esc => {
                self.completion.dismissed = Some(self.composer.text().to_string());
                self.completion.items.clear();
            }
            KeyCode::Tab => {
                self.accept_completion();
                self.update_completion();
            }
            KeyCode::Enter if !shift && !alt => {
                let typed = self.composer.text().trim().to_string();
                // A complete command name runs as typed, also when a longer
                // command starts with it (/model and /models). A command that
                // the user selected in the list comes first.
                let moved = self.completion.selected > 0;
                if !moved && views::commands().any(|(n, _, _)| *n == typed) {
                    return false;
                }
                let Some(item) = self.accept_completion() else { return false };
                match item.kind {
                    ItemKind::Command if views::commands().any(|(n, a, _)| *n == item.label && a.starts_with('<')) => self.update_completion(),
                    ItemKind::Command | ItemKind::Value => {
                        let text = self.composer.submit();
                        self.submit(text.trim().to_string()).await;
                    }
                    _ => self.update_completion(),
                }
            }
            _ => return false,
        }
        true
    }

    async fn composer_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let width_ = (self.areas.composer.width as usize).saturating_sub(3).max(4);
        let height = self.page;
        match key.code {
            KeyCode::Esc => {
                if self.busy.is_some() {
                    self.ask_stop();
                } else if self.composer.selection().is_some() {
                    self.composer.left(false);
                    self.composer.right(false);
                } else if !self.transcript.follow {
                    self.transcript.to_bottom();
                } else if self.composer.is_empty() {
                    self.tests.stop();
                }
            }
            // A terminal without the keyboard protocol sends Ctrl-J for Ctrl-Enter.
            KeyCode::Enter if shift || ctrl => self.composer.newline(),
            KeyCode::Char('j') if ctrl => self.composer.newline(),
            KeyCode::Enter => {
                let text = self.composer.text();
                if text.ends_with('\\') && self.composer.cursor == text.len() {
                    self.composer.backspace();
                    self.composer.newline();
                    return;
                }
                if text.trim().is_empty() {
                    return;
                }
                let text = self.composer.submit();
                self.transcript.to_bottom();
                self.select(None);
                self.submit(text.trim_end().to_string()).await;
            }
            KeyCode::BackTab => self.cycle_mode(),
            KeyCode::Char('z') if ctrl => {
                self.composer.undo();
            }
            KeyCode::Char('y') if ctrl => {
                self.composer.redo();
            }
            KeyCode::Char('x') if ctrl => {
                if let Some(text) = self.composer.cut() {
                    clipboard::copy(&text);
                }
            }
            KeyCode::Char('v') if ctrl => self.composer.paste_clipboard(),
            KeyCode::Char('a') if ctrl => self.composer.select_all(),
            // Some terminals send Ctrl-H and Ctrl-W for Backspace and Ctrl-Backspace.
            KeyCode::Backspace if ctrl => self.composer.delete_word_left(),
            KeyCode::Char('w') if ctrl => self.composer.delete_word_left(),
            KeyCode::Char('h') if ctrl => self.composer.backspace(),
            KeyCode::Delete if ctrl => self.composer.delete_word_right(),
            KeyCode::Left if ctrl => self.composer.word_left(shift),
            KeyCode::Right if ctrl => self.composer.word_right(shift),
            KeyCode::Left => self.composer.left(shift),
            KeyCode::Right => self.composer.right(shift),
            KeyCode::Home => self.composer.home(shift),
            KeyCode::End => self.composer.end(shift),
            KeyCode::Up => {
                // Up in an empty composer takes the last queued message
                // back to edit it.
                if self.composer.is_empty() && !self.queued().is_empty() {
                    let last = self.queued().len() - 1;
                    self.edit_queued(last);
                } else if !self.composer.up(width_, shift) && !shift {
                    self.composer.history_back();
                }
            }
            KeyCode::Down => {
                if !self.composer.down(width_, shift) && !shift {
                    self.composer.history_forward();
                }
            }
            KeyCode::PageUp => self.transcript.scroll(-(height as isize - 2).max(1), height),
            KeyCode::PageDown => self.transcript.scroll((height as isize - 2).max(1), height),
            KeyCode::Backspace => self.composer.backspace(),
            KeyCode::Delete => self.composer.delete(),
            KeyCode::Tab => {}
            KeyCode::Char(c) if !ctrl && !alt => {
                let mut buffer = [0u8; 4];
                self.composer.type_text(c.encode_utf8(&mut buffer));
            }
            _ => {}
        }
    }

    /// The absolute line and column under a point of the conversation.
    fn point(&self, column: u16, row: u16) -> Option<(usize, usize)> {
        let area = self.areas.transcript;
        if column < area.x || column >= area.x + area.width || row < area.y || row >= area.y + area.height {
            return None;
        }
        Some((self.areas.top + (row - area.y) as usize, (column - area.x) as usize))
    }

    fn in_rect(rect: ratatui::layout::Rect, column: u16, row: u16) -> bool {
        rect.width > 0 && column >= rect.x && column < rect.x + rect.width && row >= rect.y && row < rect.y + rect.height
    }

    fn on_mouse(&mut self, mouse: MouseEvent) {
        if self.overlay.is_some() {
            return;
        }
        let (column, row) = (mouse.column, mouse.row);
        // piton: Workstation.interaction
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if self.menu_click(column, row) => return,
            MouseEventKind::Moved if self.menu.is_open() => return self.menu_hover(column, row),
            _ if self.menu.is_open() => return,
            _ => {}
        }
        // An open view is modal: the mouse acts in it only.
        if self.sheet_open() {
            match mouse.kind {
                MouseEventKind::ScrollUp => self.sheet_mouse(column, row, false, -3),
                MouseEventKind::ScrollDown => self.sheet_mouse(column, row, false, 3),
                MouseEventKind::Down(MouseButton::Left) => self.sheet_mouse(column, row, true, 0),
                _ => {}
            }
            return;
        }
        let height = self.page;
        match mouse.kind {
            MouseEventKind::ScrollUp => self.transcript.scroll(-3, height),
            MouseEventKind::ScrollDown => self.transcript.scroll(3, height),
            MouseEventKind::Down(MouseButton::Left) => {
                if Self::in_rect(self.areas.composer, column, row) {
                    self.focus = Focus::Composer;
                    return;
                }
                if let Some(point) = self.point(column, row) {
                    self.drag = Some(Drag { from: point, to: point, moved: false });
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let area = self.areas.transcript;
                // The view scrolls at the edges while the drag goes on.
                if row < area.y {
                    self.transcript.scroll(-1, height);
                } else if row >= area.y + area.height {
                    self.transcript.scroll(1, height);
                }
                let clamped_row = row.clamp(area.y, (area.y + area.height).saturating_sub(1));
                let clamped_column = column.clamp(area.x, (area.x + area.width).saturating_sub(1));
                let top = self.transcript.top(height);
                if let Some(drag) = &mut self.drag {
                    let to = (top + (clamped_row - area.y) as usize, (clamped_column - area.x) as usize);
                    if to != drag.from {
                        drag.moved = true;
                    }
                    drag.to = to;
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(drag) = self.drag.take() else { return };
                if drag.moved {
                    let text = self.transcript.text_between(drag.from, drag.to);
                    if !text.trim().is_empty() {
                        clipboard::copy(&text);
                        self.info(format!("Copied {} to the clipboard of the terminal.", super::text::plural(text.lines().count().max(1), "line")));
                    }
                    return;
                }
                // A click selects an entry, and expands a call or a handoff.
                if let Some((index, _)) = self.transcript.locate(drag.from.0) {
                    let expandable = matches!(self.transcript.entries[index].body, Body::Tools(_) | Body::Handoff { .. } | Body::Assistant { .. });
                    if expandable {
                        let has_more = match &self.transcript.entries[index].body {
                            Body::Assistant { thinking, .. } => !thinking.trim().is_empty(),
                            _ => true,
                        };
                        if has_more {
                            self.toggle_expanded(index);
                        }
                    }
                    if self.transcript.entries[index].selectable() {
                        self.select(Some(index));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The command of a key with Alt, which opens something, or with Ctrl,
/// which does something.
// piton: Workstation.keys
fn command_key(key: &KeyEvent) -> Option<&'static str> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let KeyCode::Char(c) = key.code else { return None };
    match (ctrl, alt, c.to_ascii_lowercase()) {
        (false, true, 'g') => Some("inspector"),
        (false, true, 'c') => Some("panel.changes"),
        (false, true, 'a') => Some("panel.activity"),
        (false, true, 'u') => Some("usage"),
        (false, true, 'x') => Some("palette"),
        (true, false, 'i') if shift || c == 'I' => Some("import"),
        (true, false, ',') => Some("settings"),
        (true, false, 'q') => Some("quit"),
        _ => None,
    }
}

/// The command of a function key.
// piton: Workstation.keys
fn function_key(key: &KeyEvent) -> Option<&'static str> {
    if key.modifiers == KeyModifiers::CONTROL {
        return match key.code {
            KeyCode::F(5) => Some("build"),
            KeyCode::F(7) => Some("test.write"),
            _ => None,
        };
    }
    if !key.modifiers.is_empty() && key.modifiers != KeyModifiers::SHIFT {
        return None;
    }
    Some(match key.code {
        KeyCode::F(1) | KeyCode::F(2) => "help",
        KeyCode::F(3) => "spec.browse",
        KeyCode::F(4) => "spec.changes",
        KeyCode::F(5) => "build.spec",
        KeyCode::F(6) => "spec.only",
        KeyCode::F(7) => "test",
        KeyCode::F(8) => "test.results",
        KeyCode::F(10) => "actions",
        _ => return None,
    })
}

#[cfg(test)]
mod key_tests {
    use super::*;

    // piton: Workstation.keys
    #[test]
    fn alt_opens_and_ctrl_does() {
        let key = |code, modifiers| command_key(&KeyEvent::new(code, modifiers));
        assert_eq!(key(KeyCode::Char('g'), KeyModifiers::ALT), Some("inspector"));
        assert_eq!(key(KeyCode::Char('x'), KeyModifiers::ALT), Some("palette"));
        assert_eq!(key(KeyCode::Char('g'), KeyModifiers::CONTROL), None);
        assert_eq!(key(KeyCode::Char('p'), KeyModifiers::CONTROL), None);
        assert_eq!(key(KeyCode::Char(','), KeyModifiers::CONTROL), Some("settings"));
        assert_eq!(key(KeyCode::Char('I'), KeyModifiers::CONTROL | KeyModifiers::SHIFT), Some("import"));
        assert_eq!(key(KeyCode::Char('i'), KeyModifiers::CONTROL), None);
        assert_eq!(key(KeyCode::Char('q'), KeyModifiers::CONTROL), Some("quit"));
    }
}
