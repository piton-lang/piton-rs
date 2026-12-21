//! The list views that open on demand: the specification, the changes,
//! the activity and the sessions. The module `sheet` puts them in a dialog.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use piton_query::snapshot::SpecSnapshot;

use super::overlay::{self, Overlay, Purpose};
use super::text::{self, plural, truncate};
use super::transcript::{Body, ToolState};
use super::{App, Background, Focus};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Specification,
    Changes,
    Activity,
    Sessions,
}

/// One row of a list panel: its text and the key that Enter acts on.
struct Row {
    line: Line<'static>,
    key: Option<String>,
}

#[derive(Default)]
pub struct Panels {
    pub open: Option<Kind>,
    pub cursor: usize,
    pub scroll: usize,
    pub filter: String,
    pub filtering: bool,
    /// The specification now, the baseline, and the specification at the
    /// first load of the session.
    spec: Option<(SpecSnapshot, SpecSnapshot)>,
    spec_start: Option<SpecSnapshot>,
    sessions: Option<(Vec<piton_chat_core::session::Summary>, Vec<piton_chat_core::session::Summary>)>,
    session_search: u64,
    session_matches: Option<Vec<PathBuf>>,
    /// The key that the cursor was on, so that it stays on it.
    cursor_key: Option<String>,
    /// `git status` lines at the start, for the changes.
    pub before: Vec<String>,
}

impl Panels {
    pub fn reset(&mut self) {
        let open = self.open;
        let before = std::mem::take(&mut self.before);
        *self = Panels { open, before, ..Default::default() };
    }

    pub fn set_spec(&mut self, current: SpecSnapshot, baseline: SpecSnapshot) {
        if self.spec_start.is_none() {
            self.spec_start = Some(current.clone());
        }
        self.spec = Some((current, baseline));
    }

    pub fn session_matches(&mut self, generation: u64, paths: Vec<PathBuf>) {
        if generation == self.session_search {
            self.session_matches = Some(paths);
        }
    }

    pub fn turn_ended(&mut self) {}

    /// The sessions of the project, read once.
    pub fn project_sessions(&self) -> &[piton_chat_core::session::Summary] {
        self.sessions.as_ref().map(|(mine, _)| mine.as_slice()).unwrap_or(&[])
    }

    /// Takes the sessions that a background task read: those of the project,
    /// or those of the other projects.
    pub fn set_sessions(&mut self, list: Vec<piton_chat_core::session::Summary>, others: bool) {
        let sessions = self.sessions.get_or_insert_default();
        if others {
            sessions.1 = list;
        } else {
            sessions.0 = list;
        }
    }

    pub fn sessions_loaded(&self) -> bool {
        self.sessions.is_some()
    }

    /// The keys of the declarations of the specification, in file order.
    pub fn declaration_keys(&self) -> Vec<String> {
        self.spec.as_ref().map(|(current, _)| current.declarations.keys().cloned().collect()).unwrap_or_default()
    }

    pub fn marks_of(&self, key: &str) -> (bool, bool) {
        self.marks(key)
    }

    /// Puts the cursor on a key at the next draw.
    pub fn select_key(&mut self, key: &str) {
        self.cursor_key = Some(key.to_string());
        self.filter.clear();
    }

    /// The state of a declaration: changed in this session, waiting for
    /// implementation, or neither.
    fn marks(&self, key: &str) -> (bool, bool) {
        let Some((current, baseline)) = &self.spec else { return (false, false) };
        let Some(decl) = current.declarations.get(key) else { return (false, false) };
        let changed = self.spec_start.as_ref().is_some_and(|start| start.declarations.get(key).is_none_or(|d| d.fingerprints.resolved != decl.fingerprints.resolved));
        let outstanding = !baseline.declarations.is_empty() && baseline.declarations.get(key).is_none_or(|d| d.fingerprints.resolved != decl.fingerprints.resolved);
        (changed, outstanding)
    }
}

fn file_of(key: &str) -> &str {
    key.split('#').next().unwrap_or(key)
}

fn name_of(key: &str) -> &str {
    key.rsplit('#').next().unwrap_or(key)
}

fn short(value: &serde_json::Value, max: usize) -> String {
    let text = match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    truncate(&text.replace('\n', " "), max, "…")
}

