//! Dialogs: a picker with a search, a viewer, a text input, a form and a
//! confirmation. A dialog sits above the conversation and takes the keys
//! until it closes. Esc closes it first, before any other use of Esc.
//!
//! An overlay does not act itself. It returns an [`Outcome`], and the
//! application runs the same function that the slash command runs.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::theme::Theme;

/// What a choice or an input is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Purpose {
    Palette,
    Model,
    Profile,
    Reasoning,
    Sessions,
    /// A new title for the session file.
    Rename(std::path::PathBuf),
    /// Delete the session file.
    Delete(std::path::PathBuf),
    /// Esc during a turn: the turn stops after a yes.
    StopTurn,
    /// The start outside a git repository: git init after a yes.
    GitInit,
    /// Quit with work that the exit loses: it quits after a yes.
    Quit,
    /// Edit the file in the external editor.
    EditFile(std::path::PathBuf),
    /// The tool items: expand or collapse one.
    Tools,
    /// A declaration that relates to the selected one.
    Follow,
    /// The provider list of `/providers`.
    Providers,
    /// The model list of `/models`.
    Models,
    /// A provider preset for a new provider.
    ProviderPreset,
    /// The provider form: the name of the provider that it edits, if any.
    ProviderForm(Option<String>),
    /// The key form of a provider.
    KeyForm(String),
    /// The key form of a web search provider.
    WebKey(String),
    /// The confirmation of the plain-text credential file for a provider.
    FileStore(String),
    /// Remove the key of a provider.
    RemoveKey(String),
    /// Remove a provider, or reset a built-in one.
    RemoveProvider(String),
    /// The models that a provider lists.
    Discovered(String),
    /// The model form: the name of the model that it edits, if any.
    ModelForm(Option<String>),
    /// Remove a model, or reset a built-in one.
    RemoveModel(String),
    /// The choice of a profile for a default model.
    ProfileDefault(String),
    /// What to do after a failed connection test of a provider.
    ProbeFailed(String),
    /// The access mode of the session.
    AccessMode,
    BeforeWriting,
    /// The project of an import.
    ImportProject,
    /// The preview of an import of the project.
    ImportStart(std::path::PathBuf),
    ImportProgress,
    /// The destination of a build or a correction.
    Build,
    /// The note of the user for the agent.
    BuildNote,
    /// What follows after an agent ended.
    BuildEnded,
    TestRun,
    /// A new test, or one that the user edits.
    TestWrite,
    TestList,
    TestDelete(Box<piton_chat_core::test_files::Known>),
    TestFix,
    TestResults,
    /// The errors or the unused parts of the specification.
    SpecFindings(super::spec::Kind),
    /// Revert the edits: the entry of each call and its place there.
    Undo(Vec<(usize, usize)>),
    /// The decision model of an import, and the project of the preview that
    /// opened its dialog.
    Judge(Option<std::path::PathBuf>),
    None,
}

/// The kind of a form field.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    Text,
    /// A sentence or more: the field shows all of it on several lines.
    Prose,
    /// A secret: the field shows dots, and paste removes white space.
    Masked,
    /// A number, or empty for unknown.
    Number,
    /// One of the values, as value and label.
    Choice(Vec<(String, String)>),
}

#[derive(Debug, Clone)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub value: String,
    pub kind: FieldKind,
    pub help: String,
    pub required: bool,
    /// The text that an empty field shows.
    pub placeholder: String,
}

impl Field {
    pub fn text(key: &str, label: &str, value: impl Into<String>, help: &str) -> Field {
        Field { key: key.into(), label: label.into(), value: value.into(), kind: FieldKind::Text, help: help.into(), required: false, placeholder: String::new() }
    }

    pub fn required(mut self) -> Field {
        self.required = true;
        self
    }

    pub fn empty(mut self, placeholder: &str) -> Field {
        self.placeholder = placeholder.into();
        self
    }

    pub fn kind(mut self, kind: FieldKind) -> Field {
        self.kind = kind;
        self
    }
}

/// A form with fields. Enter saves; the application checks the values
/// again and can show an error on a field.
pub struct Form {
    pub title: String,
    pub purpose: Purpose,
    pub fields: Vec<Field>,
    pub focus: usize,
    /// The characters of the focused field after the cursor.
    pub after: usize,
    pub error: Option<String>,
    /// A text above the fields.
    pub intro: String,
    /// A second way to save: the letter with Ctrl, and its label. The value
    /// `also` then says yes.
    pub also: Option<(char, &'static str)>,
}

/// A task that runs, such as a connection test. Esc closes the overlay;
/// the result then goes to the provider status only.
pub struct Busy {
    pub title: String,
    pub text: String,
    pub since: std::time::Instant,
}

/// One entry of a picker.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// The value that a choice returns.
    pub key: String,
    pub label: String,
    pub detail: String,
    /// A group heading, such as the provider of a model.
    pub group: String,
    /// When set, the entry cannot be chosen, and this says why.
    pub disabled: Option<String>,
    /// A mark for the current value.
    pub current: bool,
}

/// The action of an extra that deletes. The Delete key runs it.
pub const DELETE: char = 'd';

/// Extra keys of a picker, such as `r` to rename a session.
#[derive(Debug, Clone)]
pub struct Extra {
    pub key: char,
    pub name: &'static str,
}

