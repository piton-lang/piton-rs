//! The context inspector: the Guidance dialog.
//!
//! piton: ContextInspector.interaction
//!
//! It reads the state that the agent records at each request (see
//! [`crate::inspect`]). It never assembles a prompt itself. The Loaded tab
//! shows the context of one role. The Available tab browses the effective
//! guidance library.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::overlay::{Overlay, Viewer};
use super::text::{self, truncate};
use super::{App, Focus, Theme};
use crate::guidance::Role;
use crate::inspect::{Group, Item, State, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Context,
    Library,
}

/// The state of the Guidance dialog.
#[derive(Debug)]
pub struct Sidebar {
    /// True while the dialog is open.
    pub visible: bool,
    pub mode: Mode,
    /// The cursor and the scroll of the tab that does not show.
    other: (usize, usize),
    /// The role of the shown view. None follows the context that runs.
    pub role: Option<String>,
    /// The role filter of the library view.
    pub library_role: Option<Role>,
    pub cursor: usize,
    pub scroll: usize,
    /// Collapsed groups and sources, by key.
    pub collapsed: BTreeSet<String>,
    pub filter: String,
    pub filtering: bool,
    /// True when the summary shows the previous selection of the role.
    pub previous: bool,
    /// The area of the list, for the mouse.
    pub list: Rect,
    pub area: Rect,
}

impl Sidebar {
    pub fn new() -> Sidebar {
        Sidebar {
            visible: false,
            mode: Mode::Context,
            other: (0, 0),
            role: None,
            library_role: None,
            cursor: 0,
            scroll: 0,
            // The conversation group is long and seldom needed in detail.
            collapsed: BTreeSet::from(["group:Conversation and tool results".to_string()]),
            filter: String::new(),
            filtering: false,
            previous: false,
            list: Rect::default(),
            area: Rect::default(),
        }
    }

    /// Shows a tab. Each tab keeps its cursor and its scroll.
    pub fn switch(&mut self, mode: Mode) {
        if self.mode != mode {
            let other = self.other;
            self.other = (self.cursor, self.scroll);
            (self.cursor, self.scroll) = other;
            self.mode = mode;
            self.filtering = false;
            self.filter.clear();
        }
    }
}

/// The settings of the interface that persist in its state file: the
/// theme. The file of an earlier version has more fields; they do not
/// matter now.
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct Saved {
    #[serde(default)]
    pub theme: String,
}

fn state_path() -> PathBuf {
    crate::session::data_dir().join("interface.json")
}