impl App {
    /// The menus and the keys: it opens a view, or closes it when it is
    /// open and `focus` is false.
    pub fn toggle_panel(&mut self, kind: Kind, focus: bool) {
        if self.panels.open == Some(kind) && !focus {
            self.close_sheet();
            return;
        }
        self.sidebar.visible = false;
        if self.panels.open != Some(kind) {
            self.panels.cursor = 0;
            self.panels.scroll = 0;
            self.panels.filter.clear();
            self.panels.filtering = false;
            self.panels.cursor_key = None;
        }
        self.panels.open = Some(kind);
        self.layout.focus = super::Focus::Panel;
        match kind {
            // piton: Workstation.views
            Kind::Sessions => {
                self.select_latest_session();
                self.load_sessions(true);
            }
            Kind::Specification if self.panels.spec.is_none() => self.load_spec(),
            _ => {}
        }
    }

    // piton: Chat.sessions
    /// Reads the sessions in the background, since their files can be very
    /// large. The sessions of the project come first.
    pub fn load_sessions(&self, all: bool) {
        let (root, sender) = (self.shared.root.clone(), self.channels.background.clone());
        tokio::task::spawn_blocking(move || {
            let mine = piton_chat_core::session::list(&root);
            let paths: BTreeSet<PathBuf> = mine.iter().map(|s| s.path.clone()).collect();
            let _ = sender.send(Background::Sessions(mine, false));
            if all {
                let others = piton_chat_core::session::list_all().into_iter().filter(|s| !paths.contains(&s.path)).take(200).collect();
                let _ = sender.send(Background::Sessions(others, true));
            }
        });
    }

    /// Resume selects the latest other session of the project.
    fn select_latest_session(&mut self) {
        let current = self.shared.snapshot.session.clone();
        if let Some(latest) = self.panels.project_sessions().iter().filter(|s| s.id != current && s.messages > 0).max_by_key(|s| s.modified) {
            self.panels.cursor_key = Some(latest.path.display().to_string());
        }
    }

    /// Shows the sessions that the background task read.
    pub fn sessions_read(&mut self, list: Vec<piton_chat_core::session::Summary>, others: bool) {
        if !others {
            self.completion.sources.sessions = list.iter().take(50).map(|s| (s.id.clone(), s.label().chars().take(60).collect())).collect();
        }
        let first = !self.panels.sessions_loaded();
        self.panels.set_sessions(list, others);
        if first && self.panels.open == Some(Kind::Sessions) {
            self.select_latest_session();
        }
    }

    /// The count of rows of a view, for the size of its dialog.
    pub fn panel_rows(&self, kind: Kind, width_: usize) -> usize {
        self.rows(kind, &self.look.theme.clone(), width_).len() + usize::from(kind == Kind::Sessions) * 2
    }

