//! The views that open on demand: Changes, Activity, Resume, the
//! specification browser and Guidance. Each one is a dialog over the
//! conversation, and never a pane beside it.
//!
//! piton: Workstation.views
//!
//! A view keeps its row when a step, such as a diff, replaces it for a
//! moment. Esc closes the innermost part first.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::Span;
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::panels::Kind;
use super::text::width;
use super::{inspector, widgets, App, Focus, Theme};

/// The terminal size under which a view takes the whole area under the
/// menu bar.
const FULL_WIDTH: u16 = 100;
const FULL_HEIGHT: u16 = 26;

impl App {
    /// True while a view of this module is open.
    pub fn sheet_open(&self) -> bool {
        self.panels.open.is_some() || self.sidebar.visible
    }

    /// Closes the open view. The composer gets the focus, with its draft.
    pub fn close_sheet(&mut self) {
        self.panels.open = None;
        self.panels.filtering = false;
        self.sidebar.visible = false;
        self.sidebar.filtering = false;
        self.layout.focus = Focus::Composer;
    }

    // piton: ContextInspector.interaction
    /// Opens the Guidance view on a tab: Loaded or Available.
    pub fn open_guidance(&mut self, mode: inspector::Mode) {
        self.panels.open = None;
        if !self.sidebar.visible {
            // A new opening shows the context that runs now.
            self.sidebar.role = None;
        }
        self.sidebar.visible = true;
        self.sidebar.switch(mode);
        self.layout.focus = Focus::Inspector;
    }

    /// The keys of an open view. It gives true when it used the key.
    pub fn sheet_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            self.close_sheet();
            return true;
        }
        if self.sidebar.visible {
            match key.code {
                KeyCode::Tab | KeyCode::BackTab if !self.sidebar.filtering => {
                    let next = if self.sidebar.mode == inspector::Mode::Context { inspector::Mode::Library } else { inspector::Mode::Context };
                    self.sidebar.switch(next);
                    return true;
                }
                _ => {}
            }
            if self.inspector_key(key) {
                return true;
            }
        } else if self.panels.open.is_some() && self.panel_key(key) {
            return true;
        }
        if key.code == KeyCode::Esc {
            self.close_sheet();
        }
        // A view is modal: the other keys do nothing.
        true
    }

    /// A wheel event or a click while a view is open.
    pub fn sheet_mouse(&mut self, column: u16, row: u16, click: bool, scroll: i32) {
        if self.sidebar.visible {
            if click {
                if let Some(index) = self.layout.areas.tabs.iter().position(|r| r.width > 0 && column >= r.x && column < r.x + r.width && row == r.y) {
                    self.sidebar.switch(if index == 0 { inspector::Mode::Context } else { inspector::Mode::Library });
                    return;
                }
            }
            self.inspector_mouse(row, click, scroll);
            return;
        }
        if scroll != 0 {
            self.panels.scroll = (self.panels.scroll as i32 + scroll).max(0) as usize;
        } else if click && self.layout.areas.panel.width > 0 && row >= self.layout.areas.panel.y {
            self.panels.cursor = self.panels.scroll + (row - self.layout.areas.panel.y) as usize;
        }
    }
}

/// A centered area for a view.
fn place(body: Rect, wanted_width: u16, wanted_height: u16) -> Rect {
    if body.width < FULL_WIDTH || body.height < FULL_HEIGHT {
        return body;
    }
    let width_ = wanted_width.min(body.width.saturating_sub(4));
    let height = wanted_height.min(body.height.saturating_sub(2)).max(8);
    Rect { x: body.x + (body.width - width_) / 2, y: body.y + (body.height - height) / 3, width: width_, height }
}

/// The keys of a view, at the right of its bottom border.
fn keys_on_border(frame: &mut Frame, area: Rect, keys: &str, theme: &Theme) {
    let room = area.width.saturating_sub(4) as usize;
    let label = super::text::truncate(&format!(" {keys} "), room, "…");
    let w = width(&label) as u16;
    if w == 0 || area.height < 2 {
        return;
    }
    let at = Rect { x: area.x + area.width - 2 - w, y: area.y + area.height - 1, width: w, height: 1 };
    frame.render_widget(Paragraph::new(Span::styled(label, theme.ws.raised.patch(theme.dim))), at);
}

/// A row of tabs inside a view: the current tab in reverse video.
pub fn tabs(frame: &mut Frame, area: Rect, labels: &[&str], current: usize, theme: &Theme) -> Vec<Rect> {
    let mut x = area.x;
    let mut out = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let text_ = format!(" {label} ");
        let w = width(&text_) as u16;
        if x + w > area.x + area.width {
            break;
        }
        let style = if index == current { theme.ws.highlight.add_modifier(Modifier::BOLD) } else { theme.ws.raised.patch(theme.dim) };
        frame.render_widget(Paragraph::new(Span::styled(text_, style)), Rect { x, y: area.y, width: w, height: 1 });
        out.push(Rect { x, y: area.y, width: w, height: 1 });
        x += w + 1;
    }
    out
}

/// Draws the open view in the area under the menu bar.
pub fn draw(frame: &mut Frame, app: &mut App, body: Rect) {
    let theme = app.look.theme.clone();
    app.layout.areas.tabs.clear();
    if app.sidebar.visible {
        let area = place(body, 104, body.height);
        let full = area == body;
        let inner = frame_of(frame, area, "Guidance", full, &theme);
        let hint = if app.sidebar.filtering { "Enter keep · Esc clear" } else { "Tab switch · ↑↓ move · Enter text · r role · p previous · / filter · Esc close" };
        keys_on_border(frame, area, hint, &theme);
        let current = usize::from(app.sidebar.mode == inspector::Mode::Library);
        let content = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
        app.layout.areas.tabs = tabs(frame, Rect { height: 1, ..content }, &["Loaded", "Available"], current, &theme);
        let below = Rect { y: content.y + 2, height: content.height.saturating_sub(2), ..content };
        inspector::draw(frame, below, app);
        return;
    }
    let Some(kind) = app.panels.open else { return };
    let (title, hint, wanted_width) = match kind {
        Kind::Changes => ("Changes", "↑↓ move · Enter diff · / filter · Esc close", 120),
        Kind::Activity => ("Activity", "↑↓ move · Enter edit a queued message · Del remove it · Esc close", 96),
        Kind::Sessions => ("Resume", "type to search · Enter resume · Ctrl-E rename · Del delete · Esc close", 96),
        Kind::Specification => ("Specification", "↑↓ move · Enter related · r read · c copy · e edit · i insert · / filter · Esc close", 120),
    };
    let rows = app.panel_rows(kind, body.width.saturating_sub(8) as usize);
    let wanted_height = match kind {
        Kind::Specification => body.height,
        _ => rows as u16 + 4,
    };
    let area = place(body, wanted_width, wanted_height);
    let full = area == body;
    let inner = frame_of(frame, area, title, full, &theme);
    keys_on_border(frame, area, hint, &theme);
    let content = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    app.layout.areas.panel = content;
    super::panels::draw(frame, content, app);
}

/// The frame of a view. A view over the whole area keeps a frame too, so
/// its title and its keys show.
fn frame_of(frame: &mut Frame, area: Rect, title: &str, full: bool, theme: &Theme) -> Rect {
    if full {
        return widgets::frame_flat(frame, area, title, theme);
    }
    widgets::frame_box(frame, area, title, theme)
}