impl Saved {
    pub fn load() -> Saved {
        std::fs::read_to_string(state_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
}

impl App {
    /// Writes the theme to the state file.
    pub fn save_interface(&self) {
        let saved = Saved { theme: self.chosen_theme.clone() };
        let path = state_path();
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
        let _ = std::fs::write(path, serde_json::to_string(&saved).unwrap_or_default());
    }
}

/// One row of the sidebar list.
#[derive(Debug, Clone)]
enum Row {
    /// A group or a source: its key, its title, its count and its tokens.
    Header { key: String, title: String, count: usize, tokens: u64 },
    /// An item of the context view, by index in the view.
    Item(usize),
    /// An entry of the library view, by index in the library.
    Entry(usize),
    /// A line of text without an action.
    Note(String),
}

fn state_mark(state: State, theme: &Theme) -> (&'static str, Style) {
    match state {
        State::Core => ("■", theme.heading),
        State::Selected => ("✓", theme.ok),
        State::Retrieved => ("↓", theme.accent),
        State::Pending => ("…", theme.warning),
        State::Compacted => ("◌", theme.dim),
        State::Excluded => ("✕", theme.error),
        State::Available => ("○", theme.faint),
    }
}

fn number(tokens: u64) -> String {
    let text = tokens.to_string();
    let mut out = String::new();
    for (index, c) in text.chars().enumerate() {
        if index > 0 && (text.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A line with a left text and a right text, padded to a width.
fn spread(left: Vec<Span<'static>>, right: Span<'static>, width: usize) -> Line<'static> {
    let used: usize = left.iter().map(|s| text::width(&s.content)).sum::<usize>() + text::width(&right.content);
    let mut spans = left;
    if used + 1 <= width {
        spans.push(Span::raw(" ".repeat(width - used)));
        spans.push(right);
        Line::from(spans)
    } else {
        // The left part gets shorter, so the right value stays.
        let right_width = text::width(&right.content);
        if right_width + 12 > width {
            return text::truncate_line(Line::from(spans), width, "…");
        }
        let mut line = text::truncate_line(Line::from(spans), width - right_width - 1, "…");
        let used = text::line_width(&line);
        line.spans.push(Span::raw(" ".repeat(width.saturating_sub(used + right_width))));
        line.spans.push(right);
        line
    }
}

impl App {
    /// Alt-G and /inspector: opens the Guidance dialog, or closes it.
    pub fn toggle_inspector(&mut self) {
        if self.sidebar.visible {
            self.close_sheet();
        } else {
            self.open_guidance(Mode::Context);
        }
    }

    /// The view that the sidebar shows, cloned so the agent is not held.
    fn shown_view(&self) -> Option<View> {
        let inspector = self.inspector.lock().ok()?;
        match &self.sidebar.role {
            Some(role) => inspector.view(role).cloned().or_else(|| inspector.current_view().cloned()),
            None => inspector.current_view().cloned(),
        }
    }

    fn view_roles(&self) -> (Vec<String>, Option<String>) {
        let Ok(inspector) = self.inspector.lock() else { return (Vec::new(), None) };
        (inspector.views.iter().map(|v| v.role.clone()).collect(), inspector.current.clone())
    }

    /// The summary of the knowledge selection of the shown role, by
    /// discipline. With p it shows the selection before it.
    // piton: ContextInspector.summary
    fn summary_rows(&self, view: &View) -> Vec<Row> {
        let Ok(inspector) = self.inspector.lock() else { return Vec::new() };
        let map = if self.sidebar.previous { &inspector.previous } else { &inspector.selections };
        let Some(selection) = map.get(&view.role) else {
            return if self.sidebar.previous { vec![Row::Note("No previous selection for this role. p shows the current one.".into())] } else { Vec::new() };
        };
        let key = "group:Knowledge".to_string();
        let lines = crate::inspect::Inspector::summary(selection);
        let title = if self.sidebar.previous { "Knowledge, previous request (p)" } else { "Knowledge by discipline" };
        let mut rows = vec![Row::Header { key: key.clone(), title: title.to_string(), count: selection.disciplines.len(), tokens: selection.tokens }];
        if !self.sidebar.collapsed.contains(&key) {
            rows.extend(lines.into_iter().map(|l| Row::Note(format!("  {l}"))));
        }
        rows
    }

    /// Library entries that match the filter and are not in the request,
    /// each with the reason.
    // piton: ContextInspector.interaction
    fn absent_rows(&self, view: &View, filter: &str) -> Vec<Row> {
        let Ok(inspector) = self.inspector.lock() else { return Vec::new() };
        let library = self.ctx.library();
        let mut rows = Vec::new();
        for entry in &library.entries {
            if view.items.iter().any(|i| i.name == entry.name) || !(entry.name.to_lowercase().contains(filter) || entry.summary.to_lowercase().contains(filter)) {
                continue;
            }
            if rows.is_empty() {
                rows.push(Row::Note("NOT IN THIS REQUEST".into()));
            }
            rows.push(Row::Note(format!("{}: {}", entry.name, inspector.why(&view.role, &entry.name))));
            if rows.len() > 20 {
                break;
            }
        }
        rows
    }

    fn context_rows(&self, view: &View) -> Vec<Row> {
        let filter = self.sidebar.filter.to_lowercase();
        let mut rows = if filter.is_empty() { self.summary_rows(view) } else { Vec::new() };
        for group in Group::ALL {
            let items: Vec<(usize, &Item)> = view
                .items
                .iter()
                .enumerate()
                .filter(|(_, i)| i.group == group)
                .filter(|(_, i)| filter.is_empty() || i.name.to_lowercase().contains(&filter) || i.origin.to_lowercase().contains(&filter))
                .collect();
            if items.is_empty() {
                continue;
            }
            let key = format!("group:{}", group.title());
            let tokens = items.iter().filter(|(_, i)| i.state.loaded()).map(|(_, i)| i.tokens).sum();
            rows.push(Row::Header { key: key.clone(), title: group.title().to_string(), count: items.len(), tokens });
            if !self.sidebar.collapsed.contains(&key) {
                rows.extend(items.into_iter().map(|(index, _)| Row::Item(index)));
            }
        }
        for note in &view.notes {
            rows.push(Row::Note(format!("? {note}")));
        }
        if !filter.is_empty() {
            rows.extend(self.absent_rows(view, &filter));
        }
        rows
    }

    fn library_rows(&self) -> Vec<Row> {
        let library = self.ctx.library();
        let filter = self.sidebar.filter.to_lowercase();
        let mut rows = Vec::new();
        // The sources in order: built in, the packages, the project.
        let mut sources: Vec<String> = vec![crate::guidance::BUILT_IN.to_string()];
        sources.extend(library.packages.iter().map(|(n, _, _)| n.clone()));
        sources.push(crate::guidance::PROJECT.to_string());
        for source in sources {
            let indexes: Vec<usize> = library
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.origin == source)
                .filter(|(_, e)| self.sidebar.library_role.is_none_or(|r| e.for_role(r)))
                .filter(|(_, e)| filter.is_empty() || e.name.to_lowercase().contains(&filter) || e.summary.to_lowercase().contains(&filter))
                .map(|(i, _)| i)
                .collect();
            if indexes.is_empty() {
                continue;
            }
            let key = format!("source:{source}");
            let version = library.packages.iter().find(|(n, _, _)| *n == source).and_then(|(_, v, _)| v.clone());
            let title = match version {
                Some(version) => format!("{source}  {version}"),
                None => source.clone(),
            };
            let tokens = indexes.iter().map(|i| library.entries[*i].tokens).sum();
            rows.push(Row::Header { key: key.clone(), title, count: indexes.len(), tokens });
            if !self.sidebar.collapsed.contains(&key) {
                rows.extend(indexes.into_iter().map(Row::Entry));
            }
        }
        if !library.recommended.is_empty() {
            rows.push(Row::Note(String::new()));
            rows.push(Row::Note("RECOMMENDED, NOT INSTALLED".into()));
            for (name, why) in &library.recommended {
                rows.push(Row::Note(format!("{name}: {why}")));
                rows.push(Row::Note(format!("  piton tether guidance:{}", name.trim_start_matches("guidance-"))));
            }
        }
        rows
    }

    fn inspector_rows(&self, view: Option<&View>) -> Vec<Row> {
        match (self.sidebar.mode, view) {
            (Mode::Context, Some(view)) => self.context_rows(view),
            (Mode::Context, None) => vec![Row::Note("Nothing is loaded yet. This tab shows what the first request sends.".into())],
            (Mode::Library, _) => self.library_rows(),
        }
    }

    /// The details and the text of the row under the cursor: a title and
    /// lines, for the detail pane and for Enter.
    fn detail(&self, view: Option<&View>, row: &Row, width: usize) -> (String, Vec<Line<'static>>, String) {
        let theme = &self.theme;
        let field = |name: &str, value: String| -> Line<'static> { Line::from(vec![Span::styled(format!("{name:<9}"), theme.faint), Span::raw(value)]) };
        match row {
            Row::Item(index) => {
                let Some(item) = view.and_then(|v| v.items.get(*index)) else { return (String::new(), Vec::new(), String::new()) };
                let (mark, style) = state_mark(item.state, theme);
                let mut lines = vec![Line::from(vec![
                    Span::styled(item.name.clone(), theme.heading.add_modifier(Modifier::BOLD)),
                    Span::raw("  "),
                    Span::styled(format!("{mark} {}", item.state.label()), style),
                ])];
                if !item.summary.is_empty() {
                    lines.extend(text::wrap(vec![Span::styled(item.summary.clone(), theme.dim)], width, vec![], vec![]));
                }
                lines.push(field("source", item.origin.clone()));
                if !item.file.is_empty() {
                    lines.push(field("file", item.file.clone()));
                }
                if !item.roles.is_empty() {
                    lines.push(field("roles", item.roles.join(", ")));
                }
                if !item.reason.is_empty() {
                    lines.extend(text::wrap(vec![Span::styled("why\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}", theme.faint), Span::raw(item.reason.clone())], width, vec![], vec![Span::raw("         ")]));
                }
                lines.push(field("reached", item.via.clone()));
                if !item.includes.is_empty() {
                    lines.push(field("includes", item.includes.join(", ")));
                }
                lines.push(field("tokens", format!("~{} (estimate)", number(item.tokens))));
                (item.name.clone(), lines, item.text.clone())
            }
            Row::Entry(index) => {
                let library = self.ctx.library();
                let Some(entry) = library.entries.get(*index) else { return (String::new(), Vec::new(), String::new()) };
                let item = view.and_then(|v| v.items.iter().find(|i| i.name == entry.name));
                let state = item.map(|i| i.state).unwrap_or(State::Available);
                let (mark, style) = state_mark(state, theme);
                let mut lines = vec![Line::from(vec![
                    Span::styled(entry.name.clone(), theme.heading.add_modifier(Modifier::BOLD)),
                    Span::raw("  "),
                    Span::styled(format!("{mark} {}", state.label()), style),
                ])];
                lines.extend(text::wrap(vec![Span::styled(entry.summary.clone(), theme.dim)], width, vec![], vec![]));
                lines.push(field("source", match &entry.version { Some(v) => format!("{} {v}", entry.origin), None => entry.origin.clone() }));
                lines.push(field("file", entry.file.clone()));
                lines.push(field("level", entry.level.clone()));
                lines.push(field("roles", entry.roles.join(", ")));
                let signals: Vec<String> = [("lang", &entry.languages), ("deps", &entry.dependencies), ("words", &entry.words), ("applies", &entry.applies)]
                    .iter()
                    .filter(|(_, l)| !l.is_empty())
                    .map(|(k, l)| format!("{k} {}", l.iter().take(4).cloned().collect::<Vec<_>>().join(" ")))
                    .collect();
                if !signals.is_empty() {
                    lines.extend(text::wrap(vec![Span::styled("signals\u{a0}\u{a0}", theme.faint), Span::raw(signals.join("; "))], width, vec![], vec![Span::raw("         ")]));
                }
                if !entry.includes.is_empty() {
                    lines.push(field("includes", entry.includes.join(", ")));
                }
                if !entry.see.is_empty() {
                    lines.push(field("see", entry.see.join(", ")));
                }
                let why = item.map(|i| i.reason.clone()).filter(|r| !r.is_empty()).unwrap_or_else(|| "in the library; not in this context".into());
                lines.extend(text::wrap(vec![Span::styled("why\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}", theme.faint), Span::raw(why)], width, vec![], vec![Span::raw("         ")]));
                lines.push(field("tokens", format!("~{} (estimate)", number(entry.tokens))));
                (entry.name.clone(), lines, entry.text.clone())
            }
            _ => (String::new(), Vec::new(), String::new()),
        }
    }

    /// The keys of the sidebar when it has the focus. Returns false for a
    /// key that it does not use.
    pub fn inspector_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.sidebar.filtering {
            match key.code {
                KeyCode::Esc => {
                    self.sidebar.filtering = false;
                    self.sidebar.filter.clear();
                }
                KeyCode::Enter => self.sidebar.filtering = false,
                KeyCode::Backspace => {
                    self.sidebar.filter.pop();
                }
                KeyCode::Char(c) if !ctrl => {
                    self.sidebar.filter.push(c);
                    self.sidebar.cursor = 0;
                }
                _ => return false,
            }
            return true;
        }
        let view = self.shown_view();
        let rows = self.inspector_rows(view.as_ref());
        let count = rows.len().max(1);
        let page = (self.sidebar.list.height as usize).max(2) - 1;
        let current = rows.get(self.sidebar.cursor).cloned();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.sidebar.cursor = self.sidebar.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.sidebar.cursor = (self.sidebar.cursor + 1).min(count - 1),
            KeyCode::PageUp => self.sidebar.cursor = self.sidebar.cursor.saturating_sub(page),
            KeyCode::PageDown => self.sidebar.cursor = (self.sidebar.cursor + page).min(count - 1),
            KeyCode::Home => self.sidebar.cursor = 0,
            KeyCode::End => self.sidebar.cursor = count - 1,
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') => {
                let header = match &current {
                    Some(Row::Header { key, .. }) => Some(key.clone()),
                    // On an item, Left collapses its group.
                    Some(Row::Item(_)) | Some(Row::Entry(_)) if matches!(key.code, KeyCode::Left | KeyCode::Char('h')) => {
                        rows[..self.sidebar.cursor].iter().rev().find_map(|r| if let Row::Header { key, .. } = r { Some(key.clone()) } else { None })
                    }
                    _ => None,
                };
                if let Some(header) = header {
                    let collapse = match key.code {
                        KeyCode::Left | KeyCode::Char('h') => true,
                        KeyCode::Right | KeyCode::Char('l') => false,
                        _ => !self.sidebar.collapsed.contains(&header),
                    };
                    if collapse {
                        self.sidebar.collapsed.insert(header.clone());
                    } else {
                        self.sidebar.collapsed.remove(&header);
                    }
                    // The cursor stays on the header.
                    let rows = self.inspector_rows(view.as_ref());
                    if let Some(index) = rows.iter().position(|r| matches!(r, Row::Header { key, .. } if *key == header)) {
                        self.sidebar.cursor = index;
                    }
                }
            }
            KeyCode::Enter => match &current {
                Some(Row::Header { key, .. }) => {
                    if !self.sidebar.collapsed.remove(key) {
                        self.sidebar.collapsed.insert(key.clone());
                    }
                }
                Some(row) => self.open_detail(view.as_ref(), row),
                None => {}
            },
            KeyCode::Char('v') => {
                let next = if self.sidebar.mode == Mode::Context { Mode::Library } else { Mode::Context };
                self.sidebar.switch(next);
            }
            KeyCode::Char('r') => match self.sidebar.mode {
                Mode::Context => {
                    let (roles, _) = self.view_roles();
                    let mut cycle: Vec<Option<String>> = vec![None];
                    cycle.extend(roles.into_iter().map(Some));
                    let at = cycle.iter().position(|r| *r == self.sidebar.role).unwrap_or(0);
                    self.sidebar.role = cycle[(at + 1) % cycle.len()].clone();
                    self.sidebar.cursor = 0;
                }
                Mode::Library => {
                    self.sidebar.library_role = match self.sidebar.library_role {
                        None => Some(Role::Author),
                        Some(Role::Author) => Some(Role::Implementer),
                        Some(Role::Implementer) => Some(Role::Reviewer),
                        Some(Role::Reviewer) => None,
                    };
                    self.sidebar.cursor = 0;
                }
            },
            KeyCode::Char('p') if self.sidebar.mode == Mode::Context => {
                self.sidebar.previous = !self.sidebar.previous;
                self.sidebar.cursor = 0;
            }
            KeyCode::Char('/') => {
                self.sidebar.filtering = true;
                self.sidebar.filter.clear();
            }
            _ => return false,
        }
        true
    }