    fn rows(&self, kind: Kind, theme: &super::Theme, width_: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        let filter = self.panels.filter.to_lowercase();
        let keep = |text: &str| filter.is_empty() || super::overlay::score(&filter, text).is_some();
        match kind {
            Kind::Specification => {
                let Some((current, _)) = &self.panels.spec else {
                    let text = if self.shared.ctx.piton.is_some() { "reading the specification" } else { "This project has no Piton specification." };
                    rows.push(Row { line: Line::styled(text, theme.dim), key: None });
                    return rows;
                };
                let mut by_file: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
                for key in current.declarations.keys() {
                    if keep(key) {
                        by_file.entry(file_of(key)).or_default().push(key);
                    }
                }
                for (file, keys) in by_file {
                    rows.push(Row { line: Line::styled(file.to_string(), theme.faint), key: None });
                    for key in keys {
                        let decl = &current.declarations[key];
                        let (changed, outstanding) = self.panels.marks(key);
                        let mark = if changed {
                            Span::styled("● ", theme.accent)
                        } else if outstanding {
                            Span::styled("○ ", theme.warning)
                        } else {
                            Span::raw("  ")
                        };
                        let name_style = if decl.is_abstract { theme.dim.add_modifier(Modifier::ITALIC) } else { theme.specification };
                        rows.push(Row {
                            line: Line::from(vec![Span::raw(" "), mark, Span::styled(name_of(key).to_string(), name_style), Span::styled(format!("  {}", decl.keyword), theme.faint)]),
                            key: Some(key.to_string()),
                        });
                    }
                }
            }
            Kind::Changes => {
                let mut spec = Vec::new();
                let mut code = Vec::new();
                for entry in &self.transcript.entries {
                    let Body::Tools(tools) = &entry.body else { continue };
                    for tool in tools {
                        let state = match tool.state {
                            ToolState::Done => "",
                            ToolState::Reverted => " reverted",
                            _ => continue,
                        };
                        for change in &tool.changes {
                            let item = (change.path.clone(), change.action.to_string(), change.added, change.removed, state);
                            if change.path.ends_with(".pi") {
                                spec.push(item);
                            } else {
                                code.push(item);
                            }
                        }
                    }
                }
                // A summary leads: the files, the lines and the reverts.
                let files: BTreeSet<&String> = spec.iter().chain(code.iter()).map(|c| &c.0).collect();
                let added: usize = spec.iter().chain(code.iter()).filter(|c| c.4.is_empty()).map(|c| c.2).sum();
                let removed: usize = spec.iter().chain(code.iter()).filter(|c| c.4.is_empty()).map(|c| c.3).sum();
                if files.is_empty() {
                    rows.push(Row { line: Line::styled("No edits in this session yet.", theme.dim), key: None });
                } else {
                    rows.push(Row {
                        line: Line::from(vec![
                            Span::styled(format!("{} changed", plural(files.len(), "file")), theme.heading),
                            Span::styled(format!("  +{added}"), theme.added),
                            Span::styled(format!(" -{removed}"), theme.removed),
                            Span::styled(format!("  {} · {}", plural(spec.len(), "specification edit"), plural(code.len(), "code edit")), theme.faint),
                        ]),
                        key: None,
                    });
                }
                rows.push(Row { line: Line::default(), key: None });
                for (title, group, style) in [("Specification", &spec, theme.specification), ("Implementation", &code, theme.implementation)] {
                    if group.is_empty() {
                        continue;
                    }
                    rows.push(Row { line: Line::styled(title.to_string(), theme.dim.add_modifier(Modifier::BOLD)), key: None });
                    for (index, (path, action, added, removed, state)) in group.iter().enumerate() {
                        if !keep(path) {
                            continue;
                        }
                        rows.push(Row {
                            line: Line::from(vec![
                                Span::styled(format!("  {path}"), style),
                                Span::styled(format!("  {action}{state}"), theme.faint),
                                Span::styled(format!("  +{added}"), theme.added),
                                Span::styled(format!(" -{removed}"), theme.removed),
                            ]),
                            key: Some(format!("{title}:{index}")),
                        });
                    }
                    rows.push(Row { line: Line::default(), key: None });
                }
                rows.push(Row { line: Line::styled("Before this session (git status)", theme.dim.add_modifier(Modifier::BOLD)), key: None });
                if self.panels.before.is_empty() {
                    rows.push(Row { line: Line::styled("  clean, or not a git repository", theme.faint), key: None });
                }
                for line in &self.panels.before {
                    rows.push(Row { line: Line::styled(format!("  {line}"), theme.dim), key: None });
                }
            }
            Kind::Activity => {
                match &self.turn.busy {
                    Some(busy) => rows.push(Row {
                        line: Line::from(vec![
                            Span::styled(format!("{} ", text::spinner(theme, busy.since)), theme.accent),
                            Span::raw(busy.phase.clone()),
                            Span::styled(format!("  {}", text::seconds(busy.since)), theme.faint),
                        ]),
                        key: None,
                    }),
                    None => rows.push(Row { line: Line::styled("No turn runs.", theme.dim), key: None }),
                }
                for entry in &self.transcript.entries {
                    let Body::Tools(tools) = &entry.body else { continue };
                    for tool in tools.iter().filter(|t| t.state.live()) {
                        rows.push(Row {
                            line: Line::from(vec![
                                Span::styled(format!("  {} ", text::spinner(theme, tool.started)), theme.accent),
                                Span::raw(format!("{} {}", super::entries::verb(&tool.name), super::entries::subject(&tool.name, &tool.input))),
                                Span::styled(format!("  {}", text::since(tool.started)), theme.faint),
                            ]),
                            key: None,
                        });
                    }
                }
                rows.push(Row { line: Line::default(), key: None });
                let processes = self.shared.ctx.processes.list();
                rows.push(Row { line: Line::styled(format!("Background processes · {}", processes.len()), theme.heading), key: None });
                for process in processes {
                    let done = process.outcome.lock().ok().and_then(|o| o.as_ref().map(|o| format!("{o:?}")));
                    let state = done.unwrap_or_else(|| format!("running {}", text::since(process.started)));
                    rows.push(Row { line: Line::from(vec![Span::styled(format!("  [{}] ", process.id), theme.faint), Span::raw(process.command.clone()), Span::styled(format!("  {state}"), theme.faint)]), key: None });
                }
                rows.push(Row { line: Line::default(), key: None });
                let handoffs: Vec<_> = self.transcript.entries.iter().filter_map(|e| match &e.body {
                    Body::Handoff { scope, result, started, ms } => Some((scope, result, started, ms)),
                    _ => None,
                }).collect();
                rows.push(Row { line: Line::styled(format!("Handoffs · {}", handoffs.len()), theme.heading), key: None });
                for (scope, result, started, ms) in handoffs {
                    let (status, style) = match result {
                        None => (format!("running {}", text::since(*started)), theme.implementation),
                        Some(r) if r.completed => (r.status.clone(), theme.ok),
                        Some(r) if r.failed => (r.status.clone(), theme.error),
                        Some(r) => (r.status.clone(), theme.warning),
                    };
                    let time = ms.map(text::duration).unwrap_or_default();
                    rows.push(Row {
                        line: Line::from(vec![Span::styled(format!("  {} ", scope.kind), theme.faint), Span::styled(status, style), Span::styled(format!("  {} changed  {time}", scope.changed.len()), theme.faint)]),
                        key: None,
                    });
                }
                rows.push(Row { line: Line::default(), key: None });
                let queued = self.shared.queued();
                rows.push(Row { line: Line::styled(format!("Queued messages · {}", queued.len()), theme.heading), key: None });
                for (index, message) in queued.iter().enumerate() {
                    rows.push(Row { line: Line::from(vec![Span::styled(format!("  {} ", index + 1), theme.faint), Span::raw(truncate(&message.replace('\n', " "), width_.saturating_sub(6), "…"))]), key: Some(format!("queue:{index}")) });
                }
            }
            Kind::Sessions => {
                let Some((mine, others)) = &self.panels.sessions else {
                    rows.push(Row { line: Line::styled("reading the sessions", theme.dim), key: None });
                    return rows;
                };
                let content: Option<BTreeSet<&PathBuf>> = self.panels.session_matches.as_ref().map(|m| m.iter().collect());
                for (title, list) in [("This project", mine), ("Other projects", others)] {
                    let shown: Vec<_> = list
                        .iter()
                        .filter(|s| s.messages > 0 || s.id == self.shared.snapshot.session)
                        .filter(|s| filter.is_empty() || keep(s.label()) || keep(&s.id) || content.as_ref().is_some_and(|c| c.contains(&s.path)))
                        .collect();
                    if shown.is_empty() && title == "Other projects" {
                        continue;
                    }
                    rows.push(Row { line: Line::styled(title.to_string(), theme.dim.add_modifier(Modifier::BOLD)), key: None });
                    if shown.is_empty() {
                        rows.push(Row { line: Line::styled("  no session matches", theme.faint), key: None });
                    }
                    for s in shown {
                        let current = s.id == self.shared.snapshot.session;
                        let minutes = s.modified.elapsed().map(|d| d.as_secs() / 60).unwrap_or(0);
                        let age = match minutes {
                            0 => "now".to_string(),
                            m if m < 60 => format!("{m} min ago"),
                            m if m < 48 * 60 => format!("{} h ago", m / 60),
                            m => format!("{} days ago", m / (24 * 60)),
                        };
                        let project = if title == "Other projects" { Path::new(&s.root).file_name().map(|n| format!("{} · ", n.to_string_lossy())).unwrap_or_default() } else { String::new() };
                        let facts = format!("{project}{age} · {}", plural(s.messages, "message"));
                        let room = width_.saturating_sub(text::width(&facts) + 6).max(10);
                        let label = truncate(&s.label().replace('\n', " "), room, "…");
                        let pad = room.saturating_sub(text::width(&label));
                        rows.push(Row {
                            line: Line::from(vec![
                                Span::styled(if current { "● " } else { "  " }, theme.accent),
                                Span::raw(label),
                                Span::raw(" ".repeat(pad + 2)),
                                Span::styled(facts, theme.faint),
                            ]),
                            key: Some(s.path.display().to_string()),
                        });
                    }
                }
            }
        }
        rows
    }