pub struct Picker {
    pub title: String,
    pub purpose: Purpose,
    pub entries: Vec<Entry>,
    pub filter: String,
    pub selected: usize,
    pub extras: Vec<Extra>,
    pub hint: String,
    /// The tabs of the dialog and the current one. Tab and Shift-Tab change
    /// it; the application opens the other tab.
    pub tabs: Vec<&'static str>,
    pub tab: usize,
    /// False for a short list of choices that needs no search.
    pub search: bool,
}

pub struct Viewer {
    pub title: String,
    pub lines: Vec<Line<'static>>,
    /// The details that d shows after the lines, or none.
    pub details: Option<Vec<Line<'static>>>,
    pub show_details: bool,
    /// Esc goes back to the view under it, so the keys say back.
    pub back: bool,
    /// The viewer uses the full width, as a diff needs.
    pub wide: bool,
    /// The lines wrapped for a width, and that width.
    wrapped: (usize, Vec<Line<'static>>),
    pub scroll: usize,
    pub height: usize,
    /// A file that `e` opens in the external editor.
    pub file: Option<std::path::PathBuf>,
    pub purpose: Purpose,
    /// The keys that act on what the viewer shows. Enter is the first one.
    pub actions: Vec<Extra>,
}

pub struct Input {
    pub title: String,
    pub purpose: Purpose,
    pub help: String,
    pub value: String,
    pub error: Option<String>,
}

pub struct Confirm {
    pub title: String,
    pub text: String,
    pub purpose: Purpose,
}

pub enum Overlay {
    Picker(Picker),
    Viewer(Viewer),
    Input(Input),
    Confirm(Confirm),
    Form(Form),
    Busy(Busy),
    Settings(Box<super::settings::Sheet>),
}

/// The result of a key in an overlay.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Nothing for the application to do.
    Stay,
    Close,
    Chosen(Purpose, String),
    /// An extra key of a picker on an entry.
    Extra(Purpose, char, String),
    Submitted(Purpose, String),
    /// A change or a link of the settings window.
    Settings(super::settings::Act),
    Confirmed(Purpose),
    /// The values of a form, by field key.
    Saved(Purpose, std::collections::BTreeMap<String, String>),
    /// Tab or Shift-Tab in a dialog with tabs: the purpose and the step.
    Tab(Purpose, isize),
}

/// A fuzzy score: each character of the filter must occur in order.
/// Adjacent characters and matches at word starts score more. `None` is
/// no match.
pub fn score(filter: &str, text: &str) -> Option<i64> {
    if filter.is_empty() {
        return Some(0);
    }
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut score = 0i64;
    let mut position = 0usize;
    let mut last: Option<usize> = None;
    for wanted in filter.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let found = (position..text.len()).find(|i| text[*i] == wanted)?;
        score += 10;
        if last.is_some_and(|l| l + 1 == found) {
            score += 15;
        }
        if found == 0 || !text[found - 1].is_alphanumeric() {
            score += 10;
        }
        score -= (found - position) as i64;
        last = Some(found);
        position = found + 1;
    }
    Some(score)
}

impl Picker {
    pub fn new(title: impl Into<String>, purpose: Purpose, entries: Vec<Entry>) -> Picker {
        let selected = entries.iter().position(|e| e.current).unwrap_or(0);
        Picker { title: title.into(), purpose, entries, filter: String::new(), selected, extras: Vec::new(), hint: String::new(), tabs: Vec::new(), tab: 0, search: true }
    }

    /// The entries that match the filter, best first when a filter is
    /// set, else in their order.
    pub fn visible(&self) -> Vec<usize> {
        let mut out: Vec<(i64, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let text = format!("{} {} {}", e.label, e.group, e.detail);
                let label = score(&self.filter, &e.label);
                score(&self.filter, &text).map(|s| (label.map(|l| l + 50).unwrap_or(s), i))
            })
            .collect();
        if !self.filter.is_empty() {
            out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        }
        out.into_iter().map(|(_, i)| i).collect()
    }

    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let visible = self.visible();
        let selected = self.selected.min(visible.len().saturating_sub(1));
        match key.code {
            KeyCode::Esc if !self.filter.is_empty() => {
                self.filter.clear();
                self.selected = 0;
            }
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('c') if ctrl => return Outcome::Close,
            KeyCode::Tab if !self.tabs.is_empty() => return Outcome::Tab(self.purpose.clone(), 1),
            KeyCode::BackTab if !self.tabs.is_empty() => return Outcome::Tab(self.purpose.clone(), -1),
            KeyCode::Up => self.selected = selected.saturating_sub(1),
            KeyCode::Char('p') if ctrl => self.selected = selected.saturating_sub(1),
            KeyCode::Down => self.selected = (selected + 1).min(visible.len().saturating_sub(1)),
            KeyCode::Char('n') if ctrl => self.selected = (selected + 1).min(visible.len().saturating_sub(1)),
            KeyCode::PageUp => self.selected = selected.saturating_sub(10),
            KeyCode::PageDown => self.selected = (selected + 10).min(visible.len().saturating_sub(1)),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = visible.len().saturating_sub(1),
            KeyCode::Enter => {
                if let Some(entry) = visible.get(selected).map(|i| &self.entries[*i]) {
                    if entry.disabled.is_some() {
                        return Outcome::Stay;
                    }
                    return Outcome::Chosen(self.purpose.clone(), entry.key.clone());
                }
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.selected = 0;
            }
            KeyCode::Char('u') if ctrl => {
                self.filter.clear();
                self.selected = 0;
            }
            // An extra key works with Alt, or alone while the filter is
            // empty.
            // Delete is the only key that deletes. The action asks first.
            // piton: Workstation.keys
            KeyCode::Delete if self.extras.iter().any(|e| e.key == DELETE) => {
                if let Some(entry) = visible.get(selected).map(|i| &self.entries[*i]) {
                    return Outcome::Extra(self.purpose.clone(), DELETE, entry.key.clone());
                }
            }
            KeyCode::Char(c) if c != DELETE && self.extras.iter().any(|e| e.key == c) && (self.filter.is_empty() || key.modifiers.contains(KeyModifiers::ALT)) => {
                if let Some(entry) = visible.get(selected).map(|i| &self.entries[*i]) {
                    return Outcome::Extra(self.purpose.clone(), c, entry.key.clone());
                }
            }
            KeyCode::Char(c) if !ctrl && self.search => {
                self.filter.push(c);
                self.selected = 0;
            }
            _ => {}
        }
        Outcome::Stay
    }
}

