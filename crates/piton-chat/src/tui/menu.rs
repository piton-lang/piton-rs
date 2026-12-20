//! The menu bar and its pull-down menus.
//!
//! piton: Workstation.actionBar
//!
//! The menus come from the registry. A menu item runs its command with
//! [`App::run`], as a key or the palette does.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::registry::{self, Action, Command, MENUS};
use super::text::width;
use super::widgets;
use super::App;

#[derive(Debug, Default)]
pub struct MenuState {
    /// The open menu, by index in [`MENUS`].
    pub open: Option<usize>,
    /// The item in focus in the open menu.
    pub item: usize,
    /// The item in focus in the open submenu.
    pub sub: Option<usize>,
    /// The area of each title of the action bar.
    pub titles: Vec<Rect>,
    /// The area of the items of the open menu, and of the submenu.
    pub list: Rect,
    pub sub_list: Rect,
}

impl MenuState {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn open_bar(&mut self, index: usize) {
        self.open = Some(index.min(MENUS.len() - 1));
        self.item = 0;
        self.sub = None;
        self.skip(1);
    }

    /// Esc: closes the submenu, else the menu.
    pub fn close_one(&mut self) {
        if self.sub.is_some() {
            self.sub = None;
        } else {
            self.open = None;
        }
    }

    fn items(&self) -> Vec<&'static Command> {
        self.open.map(|i| registry::menu(MENUS[i].0)).unwrap_or_default()
    }

    fn sub_items(&self) -> Vec<&'static Command> {
        let items = self.items();
        match (self.open, items.get(self.item)) {
            (Some(i), Some(command)) if !command.group.is_empty() => registry::submenu(MENUS[i].0, command.group),
            _ => Vec::new(),
        }
    }

    /// Moves the focus to the next item that is not a separator.
    fn skip(&mut self, direction: isize) {
        let items = if self.sub.is_some() { self.sub_items() } else { self.items() };
        if items.is_empty() {
            return;
        }
        let count = items.len() as isize;
        let mut at = if self.sub.is_some() { self.sub.unwrap_or(0) } else { self.item } as isize;
        for _ in 0..count {
            if items[at as usize].action != Action::Separator {
                break;
            }
            at = (at + direction).rem_euclid(count);
        }
        if self.sub.is_some() {
            self.sub = Some(at as usize);
        } else {
            self.item = at as usize;
        }
    }

    fn step(&mut self, direction: isize) {
        let count = if self.sub.is_some() { self.sub_items().len() } else { self.items().len() } as isize;
        if count == 0 {
            return;
        }
        if let Some(sub) = self.sub {
            self.sub = Some(((sub as isize + direction).rem_euclid(count)) as usize);
        } else {
            self.item = ((self.item as isize + direction).rem_euclid(count)) as usize;
        }
        self.skip(direction);
    }
}

/// The letter that selects an item: its fixed letter, else the first letter
/// of its title that no earlier item of the menu uses.
// piton: Workstation.actionBar
fn mnemonics(items: &[&Command]) -> Vec<Option<usize>> {
    let mut used: std::collections::BTreeSet<char> = items.iter().filter_map(|c| super::registry::LETTERS.iter().find(|(id, _)| *id == c.id).map(|(_, l)| *l)).collect();
    items
        .iter()
        .map(|command| {
            if command.action == Action::Separator {
                return None;
            }
            let title = if command.group.is_empty() { command.title } else { command.group };
            if let Some((_, letter)) = super::registry::LETTERS.iter().find(|(id, _)| *id == command.id) {
                return title.char_indices().find(|(_, c)| c.to_ascii_lowercase() == *letter).map(|(i, _)| i);
            }
            for (index, c) in title.char_indices() {
                let lower = c.to_ascii_lowercase();
                if c.is_ascii_alphabetic() && used.insert(lower) {
                    return Some(index);
                }
            }
            None
        })
        .collect()
}

impl App {
    /// Alt with the letter of a menu opens it. It gives true when it used
    /// the key.
    pub fn menu_mnemonic(&mut self, key: &KeyEvent) -> bool {
        if !key.modifiers.contains(KeyModifiers::ALT) {
            return false;
        }
        let KeyCode::Char(c) = key.code else { return false };
        match MENUS.iter().position(|(_, m)| *m == c.to_ascii_lowercase()) {
            Some(index) => {
                self.menu.open_bar(index);
                true
            }
            None => false,
        }
    }