    /// The details of the selected declaration.
    fn spec_detail(&self, key: &str, width_: usize) -> Vec<Line<'static>> {
        let theme = &self.look.theme;
        let Some((current, _)) = &self.panels.spec else { return Vec::new() };
        let Some(decl) = current.declarations.get(key) else { return Vec::new() };
        let mut out = vec![Line::from(vec![
            Span::styled(name_of(key).to_string(), theme.specification.add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {}{}{}", decl.keyword, if decl.is_abstract { " abstract" } else { "" }, if decl.exported { " exported" } else { "" }), theme.faint),
        ])];
        let (changed, outstanding) = self.panels.marks(key);
        if changed {
            out.push(Line::styled("changed in this session", theme.accent));
        }
        if outstanding {
            out.push(Line::styled("waits for implementation", theme.warning));
        }
        if let Some(description) = decl.resolved.get("description").and_then(|v| v.as_str()) {
            out.extend(text::wrap(vec![Span::styled(description.to_string(), theme.dim)], width_, vec![], vec![]));
        }
        if !decl.bases.is_empty() {
            out.push(Line::from(vec![Span::styled("extends ", theme.faint), Span::raw(decl.bases.iter().map(|b| name_of(b).to_string()).collect::<Vec<_>>().join(", "))]));
        }
        for (name, value) in decl.resolved.iter().filter(|(k, _)| k.as_str() != "description").take(12) {
            out.push(Line::from(vec![Span::styled(format!("{name}: "), theme.faint), Span::raw(short(value, width_.saturating_sub(name.len() + 2)))]));
        }
        if !decl.relations.is_empty() {
            out.push(Line::styled("relations", theme.faint));
            for relation in decl.relations.iter().take(10) {
                out.push(Line::raw(format!("  {}", truncate(relation, width_.saturating_sub(2), "…"))));
            }
        }
        let dependents = dependents(current, key);
        if !dependents.is_empty() {
            out.push(Line::from(vec![Span::styled("used by ", theme.faint), Span::raw(truncate(&dependents.iter().map(|d| name_of(d)).collect::<Vec<_>>().join(", "), width_.saturating_sub(8), "…"))]));
        }
        out
    }