impl Viewer {
    pub fn new(title: impl Into<String>, lines: Vec<Line<'static>>) -> Viewer {
        Viewer { title: title.into(), lines, details: None, show_details: false, back: false, wide: false, wrapped: (0, Vec::new()), scroll: 0, height: 10, file: None, purpose: Purpose::None, actions: Vec::new() }
    }

    /// Replaces the lines and keeps the place.
    pub fn set_lines(&mut self, lines: Vec<Line<'static>>) {
        self.lines = lines;
        self.wrapped = (0, Vec::new());
    }

    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let max = self.wrapped.1.len().saturating_sub(self.height);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Close,
            KeyCode::Char('c') if ctrl => return Outcome::Close,
            KeyCode::Enter if !self.actions.is_empty() => return Outcome::Extra(self.purpose.clone(), self.actions[0].key, String::new()),
            KeyCode::Char(c) if !ctrl && self.actions.iter().any(|a| a.key == c) => return Outcome::Extra(self.purpose.clone(), c, String::new()),
            KeyCode::Up | KeyCode::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll = (self.scroll + 1).min(max),
            KeyCode::PageUp | KeyCode::Char('b') => self.scroll = self.scroll.saturating_sub(self.height.saturating_sub(1)),
            KeyCode::PageDown | KeyCode::Char(' ') => self.scroll = (self.scroll + self.height.saturating_sub(1)).min(max),
            KeyCode::Home | KeyCode::Char('g') => self.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => self.scroll = max,
            KeyCode::Char('d') if self.details.is_some() => {
                self.show_details = !self.show_details;
                self.wrapped = (0, Vec::new());
            }
            KeyCode::Char('e') => {
                if let Some(file) = &self.file {
                    return Outcome::Chosen(Purpose::EditFile(file.clone()), String::new());
                }
            }
            _ => {}
        }
        Outcome::Stay
    }
}

impl Input {
    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('c') if ctrl => return Outcome::Close,
            KeyCode::Enter => return Outcome::Submitted(self.purpose.clone(), self.value.clone()),
            KeyCode::Backspace => {
                self.value.pop();
            }
            KeyCode::Char('u') if ctrl => self.value.clear(),
            KeyCode::Char(c) if !ctrl => self.value.push(c),
            _ => {}
        }
        self.error = None;
        Outcome::Stay
    }
}

impl Form {
    pub fn new(title: impl Into<String>, purpose: Purpose, fields: Vec<Field>) -> Form {
        Form { title: title.into(), purpose, fields, focus: 0, after: 0, error: None, intro: String::new(), also: None }
    }

    /// Shows an error and moves the focus to the field of `key`, if any.
    pub fn fail(&mut self, key: Option<&str>, error: impl Into<String>) {
        if let Some(index) = key.and_then(|key| self.fields.iter().position(|f| f.key == key)) {
            self.focus = index;
            self.after = 0;
        }
        self.error = Some(error.into());
    }

    pub fn values(&self) -> std::collections::BTreeMap<String, String> {
        self.fields.iter().map(|f| (f.key.clone(), f.value.trim().to_string())).collect()
    }

    /// The place of the cursor in the value, in bytes.
    fn cursor(&self) -> usize {
        let value = &self.fields[self.focus].value;
        value.char_indices().rev().take(self.after).last().map_or(value.len(), |(i, _)| i)
    }

    /// The characters from the cursor to the start of a word beside it.
    fn word(&self, back: bool) -> usize {
        let (before, after) = self.fields[self.focus].value.split_at(self.cursor());
        fn count(chars: impl Iterator<Item = char>) -> usize {
            let mut seen = false;
            chars.take_while(|c| { let go = !(seen && c.is_whitespace()); seen |= !c.is_whitespace(); go }).count()
        }
        if back { count(before.chars().rev()) } else { count(after.chars()) }
    }