    /// The keys of an open menu.
    pub fn menu_key(&mut self, key: KeyEvent) {
        let items = self.menu.items();
        match key.code {
            KeyCode::Esc => self.menu.close_one(),
            KeyCode::F(10) => self.menu.open = None,
            KeyCode::Left => {
                if self.menu.sub.is_some() {
                    self.menu.sub = None;
                } else if let Some(open) = self.menu.open {
                    self.menu.open_bar((open + MENUS.len() - 1) % MENUS.len());
                }
            }
            KeyCode::Right => {
                let group = items.get(self.menu.item).is_some_and(|c| !c.group.is_empty());
                if group && self.menu.sub.is_none() {
                    self.menu.sub = Some(0);
                    self.menu.skip(1);
                } else if let Some(open) = self.menu.open {
                    self.menu.open_bar((open + 1) % MENUS.len());
                }
            }
            KeyCode::Up => self.menu.step(-1),
            KeyCode::Down => self.menu.step(1),
            KeyCode::Home => {
                self.menu.item = 0;
                self.menu.skip(1);
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.menu_choose(),
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(index) = MENUS.iter().position(|(_, m)| *m == c.to_ascii_lowercase()) {
                    self.menu.open_bar(index);
                }
            }
            KeyCode::Char(c) => {
                let list = if self.menu.sub.is_some() { self.menu.sub_items() } else { items };
                let marks = mnemonics(&list);
                let found = list.iter().zip(marks).position(|(command, mark)| {
                    let title = if command.group.is_empty() || self.menu.sub.is_some() { command.title } else { command.group };
                    mark.is_some_and(|i| title[i..].chars().next().is_some_and(|m| m.eq_ignore_ascii_case(&c)))
                });
                if let Some(index) = found {
                    if self.menu.sub.is_some() {
                        self.menu.sub = Some(index);
                    } else {
                        self.menu.item = index;
                    }
                    self.menu_choose();
                }
            }
            _ => {}
        }
    }

    /// Enter on an item: opens its submenu, or runs it and closes the menu.
    fn menu_choose(&mut self) {
        let items = self.menu.items();
        let command = match self.menu.sub {
            Some(sub) => self.menu.sub_items().get(sub).copied(),
            None => {
                let command = items.get(self.menu.item).copied();
                if command.is_some_and(|c| !c.group.is_empty()) {
                    self.menu.sub = Some(0);
                    self.menu.skip(1);
                    return;
                }
                command
            }
        };
        let Some(command) = command else { return };
        if command.action == Action::Separator || !self.command_state(command).enabled {
            return;
        }
        self.menu.open = None;
        self.menu.sub = None;
        self.run(command.id);
    }

    /// A click: on a title it opens or closes the menu, on an item it runs
    /// it, and outside it closes the menu. It gives true when it used the
    /// click.
    pub fn menu_click(&mut self, column: u16, row: u16) -> bool {
        let inside = |r: Rect| column >= r.x && column < r.x + r.width && row >= r.y && row < r.y + r.height;
        if let Some(index) = self.menu.titles.iter().position(|r| inside(*r)) {
            if self.menu.open == Some(index) {
                self.menu.open = None;
            } else {
                self.menu.open_bar(index);
            }
            return true;
        }
        if !self.menu.is_open() {
            return false;
        }
        if self.menu.sub.is_some() && inside(self.menu.sub_list) {
            let index = (row - self.menu.sub_list.y) as usize;
            if index < self.menu.sub_items().len() {
                self.menu.sub = Some(index);
                self.menu_choose();
            }
            return true;
        }
        if inside(self.menu.list) {
            let index = (row - self.menu.list.y) as usize;
            if index < self.menu.items().len() {
                self.menu.item = index;
                self.menu.sub = None;
                self.menu_choose();
            }
            return true;
        }
        self.menu.open = None;
        self.menu.sub = None;
        true
    }

    /// The mouse moves over an open menu: the item under it takes the focus.
    pub fn menu_hover(&mut self, column: u16, row: u16) {
        let inside = |r: Rect| column >= r.x && column < r.x + r.width && row >= r.y && row < r.y + r.height;
        if let Some(index) = self.menu.titles.iter().position(|r| inside(*r)) {
            if self.menu.open.is_some() && self.menu.open != Some(index) {
                self.menu.open_bar(index);
            }
        }
    }
}

/// Draws the action bar in a row of one line.
pub fn draw_bar(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.shown_theme();
    widgets::fill(frame, area, theme.ws.bar);
    let mut x = area.x + 1;
    let mut titles = Vec::new();
    for (index, (title, mnemonic)) in MENUS.iter().enumerate() {
        let label_width = width(title) as u16 + 2;
        if x + label_width > area.x + area.width {
            break;
        }
        let open = app.menu.open == Some(index);
        let base = if open { theme.ws.highlight } else { theme.ws.bar };
        let at = title.to_ascii_lowercase().find(*mnemonic).unwrap_or(0);
        let mark_style = if open { base.add_modifier(Modifier::UNDERLINED | Modifier::BOLD) } else { theme.ws.bar_key.add_modifier(Modifier::UNDERLINED) };
        let line = Line::from(vec![
            Span::styled(format!(" {}", &title[..at]), base),
            Span::styled(title[at..at + 1].to_string(), mark_style),
            Span::styled(format!("{} ", &title[at + 1..]), base),
        ]);
        let rect = Rect { x, y: area.y, width: label_width, height: 1 };
        frame.render_widget(Paragraph::new(line), rect);
        titles.push(rect);
        x += label_width + 1;
    }
    // The name of the project at the right, quiet, when it fits. A
    // windowed theme shows it in the frame of the window.
    let project = app.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let right = format!("{project} ");
    let w = width(&right) as u16;
    if !theme.ws.windowed && x + w + 2 < area.x + area.width {
        frame.render_widget(Paragraph::new(Span::styled(right, theme.ws.bar.patch(theme.faint))), Rect { x: area.x + area.width - w, y: area.y, width: w, height: 1 });
    }
    app.menu.titles = titles;
}