    /// The keys of the open panel. Returns false for a key that the
    /// panel does not use.
    pub fn panel_key(&mut self, key: KeyEvent) -> bool {
        let Some(kind) = self.panels.open else { return false };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Resume searches as the user types.
        if kind == Kind::Sessions {
            match key.code {
                KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                    self.panels.filter.push(c);
                    self.panels.cursor = 0;
                    self.search_sessions();
                    return true;
                }
                KeyCode::Backspace => {
                    self.panels.filter.pop();
                    self.panels.cursor = 0;
                    self.search_sessions();
                    return true;
                }
                KeyCode::Esc if !self.panels.filter.is_empty() => {
                    self.panels.filter.clear();
                    self.search_sessions();
                    return true;
                }
                _ => {}
            }
        }
        if self.panels.filtering {
            match key.code {
                KeyCode::Esc => {
                    self.panels.filtering = false;
                    self.panels.filter.clear();
                }
                KeyCode::Enter => self.panels.filtering = false,
                KeyCode::Backspace => {
                    self.panels.filter.pop();
                }
                KeyCode::Char(c) if !ctrl => {
                    self.panels.filter.push(c);
                    self.panels.cursor = 0;
                }
                _ => return false,
            }
            if kind == Kind::Sessions {
                self.search_sessions();
            }
            return true;
        }
        let width_ = self.layout.areas.panel.width as usize;
        let rows = self.rows(kind, &self.look.theme.clone(), width_);
        let selectable: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.key.is_some()).map(|(i, _)| i).collect();
        let position = selectable.iter().position(|i| *i >= self.panels.cursor).unwrap_or(0);
        let page = (self.layout.areas.panel.height as usize).saturating_sub(4).max(1);
        let moved = |app: &mut App, to: usize| {
            if let Some(row) = selectable.get(to) {
                app.panels.cursor = *row;
            }
        };
        let current_key = selectable.get(position).and_then(|i| rows[*i].key.clone());
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => moved(self, position.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => moved(self, (position + 1).min(selectable.len().saturating_sub(1))),
            KeyCode::PageUp => {
                if selectable.is_empty() {
                    self.panels.scroll = self.panels.scroll.saturating_sub(page);
                } else {
                    moved(self, position.saturating_sub(page));
                }
            }
            KeyCode::PageDown => {
                if selectable.is_empty() {
                    self.panels.scroll += page;
                } else {
                    moved(self, (position + page).min(selectable.len().saturating_sub(1)));
                }
            }
            KeyCode::Home => moved(self, 0),
            KeyCode::End => moved(self, selectable.len().saturating_sub(1)),
            KeyCode::Char('/') => {
                self.panels.filtering = true;
                self.panels.filter.clear();
            }
            KeyCode::Enter => match (kind, current_key) {
                (Kind::Specification, Some(key)) => self.follow_picker(&key),
                (Kind::Sessions, Some(path)) => {
                    let id = Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    if id == self.shared.snapshot.session {
                        self.close_sheet();
                        self.info("This session is open already.");
                    } else {
                        self.close_sheet();
                        self.requests.command = Some(format!("/resume {id}"));
                    }
                }
                (Kind::Changes, Some(key)) => self.show_change(&key),
                (Kind::Activity, Some(key)) => {
                    if let Some(index) = key.strip_prefix("queue:").and_then(|i| i.parse::<usize>().ok()) {
                        self.edit_queued(index);
                    }
                }
                _ => {}
            },
            KeyCode::Char('i') if kind == Kind::Specification => {
                if let Some(key) = current_key {
                    let name = name_of(&key).to_string();
                    let text = self.composer.text().to_string();
                    let space = if text.is_empty() || text.ends_with(' ') { "" } else { " " };
                    self.composer.type_text(&format!("{space}@{name} "));
                    self.layout.focus = Focus::Composer;
                }
            }
            KeyCode::Char('e') if kind == Kind::Sessions && ctrl => {
                if let Some(path) = current_key {
                    self.dialogs.overlay = Some(Overlay::Input(overlay::Input { title: "Rename the session".into(), purpose: Purpose::Rename(path.into()), help: "A title for the session browser.".into(), value: String::new(), error: None }));
                }
            }
            KeyCode::Delete if kind == Kind::Sessions => {
                if let Some(path) = current_key {
                    self.confirm_delete(&path, None);
                }
            }
            KeyCode::Delete if kind == Kind::Activity => {
                if let Some(index) = current_key.and_then(|k| k.strip_prefix("queue:").and_then(|i| i.parse::<usize>().ok())) {
                    if let Ok(mut queue) = self.shared.steer.lock() {
                        if index < queue.len() {
                            queue.remove(index);
                        }
                    }
                }
            }
            KeyCode::Char('g') if kind == Kind::Specification => self.load_spec(),
            KeyCode::Char(c) if kind == Kind::Specification && !ctrl => return current_key.is_some_and(|key| self.declaration_key(c, &key)),
            _ => return false,
        }
        true
    }

    /// Takes a queued message back into the composer.
    pub fn edit_queued(&mut self, index: usize) {
        let taken = self.shared.steer.lock().ok().and_then(|mut q| (index < q.len()).then(|| q.remove(index)));
        if let Some(text) = taken {
            if !self.composer.is_empty() {
                let draft = self.composer.text().to_string();
                self.composer.set(&format!("{text}\n{draft}"));
            } else {
                self.composer.set(&text);
            }
            self.layout.focus = Focus::Composer;
        }
    }

    /// Searches the messages of the sessions in the background.
    fn search_sessions(&mut self) {
        self.panels.session_search += 1;
        self.panels.session_matches = None;
        let query = self.panels.filter.to_lowercase();
        if query.len() < 3 {
            return;
        }
        let generation = self.panels.session_search;
        let paths: Vec<PathBuf> = self.panels.sessions.iter().flat_map(|(a, b)| a.iter().chain(b.iter()).map(|s| s.path.clone())).collect();
        let sender = self.channels.background.clone();
        tokio::task::spawn_blocking(move || {
            let found = paths.into_iter().filter(|p| piton_chat_core::session::mentions(p, &query)).collect();
            let _ = sender.send(Background::SessionSearch(generation, found));
        });
    }

    /// A picker of the declarations that relate to one.
    fn follow_picker(&mut self, key: &str) {
        let Some((current, _)) = &self.panels.spec else { return };
        let Some(decl) = current.declarations.get(key) else { return };
        let mut entries = Vec::new();
        let mut add = |target: &str, group: &str, detail: String| {
            if current.declarations.contains_key(target) {
                entries.push(overlay::Entry { key: target.to_string(), label: name_of(target).to_string(), detail, group: group.to_string(), ..Default::default() });
            }
        };
        for base in &decl.bases {
            add(base, "bases", file_of(base).to_string());
        }
        for relation in &decl.relations {
            let (word, target) = relation.split_once(' ').unwrap_or(("", relation));
            add(target, "relations", word.to_string());
        }
        for dependent in dependents(current, key) {
            add(&dependent, "used by", file_of(&dependent).to_string());
        }
        if entries.is_empty() {
            self.info(format!("{} has no related declarations.", name_of(key)));
            return;
        }
        self.dialogs.overlay = Some(Overlay::Picker(overlay::Picker::new(format!("Related to {}", name_of(key)), Purpose::Follow, entries)));
    }

    /// Moves the specification cursor to a declaration.
    pub fn select_declaration(&mut self, key: &str) {
        self.panels.filter.clear();
        let width_ = self.layout.areas.panel.width as usize;
        let rows = self.rows(Kind::Specification, &self.look.theme.clone(), width_);
        if let Some(index) = rows.iter().position(|r| r.key.as_deref() == Some(key)) {
            self.panels.cursor = index;
        }
    }

    pub fn show_change(&mut self, key: &str) {
        let Some((group, index)) = key.split_once(':') else { return };
        let index: usize = index.parse().unwrap_or(0);
        let spec = group == "Specification";
        let changes: Vec<_> = self
            .transcript
            .entries
            .iter()
            .filter_map(|e| match &e.body {
                Body::Tools(tools) => Some(tools),
                _ => None,
            })
            .flatten()
            .filter(|t| matches!(t.state, ToolState::Done | ToolState::Reverted))
            .flat_map(|t| t.changes.iter())
            .filter(|c| c.path.ends_with(".pi") == spec)
            .collect();
        let Some(change) = changes.get(index) else { return };
        let width_ = (self.layout.areas.transcript.width as usize).max(60).saturating_sub(4);
        let lines = super::diff::render(&change.diff, &change.path, width_, 5000, &self.look.theme);
        let mut viewer = overlay::Viewer::new(format!("Changes › {} {}", change.action, change.path), lines);
        viewer.back = true;
        viewer.wide = true;
        self.dialogs.overlay = Some(Overlay::Viewer(viewer));
    }
}