    fn cycle(&mut self, step: isize) {
        let field = &mut self.fields[self.focus];
        if let FieldKind::Choice(options) = &field.kind {
            if options.is_empty() {
                return;
            }
            let current = options.iter().position(|(v, _)| *v == field.value).unwrap_or(0) as isize;
            let next = (current + step).rem_euclid(options.len() as isize) as usize;
            field.value = options[next].0.clone();
        }
    }

    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let count = self.fields.len();
        let choice = matches!(self.fields[self.focus].kind, FieldKind::Choice(_));
        let also = ctrl && self.also.is_some_and(|(c, _)| key.code == KeyCode::Char(c));
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('c') if ctrl => return Outcome::Close,
            KeyCode::Tab | KeyCode::Down => {
                self.focus = (self.focus + 1) % count;
                self.after = 0;
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.focus = (self.focus + count - 1) % count;
                self.after = 0;
            }
            KeyCode::Left if choice => self.cycle(-1),
            KeyCode::Right | KeyCode::Char(' ') if choice => self.cycle(1),
            KeyCode::Enter | KeyCode::Char(_) if key.code == KeyCode::Enter || ctrl && key.code == KeyCode::Char('s') || also => {
                for (index, field) in self.fields.iter().enumerate() {
                    let value = field.value.trim();
                    let problem = if field.required && value.is_empty() {
                        Some(format!("{} is required", field.label))
                    } else if field.kind == FieldKind::Number && !value.is_empty() && value.parse::<f64>().is_err() {
                        Some(format!("{} must be a number, or empty for unknown", field.label))
                    } else {
                        None
                    };
                    if let Some(problem) = problem {
                        self.focus = index;
                        self.after = 0;
                        self.error = Some(problem);
                        return Outcome::Stay;
                    }
                }
                let mut values = self.values();
                if also {
                    values.insert("also".into(), "yes".into());
                }
                return Outcome::Saved(self.purpose.clone(), values);
            }
            // The dots of a secret do not show a place, so its cursor stays
            // at the end.
            KeyCode::Left | KeyCode::Right | KeyCode::Home if self.fields[self.focus].kind == FieldKind::Masked => {}
            KeyCode::Left => {
                let step = if ctrl { self.word(true) } else { 1 };
                self.after = (self.after + step).min(self.fields[self.focus].value.chars().count());
            }
            KeyCode::Right => {
                let step = if ctrl { self.word(false) } else { 1 };
                self.after = self.after.saturating_sub(step);
            }
            KeyCode::Home if !choice => self.after = self.fields[self.focus].value.chars().count(),
            KeyCode::End if !choice => self.after = 0,
            KeyCode::Backspace | KeyCode::Char('w') if !choice && (key.code == KeyCode::Backspace || ctrl) => {
                let word = key.code != KeyCode::Backspace || key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
                for _ in 0..if word { self.word(true) } else { 1 } {
                    let at = self.cursor();
                    if at > 0 {
                        let value = &mut self.fields[self.focus].value;
                        let start = value[..at].char_indices().last().map_or(0, |(i, _)| i);
                        value.remove(start);
                    }
                }
            }
            KeyCode::Delete if !choice && self.after > 0 => {
                let at = self.cursor();
                self.fields[self.focus].value.remove(at);
                self.after -= 1;
            }
            KeyCode::Char('u') if ctrl && !choice => {
                self.fields[self.focus].value.clear();
                self.after = 0;
            }
            KeyCode::Char(c) if !ctrl && !choice => {
                let at = self.cursor();
                self.fields[self.focus].value.insert(at, c);
            }
            _ => return Outcome::Stay,
        }
        self.error = None;
        Outcome::Stay
    }

    fn paste(&mut self, text: &str) {
        let at = self.cursor();
        let field = &mut self.fields[self.focus];
        match field.kind {
            // A pasted key often ends with a line break. It must not save
            // the form, and it must not become part of the key.
            FieldKind::Masked => field.value.push_str(&text.split_whitespace().collect::<String>()),
            FieldKind::Choice(_) => {}
            FieldKind::Prose => field.value.insert_str(at, &text.split_whitespace().collect::<Vec<_>>().join(" ")),
            _ => field.value.insert_str(at, text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")),
        }
        self.error = None;
    }
}

impl Overlay {
    pub fn on_key(&mut self, key: KeyEvent) -> Outcome {
        match self {
            Overlay::Form(form) => form.on_key(key),
            Overlay::Settings(sheet) => sheet.on_key(key),
            Overlay::Busy(_) => match key.code {
                KeyCode::Esc => Outcome::Close,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Outcome::Close,
                _ => Outcome::Stay,
            },
            Overlay::Picker(picker) => picker.on_key(key),
            Overlay::Viewer(viewer) => viewer.on_key(key),
            Overlay::Input(input) => input.on_key(key),
            Overlay::Confirm(confirm) => match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => Outcome::Confirmed(confirm.purpose.clone()),
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => Outcome::Close,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Outcome::Close,
                _ => Outcome::Stay,
            },
        }
    }

    pub fn paste(&mut self, text: &str) {
        match self {
            Overlay::Picker(picker) => picker.filter.push_str(text.lines().next().unwrap_or("")),
            Overlay::Input(input) => input.value.push_str(text.lines().next().unwrap_or("")),
            Overlay::Form(form) => form.paste(text),
            Overlay::Settings(sheet) => sheet.paste(text),
            _ => {}
        }
    }
}

/// The area of a dialog: its wanted size, centered, inside the screen. A
/// small terminal gives the dialog the whole area.
pub(super) fn area_of(screen: Rect, width: u16, height: u16) -> Rect {
    let small = screen.width < 72 || screen.height < 20;
    let margin_x = if small { 0 } else { 4 };
    let margin_y = if small { 0 } else { 2 };
    let width = width.min(screen.width.saturating_sub(margin_x)).max(20.min(screen.width));
    let height = height.min(screen.height.saturating_sub(margin_y)).max(3.min(screen.height));
    Rect { x: screen.x + (screen.width - width) / 2, y: screen.y + (screen.height.saturating_sub(height)) / 3, width, height }
}