/// The lines of a menu: each item with its check, its title, its mnemonic,
/// its key and its submenu mark.
fn draw_list(frame: &mut Frame, x: u16, y: u16, items: &[&'static Command], focus: Option<usize>, in_sub: bool, app: &App) -> Rect {
    let theme = &app.theme;
    let f = &theme.ws.frame;
    let title_of = |c: &Command| if c.group.is_empty() || in_sub { c.title } else { c.group };
    let title_width = items.iter().map(|c| width(title_of(c))).max().unwrap_or(4);
    let key_width = items.iter().filter(|c| c.group.is_empty() || in_sub).map(|c| width(c.key)).max().unwrap_or(0);
    let inner = 2 + title_width + if key_width > 0 { key_width + 3 } else { 2 } + 1;
    let screen = frame.area();
    let outer_width = (inner as u16 + 2).min(screen.width);
    let x = x.min(screen.width.saturating_sub(outer_width + 1));
    let outer = Rect { x, y, width: outer_width, height: (items.len() as u16 + 2).min(screen.height.saturating_sub(y)) };
    let content = widgets::frame_box(frame, outer, "", theme);
    let marks = mnemonics(items);
    for (index, command) in items.iter().enumerate() {
        let row = content.y + index as u16;
        if row >= content.y + content.height {
            break;
        }
        if command.action == Action::Separator {
            widgets::frame_rule(frame, outer, row, theme);
            continue;
        }
        let state = app.command_state(command);
        let focused = focus == Some(index);
        let base = if focused { theme.ws.highlight } else { theme.ws.raised };
        let text_style = if !state.enabled { base.patch(theme.faint) } else { base };
        let check = match state.checked {
            Some(true) if in_sub || command.group.is_empty() => format!("{} ", f.check),
            _ => "  ".to_string(),
        };
        let title = title_of(command);
        let mut spans = vec![Span::styled(check, base.patch(if focused { base } else { theme.accent }))];
        match marks[index] {
            Some(at) if state.enabled => {
                let end = at + title[at..].chars().next().map(char::len_utf8).unwrap_or(1);
                spans.push(Span::styled(title[..at].to_string(), text_style));
                spans.push(Span::styled(title[at..end].to_string(), if focused { text_style.add_modifier(Modifier::UNDERLINED) } else { text_style.patch(theme.accent).add_modifier(Modifier::UNDERLINED) }));
                spans.push(Span::styled(title[end..].to_string(), text_style));
            }
            _ => spans.push(Span::styled(title.to_string(), text_style)),
        }
        let right = if !command.group.is_empty() && !in_sub {
            Span::styled(format!("{} ", f.submenu), text_style)
        } else {
            Span::styled(format!("{} ", command.key), if focused { base } else { base.patch(theme.dim) })
        };
        let line = widgets::spread(spans, vec![right], content.width as usize);
        frame.render_widget(Paragraph::new(line).style(base), Rect { x: content.x, y: row, width: content.width, height: 1 });
    }
    content
}

/// Draws the open menu and its submenu over the screen.
pub fn draw_open(frame: &mut Frame, app: &mut App) {
    let Some(open) = app.menu.open else {
        app.menu.list = Rect::default();
        app.menu.sub_list = Rect::default();
        return;
    };
    let Some(title) = app.menu.titles.get(open).copied() else { return };
    let items = app.menu.items();
    let list = draw_list(frame, title.x, title.y + 1, &items, if app.menu.sub.is_none() { Some(app.menu.item) } else { None }, false, app);
    app.menu.list = list;
    if app.menu.sub.is_some() {
        // The open group keeps a quiet mark while its submenu has the focus.
        let row = list.y + app.menu.item as u16;
        let sub_items = app.menu.sub_items();
        let content = draw_list(frame, list.x + list.width, row.saturating_sub(1), &sub_items, app.menu.sub, true, app);
        app.menu.sub_list = content;
    } else {
        app.menu.sub_list = Rect::default();
    }
}