    fn open_detail(&mut self, view: Option<&View>, row: &Row) {
        let width = (self.sidebar.area.width as usize).clamp(40, 100);
        let (title, mut lines, text) = self.detail(view, row, width);
        if title.is_empty() {
            return;
        }
        lines.push(Line::default());
        if text.is_empty() {
            lines.push(Line::styled("The request does not hold its text now.", self.theme.dim));
        } else {
            lines.push(Line::styled("Text, as the request holds it", self.theme.dim.add_modifier(Modifier::BOLD)));
            lines.extend(text.lines().map(|l| Line::raw(l.to_string())));
        }
        let mut viewer = Viewer::new(format!("Guidance › {title}"), lines);
        viewer.back = true;
        self.overlay = Some(Overlay::Viewer(viewer));
    }

    /// A wheel event or a click in the sidebar.
    pub fn inspector_mouse(&mut self, row: u16, click: bool, scroll: i32) {
        if scroll != 0 {
            let next = self.sidebar.scroll as i32 + scroll;
            self.sidebar.scroll = next.max(0) as usize;
            let height = self.sidebar.list.height as usize;
            if self.sidebar.cursor < self.sidebar.scroll {
                self.sidebar.cursor = self.sidebar.scroll;
            } else if height > 0 && self.sidebar.cursor >= self.sidebar.scroll + height {
                self.sidebar.cursor = self.sidebar.scroll + height - 1;
            }
            return;
        }
        if click && row >= self.sidebar.list.y && row < self.sidebar.list.y + self.sidebar.list.height {
            let index = self.sidebar.scroll + (row - self.sidebar.list.y) as usize;
            let view = self.shown_view();
            let rows = self.inspector_rows(view.as_ref());
            if let Some(Row::Header { key, .. }) = rows.get(index) {
                if !self.sidebar.collapsed.remove(key) {
                    self.sidebar.collapsed.insert(key.clone());
                }
            }
            self.sidebar.cursor = index.min(rows.len().saturating_sub(1));
        }
    }
}

