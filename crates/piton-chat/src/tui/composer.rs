//! The prompt editor.
//!
//! The text is one string with a cursor and an optional selection anchor,
//! as byte offsets on grapheme boundaries. Rows wrap at words for the
//! display, and Up and Down move by displayed rows. A large paste is a
//! short token in the text, and `submit` puts the pasted text back.
//! Undo and redo keep snapshots; a run of typing is one step.

use unicode_segmentation::UnicodeSegmentation;

use super::text::{clean, width};

/// A paste of more lines or characters than this becomes a token.
const PASTE_LINES: usize = 12;
const PASTE_CHARS: usize = 1500;

#[derive(Clone, PartialEq, Debug)]
struct Snapshot {
    text: String,
    cursor: usize,
    /// The pastes that the tokens of the text stand for.
    pastes: Vec<String>,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum LastEdit {
    #[default]
    Other,
    Typing,
}

#[derive(Default)]
pub struct Composer {
    text: String,
    pub cursor: usize,
    anchor: Option<usize>,
    pastes: Vec<String>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last: LastEdit,
    /// The column that Up and Down keep.
    goal: Option<usize>,
    history: Vec<String>,
    browsing: Option<usize>,
    draft: String,
    /// The text that copy and cut keep, for paste.
    pub clipboard: String,
    /// The file of the prompt history of the project, when it has one.
    pub history_path: Option<std::path::PathBuf>,
}

/// One displayed row: its byte range in the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub start: usize,
    pub end: usize,
}

fn token(index: usize, text: &str) -> String {
    let lines = text.lines().count();
    if lines > 1 {
        format!("[paste #{} · {} lines]", index + 1, lines)
    } else {
        format!("[paste #{} · {} chars]", index + 1, text.chars().count())
    }
}

fn is_word(g: &str) -> bool {
    g.chars().any(|c| c.is_alphanumeric() || c == '_')
}