/// Draws a raised dialog frame with the title at the top and the keys on the
/// bottom border. The function returns the inner area, with a margin of one
/// column at each side.
// piton: Workstation.views
pub(super) fn open_box(frame: &mut Frame, area: Rect, title: &str, hint: &str, theme: &Theme) -> Rect {
    // A dialog that fills the screen needs no shadow.
    let screen = frame.area();
    let inner = if area.width + 2 >= screen.width { super::widgets::frame_flat(frame, area, title, theme) } else { super::widgets::frame_box(frame, area, title, theme) };
    if !hint.is_empty() && area.width > 6 && area.height > 1 {
        let room = area.width.saturating_sub(4) as usize;
        let label = super::text::truncate(&format!(" {hint} "), room, "…");
        let width = unicode_width::UnicodeWidthStr::width(label.as_str()) as u16;
        let at = Rect { x: area.x + area.width - 2 - width, y: area.y + area.height - 1, width, height: 1 };
        frame.render_widget(Paragraph::new(Span::styled(label, theme.ws.raised.patch(theme.dim))), at);
    }
    Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner }
}

fn text_width(text: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(text)
}

/// A row of actions: each key in the accent, then its word.
const CURSOR: char = '▏';

/// The value of the focused field with the cursor in it.
fn marked(form: &Form) -> String {
    let mut value = form.fields[form.focus].value.clone();
    value.insert(form.cursor(), CURSOR);
    value
}

/// The lines of a text in a width. A space at the end stays, because the
/// user still writes.
fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_inclusive(' ') {
        let long = |line: &String| super::text::width(line) + super::text::width(word.trim_end()) > width;
        if long(out.last().unwrap()) && !out.last().unwrap().is_empty() {
            out.push(String::new());
        }
        for c in word.chars() {
            if super::text::width(out.last().unwrap()) >= width && c != ' ' {
                out.push(String::new());
            }
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

fn actions(items: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, (key, word)) in items.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("   "));
        }
        spans.push(Span::styled(format!("[{key}]"), theme.accent.add_modifier(Modifier::BOLD)));
        spans.push(Span::raw(format!(" {word}")));
    }
    Line::from(spans)
}