/// Draws the content of the Guidance dialog in `area`, under its tabs.
pub fn draw(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    app.sidebar.area = area;
    let inner = area;
    let width = inner.width as usize;
    if width < 12 || inner.height < 6 {
        return;
    }
    let focused = app.focus == Focus::Inspector;
    let view = app.shown_view();
    let (roles, current) = app.view_roles();
    let mut y = inner.y;

    // The contexts of the session and the request that the tab shows.
    let sub = match (&view, app.sidebar.mode) {
        (Some(view), Mode::Context) => {
            let mut spans = vec![Span::styled("Context  ", theme.dim)];
            for role in &roles {
                let live = if current.as_deref() == Some(role.as_str()) { " (now)" } else { "" };
                let style = if *role == view.role { theme.heading.add_modifier(Modifier::BOLD | Modifier::UNDERLINED) } else { theme.faint };
                spans.push(Span::styled(format!("{role}{live}"), style));
                spans.push(Span::raw("  "));
            }
            let state = if view.sent { format!("request {} · sent", view.request) } else { format!("request {} · waits for its response", view.request) };
            spread(spans, Span::styled(state, if view.sent { theme.faint } else { theme.warning }), width)
        }
        (_, Mode::Library) => {
            let library = app.ctx.library();
            let role = match app.sidebar.library_role {
                Some(role) => format!("for the {}", role.as_str()),
                None => "for all roles".into(),
            };
            Line::from(Span::styled(format!("{} entries in {} packages and the project · {role}", library.entries.len(), library.packages.len()), theme.faint))
        }
        _ => Line::default(),
    };
    frame.render_widget(Paragraph::new(text::truncate_line(sub, width, "…")), Rect { y, height: 1, ..inner });
    y += 1;
    if app.sidebar.filtering || !app.sidebar.filter.is_empty() {
        let line = Line::from(vec![Span::styled("Filter › ", theme.accent), Span::raw(app.sidebar.filter.clone()), Span::styled(if app.sidebar.filtering { "▏" } else { "" }, theme.accent)]);
        frame.render_widget(Paragraph::new(line), Rect { y, height: 1, ..inner });
        y += 1;
    }
    y += 1;

    // The totals at the bottom.
    let mut totals: Vec<Line<'static>> = Vec::new();
    if let (Some(view), Mode::Context) = (&view, app.sidebar.mode) {
        let t = &view.tokens;
        let row = |name: &str, value: String, style: Style| spread(vec![Span::styled(name.to_string(), theme.faint)], Span::styled(value, style), width);
        totals.push(Line::default());
        totals.push(row("Instructions", format!("~{}", number(t.instructions)), theme.heading));
        totals.push(row("  core · role", format!("~{} · ~{}", number(t.core), number(t.role)), theme.dim));
        totals.push(row("  selected · retrieved", format!("~{} · ~{}", number(t.selected), number(t.retrieved)), theme.dim));
        totals.push(row("Specification", format!("~{}", number(t.specification)), theme.specification));
        totals.push(row("Conversation · tools", format!("~{} · ~{}", number(t.conversation), number(t.tools)), theme.dim));
        totals.push(row("Total, estimated", format!("~{}", number(t.total)), theme.heading));
        totals.push(row("Provider-reported input", t.provider_input.map(number).unwrap_or_else(|| "not yet".into()), if t.provider_input.is_some() { theme.ok } else { theme.faint }));
        totals.push(row(&format!("Available, not loaded ({})", t.available_count), format!("~{}", number(t.available)), theme.faint));
    }
    let rows = app.inspector_rows(view.as_ref());
    if app.sidebar.cursor >= rows.len() {
        app.sidebar.cursor = rows.len().saturating_sub(1);
    }
    let selected = rows.get(app.sidebar.cursor).cloned();
    let (_, detail, _) = match &selected {
        Some(row) => app.detail(view.as_ref(), row, width),
        None => (String::new(), Vec::new(), String::new()),
    };
    let bottom = inner.y + inner.height;
    let room = bottom.saturating_sub(y) as usize;
    let totals_height = totals.len().min(room / 3);
    let detail_height = if detail.is_empty() { 0 } else { (detail.len() + 1).min((room - totals_height) * 2 / 5) };
    let list_height = room.saturating_sub(totals_height + detail_height);
    app.sidebar.list = Rect { x: inner.x, y, width: inner.width, height: list_height as u16 };
    if app.sidebar.cursor < app.sidebar.scroll {
        app.sidebar.scroll = app.sidebar.cursor;
    } else if list_height > 0 && app.sidebar.cursor >= app.sidebar.scroll + list_height {
        app.sidebar.scroll = app.sidebar.cursor + 1 - list_height;
    }
    app.sidebar.scroll = app.sidebar.scroll.min(rows.len().saturating_sub(list_height.max(1)));

    // Only the visible rows are rendered.
    let library = app.ctx.library();
    for (index, row) in rows.iter().enumerate().skip(app.sidebar.scroll).take(list_height) {
        let line = match row {
            Row::Header { key, title, count, tokens } => {
                let open = !app.sidebar.collapsed.contains(key);
                let mark = if open { "▾ " } else { "▸ " };
                spread(
                    vec![Span::styled(mark, theme.faint), Span::styled(title.clone(), theme.heading.add_modifier(Modifier::BOLD)), Span::styled(format!(" {count}"), theme.faint)],
                    Span::styled(if *tokens > 0 { number(*tokens) } else { String::new() }, theme.dim),
                    width,
                )
            }
            Row::Item(i) => match view.as_ref().and_then(|v| v.items.get(*i)) {
                Some(item) => {
                    let (mark, style) = state_mark(item.state, &theme);
                    let name_style = if item.state.loaded() { Style::default() } else { theme.dim };
                    let origin = if item.guidance && item.origin != crate::guidance::BUILT_IN { format!(" {}", item.origin.trim_start_matches("guidance-").split(' ').next().unwrap_or("")) } else { String::new() };
                    // The reason follows the name, quiet, while it fits.
                    let reason = if item.reason.is_empty() { String::new() } else { format!("  {}", item.reason.lines().next().unwrap_or("")) };
                    spread(
                        vec![Span::raw("  "), Span::styled(format!("{mark} "), style), Span::styled(item.name.clone(), name_style), Span::styled(origin, theme.faint), Span::styled(reason, theme.faint)],
                        Span::styled(number(item.tokens), if item.state.loaded() { theme.dim } else { theme.faint }),
                        width,
                    )
                }
                None => Line::default(),
            },
            Row::Entry(i) => match library.entries.get(*i) {
                Some(entry) => {
                    let state = view.as_ref().and_then(|v| v.items.iter().find(|it| it.name == entry.name)).map(|it| it.state).unwrap_or(State::Available);
                    let (mark, style) = state_mark(state, &theme);
                    spread(
                        vec![Span::raw("  "), Span::styled(format!("{mark} "), style), Span::raw(entry.name.clone()), Span::styled(format!(" {}", entry.level), theme.faint)],
                        Span::styled(number(entry.tokens), theme.faint),
                        width,
                    )
                }
                None => Line::default(),
            },
            Row::Note(note) => Line::from(Span::styled(truncate(note, width, "…"), theme.dim)),
        };
        let selected = index == app.sidebar.cursor && focused && !matches!(row, Row::Note(_));
        let mut line = line;
        if selected {
            if let Some(first) = line.spans.first_mut() {
                if first.content == "  " {
                    first.content = "› ".into();
                }
            }
        }
        let line = text::truncate_line(line, width, "…");
        let line = if selected { text::pad(line, width, theme.selection) } else { line };
        frame.render_widget(Paragraph::new(line).style(if selected { theme.selection } else { Style::default() }), Rect { x: inner.x, y, width: inner.width, height: 1 });
        y += 1;
    }
    if detail_height > 0 {
        let top = bottom - (totals_height + detail_height) as u16;
        frame.render_widget(Paragraph::new(Span::styled(theme.ws.frame.horizontal.repeat(width), theme.ws.border)), Rect { x: inner.x, y: top, width: inner.width, height: 1 });
        for (offset, line) in detail.into_iter().take(detail_height - 1).enumerate() {
            frame.render_widget(Paragraph::new(text::truncate_line(line, width, "…")), Rect { x: inner.x, y: top + 1 + offset as u16, width: inner.width, height: 1 });
        }
    }
    let top = bottom - totals_height as u16;
    for (offset, line) in totals.into_iter().take(totals_height).enumerate() {
        frame.render_widget(Paragraph::new(line), Rect { x: inner.x, y: top + offset as u16, width: inner.width, height: 1 });
    }
}