/// The declarations that name a declaration as a base or in a relation.
fn dependents(snapshot: &SpecSnapshot, key: &str) -> Vec<String> {
    snapshot
        .declarations
        .values()
        .filter(|d| d.key != key && (d.bases.iter().any(|b| b == key) || d.relations.iter().any(|r| r.rsplit(' ').next() == Some(key))))
        .map(|d| d.key.clone())
        .collect()
}

/// Draws the open view in the area inside its dialog.
pub fn draw(frame: &mut Frame, inner: Rect, app: &mut App) {
    let Some(kind) = app.panels.open else { return };
    let theme = app.look.theme.clone();
    let width_ = inner.width as usize;
    let focused = app.layout.focus == Focus::Panel;
    let filter_line = if kind == Kind::Sessions {
        Some(Line::from(vec![Span::styled("Search ", theme.dim), Span::styled("› ", theme.accent), Span::raw(app.panels.filter.clone()), Span::styled("▏", theme.accent)]))
    } else if app.panels.filtering || !app.panels.filter.is_empty() {
        Some(Line::from(vec![Span::styled("/", theme.accent), Span::raw(app.panels.filter.clone()), Span::styled(if app.panels.filtering { "▏" } else { "" }, theme.accent)]))
    } else {
        None
    };
    let mut y = inner.y;
    if let Some(line) = filter_line {
        frame.render_widget(Paragraph::new(line), Rect { y: inner.y, height: 1, ..inner });
        y += if kind == Kind::Sessions { 2 } else { 1 };
    }
    app.layout.areas.panel = Rect { y, height: (inner.y + inner.height).saturating_sub(y), ..inner };
    let rows = app.rows(kind, &theme, width_);
    if let Some(key) = app.panels.cursor_key.take() {
        if let Some(index) = rows.iter().position(|r| r.key.as_deref() == Some(key.as_str())) {
            app.panels.cursor = index;
        }
    }
    // The cursor goes to the first row that can be chosen.
    if rows.get(app.panels.cursor).is_none_or(|r| r.key.is_none()) {
        if let Some(index) = rows.iter().skip(app.panels.cursor).position(|r| r.key.is_some()).map(|i| i + app.panels.cursor).or_else(|| rows.iter().position(|r| r.key.is_some())) {
            app.panels.cursor = index;
        }
    }
    // The details of a declaration take the lower part.
    let detail = match kind {
        Kind::Specification => rows.get(app.panels.cursor).and_then(|r| r.key.clone()).map(|k| app.spec_detail(&k, width_)).unwrap_or_default(),
        _ => Vec::new(),
    };
    let available = (inner.y + inner.height).saturating_sub(y) as usize;
    let detail_height = if detail.is_empty() { 0 } else { detail.len().min(available / 2) + 1 };
    let list_height = available.saturating_sub(detail_height);
    let has_keys = rows.iter().any(|r| r.key.is_some());
    if has_keys {
        if app.panels.cursor < app.panels.scroll {
            app.panels.scroll = app.panels.cursor;
        } else if app.panels.cursor >= app.panels.scroll + list_height {
            app.panels.scroll = app.panels.cursor + 1 - list_height;
        }
    }
    app.panels.scroll = app.panels.scroll.min(rows.len().saturating_sub(list_height.max(1)));
    for (index, row) in rows.iter().enumerate().skip(app.panels.scroll).take(list_height) {
        let selected = has_keys && index == app.panels.cursor && row.key.is_some();
        // The selected row has a mark and a band, so it shows without colour.
        let mut line = row.line.clone();
        if selected && focused {
            if let Some(first) = line.spans.first_mut() {
                if first.content.starts_with("  ") {
                    first.content = format!("› {}", &first.content[2..]).into();
                }
            }
        }
        let line = text::truncate_line(line, width_, theme.glyphs.ellipsis);
        let line = if selected && focused { text::pad(line, width_, theme.selection) } else { line };
        let style = if selected && focused {
            theme.selection
        } else if selected {
            Style::default().add_modifier(Modifier::UNDERLINED)
        } else {
            Style::default()
        };
        frame.render_widget(Paragraph::new(line).style(style), Rect { x: inner.x, y, width: inner.width, height: 1 });
        y += 1;
    }
    if detail_height > 0 {
        let top = inner.y + inner.height - detail_height as u16;
        let rule = theme.glyphs.rule.repeat(width_);
        frame.render_widget(Paragraph::new(Span::styled(rule, theme.faint)), Rect { x: inner.x, y: top, width: inner.width, height: 1 });
        for (offset, line) in detail.into_iter().take(detail_height - 1).enumerate() {
            let line = text::truncate_line(line, width_, theme.glyphs.ellipsis);
            frame.render_widget(Paragraph::new(line), Rect { x: inner.x, y: top + 1 + offset as u16, width: inner.width, height: 1 });
        }
    }
}

/// A change of the session, as the workspace lists it.
pub struct SessionChange {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    pub reverted: bool,
}

impl App {
    /// The changes of the session in two groups: the specification and the
    /// implementation, in the order of `show_change`.
    pub fn session_changes(&self) -> (Vec<SessionChange>, Vec<SessionChange>) {
        let mut spec = Vec::new();
        let mut code = Vec::new();
        for entry in &self.transcript.entries {
            let Body::Tools(tools) = &entry.body else { continue };
            for tool in tools {
                if !matches!(tool.state, ToolState::Done | ToolState::Reverted) {
                    continue;
                }
                for change in &tool.changes {
                    let item = SessionChange { path: change.path.clone(), added: change.added, removed: change.removed, reverted: tool.state == ToolState::Reverted };
                    if change.path.ends_with(".pi") {
                        spec.push(item);
                    } else {
                        code.push(item);
                    }
                }
            }
        }
        (spec, code)
    }
}