pub fn draw(frame: &mut Frame, overlay: &mut Overlay, theme: &Theme) {
    // A dialog leaves the menu bar and the status line visible.
    let full = frame.area();
    let screen = if full.height > 12 { Rect { y: full.y + 1, height: full.height - 2, ..full } } else { full };
    match overlay {
        Overlay::Settings(sheet) => super::settings::draw(frame, sheet, screen, theme),
        Overlay::Picker(picker) => {
            // The box fits the entries, their group headings and the search.
            let groups = picker.entries.iter().map(|e| &e.group).filter(|g| !g.is_empty()).collect::<std::collections::BTreeSet<_>>().len() as u16;
            let tabs = u16::from(!picker.tabs.is_empty()) * 2;
            let hint = u16::from(!picker.hint.is_empty()) + u16::from(!picker.extras.is_empty());
            let wanted = picker.entries.len() as u16 + groups * 2 + 4 + tabs + hint;
            let label_max = picker.entries.iter().map(|e| text_width(&e.label)).max().unwrap_or(10);
            let content = picker.entries.iter().map(|e| label_max + text_width(&e.detail) + 12).max().unwrap_or(40).max(text_width(&picker.hint) + 6);
            // Tabs of one dialog keep one width, so a switch does not jump.
            let width = if picker.tabs.is_empty() { (content as u16).clamp(56, 100) } else { 100 };
            let area = area_of(screen, width, wanted.max(10));
            // The action keys come first, so a narrow box does not cut them.
            let mut keys: Vec<String> = Vec::new();
            if !picker.tabs.is_empty() {
                keys.push("Tab switch".into());
            }
            keys.push("Enter choose".into());
            keys.push("Esc close".into());
            let inner = open_box(frame, area, &picker.title, &keys.join(" · "), theme);
            let mut y = inner.y;
            if !picker.tabs.is_empty() {
                super::sheet::tabs(frame, Rect { y, height: 1, ..inner }, &picker.tabs, picker.tab, theme);
                y += 2;
            }
            // The search comes first.
            if picker.search {
                let filter = Line::from(vec![Span::styled("Search ", theme.dim), Span::styled("› ", theme.accent), Span::raw(picker.filter.clone()), Span::styled("▏", theme.accent)]);
                frame.render_widget(Paragraph::new(filter), Rect { y, height: 1, ..inner });
                y += 1;
            }
            if !picker.hint.is_empty() {
                frame.render_widget(Paragraph::new(Line::from(Span::styled(picker.hint.clone(), theme.faint))), Rect { y, height: 1, ..inner });
                y += 1;
            }
            // The extra keys work on the selected row while the search is empty.
            // During a search, they need Alt, and the line says so.
            if !picker.extras.is_empty() {
                let lead = if picker.purpose == Purpose::Build {
                    // The note belongs to each destination.
                    ""
                } else if picker.filter.is_empty() { "On the selected row: " } else { "On the selected row, with Alt: " };
                let mut spans = vec![Span::styled(lead, theme.faint)];
                for (index, extra) in picker.extras.iter().enumerate() {
                    if index > 0 {
                        spans.push(Span::styled(" · ", theme.faint));
                    }
                    spans.push(Span::styled(if extra.key == DELETE { "Del".to_string() } else { extra.key.to_string() }, theme.accent));
                    spans.push(Span::styled(format!(" {}", extra.name), theme.dim));
                }
                let line = super::text::truncate_line(Line::from(spans), inner.width as usize, "…");
                frame.render_widget(Paragraph::new(line), Rect { y, height: 1, ..inner });
                y += 1;
            }
            y += 1;
            let list_area = Rect { y, height: (inner.y + inner.height).saturating_sub(y), ..inner };
            let visible = picker.visible();
            picker.selected = picker.selected.min(visible.len().saturating_sub(1));
            let mut lines: Vec<Line> = Vec::new();
            let mut selected_line = 0;
            let mut last_group = String::new();
            let width = list_area.width as usize;
            // A long label gets the space that no detail needs.
            let detail_width = visible.iter().map(|i| &picker.entries[*i]).map(|e| text_width(&e.detail) + e.disabled.as_ref().map_or(0, |d| text_width(d) + 3)).max().unwrap_or(0);
            let label_width = visible.iter().map(|i| text_width(&picker.entries[*i].label)).max().unwrap_or(10).min((width / 2).max(width.saturating_sub(detail_width + 6))) + 4;
            for (position, index) in visible.iter().enumerate() {
                let entry = &picker.entries[*index];
                if picker.filter.is_empty() && entry.group != last_group && !entry.group.is_empty() {
                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }
                    lines.push(Line::from(Span::styled(entry.group.clone(), theme.dim.add_modifier(Modifier::BOLD))));
                    last_group = entry.group.clone();
                }
                let is_selected = position == picker.selected;
                if is_selected {
                    selected_line = lines.len();
                }
                // The focus is a mark and a band; the current choice is a
                // separate mark at the right of the label.
                let marker = if is_selected { "› " } else { "  " };
                let current = if entry.current { format!(" {}", theme.ws.frame.check) } else { String::new() };
                let base = if is_selected { theme.selection } else { Style::default() };
                let label_style = match (is_selected, entry.disabled.is_some()) {
                    (_, true) => base.patch(theme.dim),
                    (true, false) => base.add_modifier(Modifier::BOLD),
                    (false, false) => base,
                };
                let detail = match &entry.disabled {
                    Some(why) if entry.detail.is_empty() => why.clone(),
                    Some(why) => format!("{} · {why}", entry.detail),
                    None => entry.detail.clone(),
                };
                let label = super::text::truncate(&entry.label, label_width.saturating_sub(4 + current.chars().count()), "…");
                let pad = label_width.saturating_sub(2 + text_width(&label) + text_width(&current));
                let room = width.saturating_sub(label_width + 1);
                let detail = super::text::truncate(&detail, room, "…");
                let mut spans = vec![
                    Span::styled(marker, base.patch(theme.accent)),
                    Span::styled(label, label_style),
                    Span::styled(current, base.patch(theme.accent)),
                    Span::styled(" ".repeat(pad), base),
                    Span::styled(detail, base.patch(theme.dim)),
                ];
                if is_selected {
                    let used: usize = spans.iter().map(|s| text_width(&s.content)).sum();
                    spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), base));
                }
                lines.push(Line::from(spans));
            }
            if visible.is_empty() {
                let text = if picker.entries.is_empty() { "  nothing here yet" } else { "  nothing matches; Esc clears the search" };
                lines.push(Line::from(Span::styled(text, theme.dim)));
            }
            let height = list_area.height as usize;
            let first = selected_line.saturating_sub(height.saturating_sub(2));
            let shown: Vec<Line> = lines.into_iter().skip(first).take(height).collect();
            frame.render_widget(Paragraph::new(shown), list_area);
        }
        Overlay::Viewer(viewer) => {
            let width = if viewer.wide { screen.width } else { screen.width.saturating_sub(4).min(110) };
            let inner_width = width.saturating_sub(4) as usize;
            if viewer.wrapped.0 != inner_width {
                let mut all = viewer.lines.clone();
                if let (true, Some(details)) = (viewer.show_details, &viewer.details) {
                    all.push(Line::default());
                    all.extend(details.iter().cloned());
                }
                let wrapped = super::text::rewrap(all, inner_width.max(10), 2);
                viewer.wrapped = (inner_width, wrapped);
            }
            let total = viewer.wrapped.1.len();
            let area = area_of(screen, width, total as u16 + 2);
            // The keys state the lines that show, so they need the height now.
            viewer.height = area.height.saturating_sub(2) as usize;
            viewer.scroll = viewer.scroll.min(total.saturating_sub(viewer.height));
            let mut keys: Vec<String> = viewer.actions.iter().map(|a| format!("{} {}", a.key, a.name)).collect();
            if total > viewer.height {
                keys.push(format!("↑↓ PgUp PgDn · {}–{} of {}", viewer.scroll + 1, (viewer.scroll + viewer.height).min(total), total));
            }
            if viewer.details.is_some() {
                keys.push(if viewer.show_details { "d fewer details".into() } else { "d details".into() });
            }
            if viewer.file.is_some() {
                keys.push("e edit".into());
            }
            keys.push(if viewer.back { "Esc back".into() } else { "Esc close".into() });
            let inner = open_box(frame, area, &viewer.title, &keys.join(" · "), theme);
            viewer.height = inner.height as usize;
            viewer.scroll = viewer.scroll.min(total.saturating_sub(viewer.height));
            let shown: Vec<Line> = viewer.wrapped.1.iter().skip(viewer.scroll).take(viewer.height).cloned().collect();
            frame.render_widget(Paragraph::new(shown), inner);
        }
        Overlay::Input(input) => {
            let area = area_of(screen, 72, 8 + u16::from(input.error.is_some()));
            let inner = open_box(frame, area, &input.title, "", theme);
            let mut lines = vec![
                Line::from(Span::styled(input.help.clone(), theme.dim)),
                Line::default(),
                Line::from(vec![Span::styled("› ", theme.accent), Span::styled(input.value.clone(), Style::default().add_modifier(Modifier::BOLD)), Span::styled("▏", theme.accent)]),
            ];
            if let Some(error) = &input.error {
                lines.push(Line::from(Span::styled(format!("  {} {error}", theme.glyphs.fail), theme.error)));
            }
            lines.push(Line::default());
            lines.push(actions(&[("Enter", "Save"), ("Esc", "Cancel")], theme));
            frame.render_widget(Paragraph::new(lines), inner);
        }
        Overlay::Form(form) => {
            let label_width = form.fields.iter().map(|f| f.label.chars().count()).max().unwrap_or(10).min(28) + 2;
            let intro_lines = if form.intro.is_empty() { 0 } else { form.intro.lines().count() as u16 + 1 };
            // A sentence wraps in the width of the dialog.
            let room = (screen.width.saturating_sub(8).min(78) as usize).saturating_sub(label_width + 4).max(10);
            let prose: Vec<Vec<String>> = form.fields.iter().enumerate().map(|(n, f)| if f.kind == FieldKind::Prose { wrapped(&if n == form.focus { marked(form) } else { f.value.clone() }, room) } else { Vec::new() }).collect();
            let more: usize = prose.iter().map(|l| l.len().saturating_sub(1)).sum();
            let height = (form.fields.len() + more) as u16 + intro_lines + 8;
            let area = area_of(screen, 84, height);
            let inner = open_box(frame, area, &form.title, "Tab next field · ←→ change a choice", theme);
            let mut lines: Vec<Line> = Vec::new();
            for line in form.intro.lines() {
                lines.push(Line::from(Span::styled(line.to_string(), theme.dim)));
            }
            if !form.intro.is_empty() {
                lines.push(Line::default());
            }
            let value_width = (inner.width as usize).saturating_sub(label_width + 4);
            for (index, field) in form.fields.iter().enumerate() {
                let focused = index == form.focus;
                let marker = if focused { "› " } else { "  " };
                let mark = if field.required { "*" } else { " " };
                let shown = match &field.kind {
                    FieldKind::Masked if field.value.is_empty() => String::new(),
                    FieldKind::Masked => format!("{} ({} characters)", "•".repeat(field.value.chars().count().min(24)), field.value.chars().count()),
                    FieldKind::Choice(options) => {
                        let label = options.iter().find(|(v, _)| *v == field.value).map(|(_, l)| l.clone()).unwrap_or_else(|| field.value.clone());
                        if focused { format!("‹ {label} ›") } else { label }
                    }
                    _ if focused => marked(form),
                    _ => field.value.clone(),
                };
                let shown = if focused && field.kind == FieldKind::Masked { format!("{shown}{CURSOR}") } else { shown };
                let (shown, rest) = match prose[index].split_first() {
                    Some((first, rest)) => (first.clone(), rest),
                    None => (shown, &[][..]),
                };
                // A long value shows the part where the cursor is.
                let count = shown.chars().count();
                let shown = if field.kind != FieldKind::Prose && count > value_width && value_width > 2 {
                    let place = shown.chars().position(|c| c == CURSOR).unwrap_or(0);
                    let skip = (place + 2).saturating_sub(value_width);
                    format!("{}{}", if skip > 0 { "…" } else { "" }, shown.chars().skip(skip + usize::from(skip > 0)).take(value_width - usize::from(skip > 0)).collect::<String>())
                } else { shown };
                let empty = field.value.is_empty() && !matches!(field.kind, FieldKind::Choice(_));
                let mut spans = vec![
                    Span::styled(marker, theme.accent),
                    Span::styled(format!("{:<width$}", format!("{}{mark}", field.label), width = label_width), if focused { theme.heading.add_modifier(Modifier::BOLD) } else { theme.dim }),
                ];
                if empty && !focused {
                    let hint = match (&field.kind, field.placeholder.as_str()) {
                        (_, text) if !text.is_empty() => text,
                        (FieldKind::Number, _) => "unknown",
                        _ => "—",
                    };
                    spans.push(Span::styled(hint.to_string(), theme.faint));
                } else {
                    let style = if focused { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() };
                    spans.push(Span::styled(shown, style));
                }
                lines.push(Line::from(spans));
                for text in rest {
                    let style = if focused { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() };
                    lines.push(Line::from(vec![Span::raw(" ".repeat(label_width + 2)), Span::styled(text.clone(), style)]));
                }
                // The error shows beside the field that needs attention.
                if focused {
                    if let Some(error) = &form.error {
                        lines.push(Line::from(vec![Span::raw(" ".repeat(label_width + 2)), Span::styled(format!("{} {error}", theme.glyphs.fail), theme.error)]));
                    }
                }
            }
            lines.push(Line::default());
            let help = &form.fields[form.focus].help;
            if !help.is_empty() {
                lines.push(Line::from(Span::styled(help.clone(), theme.dim)));
                lines.push(Line::default());
            }
            let key = form.also.map(|(c, label)| (format!("Ctrl-{}", c.to_ascii_uppercase()), label));
            let mut keys = vec![("Enter", if matches!(form.purpose, Purpose::TestRun) { "Start" } else { "Save" })];
            keys.extend(key.iter().map(|(k, label)| (k.as_str(), *label)));
            keys.push(("Esc", "Cancel"));
            lines.push(actions(&keys, theme));
            frame.render_widget(Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }), inner);
        }
        Overlay::Busy(busy) => {
            let area = area_of(screen, 72, 6);
            let inner = open_box(frame, area, &busy.title, "Esc closes; the test goes on", theme);
            let line = Line::from(vec![
                Span::styled(format!("{} ", super::text::spinner(theme, busy.since)), theme.accent),
                Span::raw(busy.text.clone()),
                Span::styled(format!("  {}", super::text::seconds(busy.since)), theme.dim),
            ]);
            frame.render_widget(Paragraph::new(vec![Line::default(), line]), inner);
        }
        Overlay::Confirm(confirm) => {
            let area = area_of(screen, 72, 6 + confirm.text.lines().map(|l| 1 + l.chars().count() / 66).sum::<usize>() as u16);
            let inner = open_box(frame, area, &confirm.title, "", theme);
            let mut lines: Vec<Line> = confirm.text.lines().map(|l| Line::from(l.to_string())).chain([Line::default()]).collect();
            // No action is the default: Enter does nothing here.
            lines.push(actions(&[("y", "Yes"), ("n", "No")], theme));
            frame.render_widget(Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }), inner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn a_field_has_a_cursor() {
        let mut form = Form::new("Test", Purpose::None, vec![Field::text("a", "A", "The café is open", "").kind(FieldKind::Prose), Field::text("b", "B", "x", "")]);
        let ctrl = |code| KeyEvent::new(code, KeyModifiers::CONTROL);
        for press in [ctrl(KeyCode::Left), ctrl(KeyCode::Left), key(KeyCode::Left), key(KeyCode::Backspace), key(KeyCode::Char('e')), key(KeyCode::Char('s'))] {
            form.on_key(press);
        }
        assert_eq!(form.fields[0].value, "The cafes is open");
        assert_eq!(marked(&form), format!("The cafes{CURSOR} is open"));
        for press in [key(KeyCode::Home), key(KeyCode::Left), key(KeyCode::Delete), key(KeyCode::Right), key(KeyCode::End), ctrl(KeyCode::Char('w'))] {
            form.on_key(press);
        }
        assert_eq!(form.fields[0].value, "he cafes is ");
        form.on_key(key(KeyCode::Home));
        form.paste("So\n ");
        form.on_key(key(KeyCode::Tab));
        form.on_key(key(KeyCode::Char('y')));
        assert_eq!((form.fields[0].value.as_str(), form.fields[1].value.as_str()), ("Sohe cafes is ", "xy"));
    }

    #[test]
    fn form_fields_and_masked_paste() {
        let fields = vec![
            Field::text("name", "Name", "", "").required(),
            Field::text("key", "API key", "", "").kind(FieldKind::Masked),
            Field::text("store", "Keep it in", "keyring", "").kind(FieldKind::Choice(vec![("keyring".into(), "keyring".into()), ("session".into(), "session".into())])),
            Field::text("context", "Context", "", "").kind(FieldKind::Number),
        ];
        let mut overlay = Overlay::Form(Form::new("Test", Purpose::None, fields));
        assert_eq!(overlay.on_key(key(KeyCode::Enter)), Outcome::Stay, "a required field is empty");
        overlay.on_key(key(KeyCode::Char('x')));
        overlay.on_key(key(KeyCode::Tab));
        overlay.paste("  sk-abc\n123 \n");
        overlay.on_key(key(KeyCode::Tab));
        overlay.on_key(key(KeyCode::Right));
        overlay.on_key(key(KeyCode::Tab));
        overlay.on_key(key(KeyCode::Char('z')));
        assert_eq!(overlay.on_key(key(KeyCode::Enter)), Outcome::Stay, "the context is not a number");
        overlay.on_key(key(KeyCode::Backspace));
        let Outcome::Saved(_, values) = overlay.on_key(key(KeyCode::Enter)) else { panic!("not saved") };
        assert_eq!((values["name"].as_str(), values["key"].as_str(), values["store"].as_str(), values["context"].as_str()), ("x", "sk-abc123", "session", ""));
    }

    #[test]
    fn fuzzy_filter_and_choice() {
        assert!(score("snt", "sonnet").is_some());
        assert!(score("tns", "sonnet").is_none());
        assert!(score("son", "sonnet").unwrap() > score("son", "deepseek-sonnet-like").unwrap_or(0));
        let entries = vec![
            Entry { key: "opus".into(), label: "opus".into(), ..Entry::default() },
            Entry { key: "sonnet".into(), label: "sonnet".into(), current: true, ..Entry::default() },
            Entry { key: "x".into(), label: "deepseek".into(), disabled: Some("no key".into()), ..Entry::default() },
        ];
        let mut overlay = Overlay::Picker(Picker::new("Models", Purpose::Model, entries));
        assert_eq!(overlay.on_key(key(KeyCode::Enter)), Outcome::Chosen(Purpose::Model, "sonnet".into()), "the current entry is selected first");
        for c in "dee".chars() {
            overlay.on_key(key(KeyCode::Char(c)));
        }
        assert_eq!(overlay.on_key(key(KeyCode::Enter)), Outcome::Stay, "a disabled entry cannot be chosen");
        assert_eq!(overlay.on_key(key(KeyCode::Esc)), Outcome::Stay, "the first Esc clears the search");
        assert_eq!(overlay.on_key(key(KeyCode::Esc)), Outcome::Close);
    }
}