impl Composer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The ranges of the paste tokens, for their style.
    pub fn tokens(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (index, paste) in self.pastes.iter().enumerate() {
            let t = token(index, paste);
            let mut from = 0;
            while let Some(found) = self.text[from..].find(&t) {
                out.push((from + found, from + found + t.len()));
                from += found + t.len();
            }
        }
        out
    }

    fn token_at(&self, at: usize) -> Option<(usize, usize)> {
        self.tokens().into_iter().find(|(s, e)| at > *s && at < *e)
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| (anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { text: self.text.clone(), cursor: self.cursor, pastes: self.pastes.clone() }
    }

    /// Records an undo step before an edit. A run of typing is one step.
    fn begin(&mut self, kind: LastEdit) {
        if !(kind == LastEdit::Typing && self.last == LastEdit::Typing) {
            let snap = self.snapshot();
            if self.undo.last() != Some(&snap) {
                self.undo.push(snap);
                if self.undo.len() > 200 {
                    self.undo.remove(0);
                }
            }
        }
        self.redo.clear();
        self.last = kind;
        self.goal = None;
        self.browsing = None;
    }

    /// Ends a run of typing, such as after a move of the cursor.
    pub fn boundary(&mut self) {
        self.last = LastEdit::Other;
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else { return false };
        self.redo.push(self.snapshot());
        self.text = previous.text;
        self.pastes = previous.pastes;
        self.cursor = previous.cursor.min(self.text.len());
        self.anchor = None;
        self.last = LastEdit::Other;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(self.snapshot());
        self.text = next.text;
        self.pastes = next.pastes;
        self.cursor = next.cursor.min(self.text.len());
        self.anchor = None;
        self.last = LastEdit::Other;
        true
    }

    fn delete_range(&mut self, start: usize, end: usize) {
        self.text.replace_range(start..end, "");
        self.cursor = start;
        self.anchor = None;
    }

    fn delete_selection(&mut self) -> bool {
        match self.selection() {
            Some((s, e)) => {
                self.delete_range(s, e);
                true
            }
            None => {
                self.anchor = None;
                false
            }
        }
    }

    /// Inserts typed text.
    pub fn type_text(&mut self, text: &str) {
        let text = &*clean(text);
        if text.is_empty() {
            return;
        }
        let kind = if text.chars().all(|c| !c.is_whitespace()) { LastEdit::Typing } else { LastEdit::Other };
        self.begin(kind);
        self.delete_selection();
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
    }

    /// Inserts pasted text. A large paste becomes a token.
    pub fn paste(&mut self, text: &str) {
        let text = clean(&text.replace("\r\n", "\n").replace('\r', "\n")).into_owned();
        self.begin(LastEdit::Other);
        self.delete_selection();
        let insert = if text.lines().count() > PASTE_LINES || text.chars().count() > PASTE_CHARS {
            self.pastes.push(text.clone());
            token(self.pastes.len() - 1, &text)
        } else {
            text
        };
        self.text.insert_str(self.cursor, &insert);
        self.cursor += insert.len();
        self.last = LastEdit::Other;
    }

    pub fn newline(&mut self) {
        self.type_text("\n");
    }

    /// Replaces all text, as for history, a completion or a queued message.
    pub fn set(&mut self, text: &str) {
        self.begin(LastEdit::Other);
        self.text = text.to_string();
        self.cursor = self.text.len();
        self.anchor = None;
    }

    /// Empties the text. Undo brings it back with its pastes.
    pub fn clear(&mut self) {
        if !self.text.is_empty() {
            self.set("");
        }
        self.pastes.clear();
    }

    /// The text to send, with the pastes put back. It goes into the
    /// history, and the composer becomes empty.
    pub fn submit(&mut self) -> String {
        let mut text = self.text.clone();
        for (index, paste) in self.pastes.iter().enumerate() {
            text = text.replace(&token(index, paste), paste);
        }
        let shown = self.text.clone();
        if !shown.trim().is_empty() && self.history.last() != Some(&text) {
            self.history.push(text.clone());
        }
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
        self.pastes.clear();
        self.undo.clear();
        self.redo.clear();
        self.browsing = None;
        self.draft.clear();
        text
    }

    /// A composer with the prompt history of the project and its file.
    pub fn with_history(history: Vec<String>, history_path: Option<std::path::PathBuf>) -> Composer {
        Composer { history, history_path, ..Composer::default() }
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// Adds a message to the prompt history of the project.
    pub fn remember(&mut self, text: &str) {
        let Some(path) = &self.history_path else { return };
        let mut history = self.history.clone();
        if history.last().map(String::as_str) != Some(text) {
            history.push(text.to_string());
        }
        let skip = history.len().saturating_sub(500);
        let history = history[skip..].to_vec();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, serde_json::to_string(&history).unwrap_or_default());
        self.history = history;
    }

    fn prev(&self, at: usize) -> usize {
        if let Some((s, _)) = self.tokens().into_iter().find(|(s, e)| at > *s && at <= *e) {
            return s;
        }
        self.text[..at].grapheme_indices(true).next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn next(&self, at: usize) -> usize {
        if let Some((_, e)) = self.tokens().into_iter().find(|(s, e)| at >= *s && at < *e) {
            return e;
        }
        self.text[at..].graphemes(true).next().map(|g| at + g.len()).unwrap_or(at)
    }

    fn word_start(&self, at: usize) -> usize {
        let mut i = at;
        while i > 0 {
            let p = self.prev(i);
            if is_word(&self.text[p..i]) {
                break;
            }
            i = p;
        }
        while i > 0 {
            let p = self.prev(i);
            if !is_word(&self.text[p..i]) {
                break;
            }
            i = p;
        }
        i
    }

    fn word_end(&self, at: usize) -> usize {
        let mut i = at;
        while i < self.text.len() {
            let n = self.next(i);
            if is_word(&self.text[i..n]) {
                break;
            }
            i = n;
        }
        while i < self.text.len() {
            let n = self.next(i);
            if !is_word(&self.text[i..n]) {
                break;
            }
            i = n;
        }
        i
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..].find('\n').map(|i| at + i).unwrap_or(self.text.len())
    }

    fn move_to(&mut self, at: usize, select: bool) {
        if select {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = at;
        self.last = LastEdit::Other;
    }

    pub fn left(&mut self, select: bool) {
        let at = match (select, self.selection()) {
            (false, Some((s, _))) => s,
            _ => self.prev(self.cursor),
        };
        self.goal = None;
        self.move_to(at, select);
    }

    pub fn right(&mut self, select: bool) {
        let at = match (select, self.selection()) {
            (false, Some((_, e))) => e,
            _ => self.next(self.cursor),
        };
        self.goal = None;
        self.move_to(at, select);
    }

    pub fn word_left(&mut self, select: bool) {
        self.goal = None;
        let at = self.word_start(self.cursor);
        self.move_to(at, select);
    }

    pub fn word_right(&mut self, select: bool) {
        self.goal = None;
        let at = self.word_end(self.cursor);
        self.move_to(at, select);
    }

    pub fn home(&mut self, select: bool) {
        self.goal = None;
        let at = self.line_start(self.cursor);
        self.move_to(at, select);
    }

    pub fn end(&mut self, select: bool) {
        self.goal = None;
        let at = self.line_end(self.cursor);
        self.move_to(at, select);
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.len();
    }

    pub fn backspace(&mut self) {
        self.begin(LastEdit::Other);
        if self.delete_selection() || self.cursor == 0 {
            return;
        }
        let start = self.prev(self.cursor);
        self.delete_range(start, self.cursor);
    }

    pub fn delete(&mut self) {
        self.begin(LastEdit::Other);
        if self.delete_selection() || self.cursor >= self.text.len() {
            return;
        }
        let end = self.next(self.cursor);
        let start = self.cursor;
        self.delete_range(start, end);
    }

    pub fn delete_word_left(&mut self) {
        self.begin(LastEdit::Other);
        if self.delete_selection() {
            return;
        }
        let start = self.word_start(self.cursor);
        let end = self.cursor;
        self.delete_range(start, end);
    }

    pub fn delete_word_right(&mut self) {
        self.begin(LastEdit::Other);
        if self.delete_selection() {
            return;
        }
        let end = self.word_end(self.cursor);
        let start = self.cursor;
        self.delete_range(start, end);
    }

    /// Deletes to the start of the line, or the line break before it.
    pub fn kill_before(&mut self) {
        self.begin(LastEdit::Other);
        let start = self.line_start(self.cursor);
        let start = if start == self.cursor { self.prev(self.cursor) } else { start };
        self.clipboard = self.text[start..self.cursor].to_string();
        let end = self.cursor;
        self.delete_range(start, end);
    }

    /// Deletes to the end of the line, or the line break after it.
    pub fn kill_after(&mut self) {
        self.begin(LastEdit::Other);
        let end = self.line_end(self.cursor);
        let end = if end == self.cursor { self.next(self.cursor) } else { end };
        self.clipboard = self.text[self.cursor..end].to_string();
        let start = self.cursor;
        self.delete_range(start, end);
    }

    /// The selected text, with pastes put back.
    pub fn selected_text(&self) -> Option<String> {
        let (s, e) = self.selection()?;
        let mut text = self.text[s..e].to_string();
        for (index, paste) in self.pastes.iter().enumerate() {
            text = text.replace(&token(index, paste), paste);
        }
        Some(text)
    }

    pub fn copy(&mut self) -> Option<String> {
        let text = self.selected_text()?;
        self.clipboard = text.clone();
        Some(text)
    }

    pub fn cut(&mut self) -> Option<String> {
        let text = self.copy()?;
        self.begin(LastEdit::Other);
        self.delete_selection();
        Some(text)
    }

    pub fn paste_clipboard(&mut self) {
        if !self.clipboard.is_empty() {
            let text = self.clipboard.clone();
            self.paste(&text);
        }
    }

    /// The word at the cursor that starts with `@` or `/`: its start and
    /// the text after the sign.
    pub fn trigger(&self) -> Option<(char, usize, String)> {
        let before = &self.text[..self.cursor];
        let start = before.rfind(|c: char| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
        let word = &before[start..];
        let sign = word.chars().next()?;
        match sign {
            '@' => Some(('@', start, word[1..].to_string())),
            '/' if start == 0 => Some(('/', 0, word[1..].to_string())),
            _ => None,
        }
    }

    /// Replaces the text from `start` to the cursor.
    pub fn replace_back(&mut self, start: usize, text: &str) {
        self.begin(LastEdit::Other);
        self.text.replace_range(start..self.cursor, text);
        self.cursor = start + text.len();
        self.anchor = None;
    }

    /// The rows of the text at a width, wrapped at words.
    pub fn rows(&self, width_: usize) -> Vec<Row> {
        let width_ = width_.max(2);
        let mut rows = Vec::new();
        let mut line_start = 0;
        for line in self.text.split('\n') {
            let base = line_start;
            let mut start = 0;
            let mut used = 0;
            let mut last_space: Option<usize> = None;
            let mut index = 0;
            let graphemes: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
            while index < graphemes.len() {
                let (at, g) = graphemes[index];
                let w = width(g);
                if used + w > width_ && at > start {
                    let cut = match last_space {
                        Some(space) if space > start => space,
                        _ => at,
                    };
                    rows.push(Row { start: base + start, end: base + cut });
                    start = cut;
                    used = line[start..at].graphemes(true).map(width).sum();
                    last_space = None;
                    continue;
                }
                used += w;
                if g == " " {
                    last_space = Some(at + 1);
                }
                index += 1;
            }
            rows.push(Row { start: base + start, end: base + line.len() });
            line_start += line.len() + 1;
        }
        rows
    }

    /// The row and the column of the cursor at a width.
    pub fn cursor_position(&self, width_: usize) -> (usize, usize) {
        // At a soft wrap, the cursor belongs to the next row.
        let mut found = (0, 0);
        for (index, row) in self.rows(width_).iter().enumerate() {
            if row.start <= self.cursor && self.cursor <= row.end {
                found = (index, width(&self.text[row.start..self.cursor]));
            }
        }
        found
    }

    fn byte_at_column(&self, row: &Row, column: usize) -> usize {
        let mut used = 0;
        for (at, g) in self.text[row.start..row.end].grapheme_indices(true) {
            let w = width(g);
            if used + w > column {
                return row.start + at;
            }
            used += w;
        }
        row.end
    }

    /// Moves up one displayed row. It returns false at the first row.
    pub fn up(&mut self, width_: usize, select: bool) -> bool {
        let (row, column) = self.cursor_position(width_);
        if row == 0 {
            return false;
        }
        let goal = *self.goal.get_or_insert(column);
        let rows = self.rows(width_);
        let at = self.byte_at_column(&rows[row - 1], goal);
        self.move_to(at, select);
        self.goal = Some(goal);
        true
    }

    /// Moves down one displayed row. It returns false at the last row.
    pub fn down(&mut self, width_: usize, select: bool) -> bool {
        let (row, column) = self.cursor_position(width_);
        let rows = self.rows(width_);
        if row + 1 >= rows.len() {
            return false;
        }
        let goal = *self.goal.get_or_insert(column);
        let at = self.byte_at_column(&rows[row + 1], goal);
        self.move_to(at, select);
        self.goal = Some(goal);
        true
    }

    /// The previous entry of the history. The draft is kept.
    pub fn history_back(&mut self) -> bool {
        if self.history.is_empty() {
            return false;
        }
        let index = match self.browsing {
            Some(0) => return false,
            Some(i) => i - 1,
            None => {
                self.draft = self.text.clone();
                self.history.len() - 1
            }
        };
        self.text = self.history[index].clone();
        self.cursor = self.text.len();
        self.anchor = None;
        self.browsing = Some(index);
        true
    }

    /// The next entry of the history, then the draft.
    pub fn history_forward(&mut self) -> bool {
        let Some(index) = self.browsing else { return false };
        if index + 1 < self.history.len() {
            self.text = self.history[index + 1].clone();
            self.browsing = Some(index + 1);
        } else {
            self.text = std::mem::take(&mut self.draft);
            self.browsing = None;
        }
        self.cursor = self.text.len();
        self.anchor = None;
        true
    }

    pub fn browsing(&self) -> bool {
        self.browsing.is_some()
    }

    #[allow(dead_code)]
    pub fn token_inside(&self) -> bool {
        self.token_at(self.cursor).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_keeps_a_message_once_and_writes_its_file() {
        let path = std::env::temp_dir().join(format!("piton-history-{}", std::process::id())).join("history.json");
        let mut c = Composer::with_history(Vec::new(), Some(path.clone()));
        c.remember("one");
        c.remember("one");
        c.remember("two");
        assert_eq!(c.history(), ["one", "two"]);
        let saved: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved, ["one", "two"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        let mut without = Composer::default();
        without.remember("one");
        assert!(without.history().is_empty());
    }

    #[test]
    fn typing_is_one_undo_step_and_redo_returns() {
        let mut c = Composer::default();
        c.type_text("h");
        c.type_text("i");
        c.type_text(" ");
        c.type_text("x");
        assert_eq!(c.text(), "hi x");
        c.undo();
        assert_eq!(c.text(), "hi ");
        c.undo();
        assert_eq!(c.text(), "hi");
        c.undo();
        assert_eq!(c.text(), "");
        c.redo();
        assert_eq!(c.text(), "hi");
    }

    #[test]
    fn selection_words_and_graphemes() {
        let mut c = Composer::default();
        c.type_text("héllo wörld 日本");
        c.word_left(false);
        c.word_left(true);
        assert_eq!(c.selected_text().as_deref(), Some("wörld "));
        c.backspace();
        assert_eq!(c.text(), "héllo 日本");
        c.end(false);
        c.backspace();
        assert_eq!(c.text(), "héllo 日");
        c.delete_word_left();
        assert_eq!(c.text(), "héllo ");
    }

    #[test]
    fn large_paste_is_a_token_and_submits_in_full() {
        let mut c = Composer::default();
        c.type_text("look: ");
        let big: String = (0..40).map(|i| format!("line {i}\n")).collect();
        c.paste(&big);
        assert!(c.text().starts_with("look: [paste #1 · 40 lines]"), "{}", c.text());
        // Backspace takes the whole token.
        c.backspace();
        assert_eq!(c.text(), "look: ");
        c.paste(&big);
        c.type_text(" end");
        let sent = c.submit();
        assert_eq!(sent, format!("look: {big} end"));
        assert!(c.is_empty());
    }

    // piton: Chat.interface.composer
    #[test]
    fn undo_after_clear_brings_back_the_paste() {
        let mut c = Composer::default();
        let big: String = (0..20).map(|i| format!("line {i}\n")).collect();
        c.paste(&big);
        assert_eq!(c.text(), "[paste #1 · 20 lines]");
        c.clear();
        assert!(c.is_empty());
        assert!(c.undo());
        assert_eq!(c.submit(), big);
        // Redo empties the composer again, also its pastes.
        c.paste(&big);
        c.clear();
        c.undo();
        c.redo();
        assert!(c.is_empty() && c.tokens().is_empty());
    }

    // piton: Chat.interface.composer
    #[test]
    fn typed_and_pasted_control_characters_are_clean() {
        let mut c = Composer::default();
        c.paste("a\tb\u{1b}[2Jc\r\nd");
        assert_eq!(c.text(), "a   b[2Jc\nd");
        c.type_text("\u{7}");
        c.type_text("\t");
        assert_eq!(c.text(), "a   b[2Jc\nd    ");
    }

    #[test]
    fn rows_wrap_at_words_and_cursor_moves_by_rows() {
        let mut c = Composer::default();
        c.type_text("alpha beta gamma\ndelta");
        let rows = c.rows(11);
        let texts: Vec<&str> = rows.iter().map(|r| &c.text()[r.start..r.end]).collect();
        assert_eq!(texts, ["alpha beta ", "gamma", "delta"]);
        assert_eq!(c.cursor_position(11), (2, 5));
        assert!(c.up(11, false));
        assert_eq!(c.cursor_position(11), (1, 5));
        assert!(c.up(11, false));
        assert!(!c.up(11, false));
    }

    #[test]
    fn history_keeps_the_draft() {
        let mut c = Composer::default();
        c.type_text("first");
        c.submit();
        c.type_text("second");
        c.submit();
        c.type_text("draft");
        c.history_back();
        assert_eq!(c.text(), "second");
        c.history_back();
        assert_eq!(c.text(), "first");
        c.history_forward();
        c.history_forward();
        assert_eq!(c.text(), "draft");
    }

    #[test]
    fn triggers_for_completion() {
        let mut c = Composer::default();
        c.type_text("see @src/ma");
        assert_eq!(c.trigger(), Some(('@', 4, "src/ma".into())));
        c.clear();
        c.type_text("/mod");
        assert_eq!(c.trigger(), Some(('/', 0, "mod".into())));
        c.replace_back(0, "/model ");
        assert_eq!(c.text(), "/model ");
    }
}
