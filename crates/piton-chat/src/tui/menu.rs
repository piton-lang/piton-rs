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
    /// The first item that shows in the menu and in the submenu, when the
    /// screen is too short for all of them.
    list_top: usize,
    sub_top: usize,
}

impl MenuState {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The count of menus whose titles the bar shows. Only these open.
    fn shown(&self) -> usize {
        self.titles.len().min(MENUS.len())
    }

    // piton: Workstation.actionBar
    /// Opens a menu of the bar. It gives false for a menu that the bar does
    /// not show, because a menu without its title has no place.
    pub fn open_bar(&mut self, index: usize) -> bool {
        if index >= self.shown() {
            return false;
        }
        self.open = Some(index);
        self.item = 0;
        self.sub = None;
        self.list_top = 0;
        self.sub_top = 0;
        self.skip(1);
        true
    }

    /// The next or the previous menu of the bar, round.
    fn turn(&mut self, direction: isize) {
        let (Some(open), count) = (self.open, self.shown() as isize) else { return };
        if count == 0 {
            self.open = None;
            return;
        }
        self.open_bar((open as isize + direction).rem_euclid(count) as usize);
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

    /// Alt with the letter of a menu opens it. It gives true when it used
    /// the key.
    pub fn mnemonic(&mut self, key: &KeyEvent) -> bool {
        if !key.modifiers.contains(KeyModifiers::ALT) {
            return false;
        }
        let KeyCode::Char(c) = key.code else { return false };
        match MENUS.iter().position(|(_, m)| *m == c.to_ascii_lowercase()) {
            Some(index) => self.open_bar(index),
            None => false,
        }
    }

    /// The mouse moves over an open menu: the item under it takes the focus.
    pub fn hover(&mut self, column: u16, row: u16) {
        let inside = |r: Rect| column >= r.x && column < r.x + r.width && row >= r.y && row < r.y + r.height;
        if let Some(index) = self.titles.iter().position(|r| inside(*r)) {
            if self.open.is_some() && self.open != Some(index) {
                let _ = self.open_bar(index);
            }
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
    /// The keys of an open menu.
    pub fn menu_key(&mut self, key: KeyEvent) {
        let items = self.dialogs.menu.items();
        match key.code {
            KeyCode::Esc => self.dialogs.menu.close_one(),
            KeyCode::F(10) => self.dialogs.menu.open = None,
            KeyCode::Left => {
                if self.dialogs.menu.sub.is_some() {
                    self.dialogs.menu.sub = None;
                } else {
                    self.dialogs.menu.turn(-1);
                }
            }
            KeyCode::Right => {
                let group = items.get(self.dialogs.menu.item).is_some_and(|c| !c.group.is_empty());
                if group && self.dialogs.menu.sub.is_none() {
                    self.dialogs.menu.sub = Some(0);
                    self.dialogs.menu.skip(1);
                } else {
                    self.dialogs.menu.turn(1);
                }
            }
            KeyCode::Up => self.dialogs.menu.step(-1),
            KeyCode::Down => self.dialogs.menu.step(1),
            KeyCode::Home => {
                self.dialogs.menu.item = 0;
                self.dialogs.menu.skip(1);
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.menu_choose(),
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(index) = MENUS.iter().position(|(_, m)| *m == c.to_ascii_lowercase()) {
                    let _ = self.dialogs.menu.open_bar(index);
                }
            }
            KeyCode::Char(c) => {
                let list = if self.dialogs.menu.sub.is_some() { self.dialogs.menu.sub_items() } else { items };
                let marks = mnemonics(&list);
                let found = list.iter().zip(marks).position(|(command, mark)| {
                    let title = if command.group.is_empty() || self.dialogs.menu.sub.is_some() { command.title } else { command.group };
                    mark.is_some_and(|i| title[i..].chars().next().is_some_and(|m| m.eq_ignore_ascii_case(&c)))
                });
                if let Some(index) = found {
                    if self.dialogs.menu.sub.is_some() {
                        self.dialogs.menu.sub = Some(index);
                    } else {
                        self.dialogs.menu.item = index;
                    }
                    self.menu_choose();
                }
            }
            _ => {}
        }
    }

    /// Enter on an item: opens its submenu, or runs it and closes the menu.
    fn menu_choose(&mut self) {
        let items = self.dialogs.menu.items();
        let command = match self.dialogs.menu.sub {
            Some(sub) => self.dialogs.menu.sub_items().get(sub).copied(),
            None => {
                let command = items.get(self.dialogs.menu.item).copied();
                if command.is_some_and(|c| !c.group.is_empty()) {
                    self.dialogs.menu.sub = Some(0);
                    self.dialogs.menu.skip(1);
                    return;
                }
                command
            }
        };
        let Some(command) = command else { return };
        if command.action == Action::Separator || !self.command_state(command).enabled {
            return;
        }
        self.dialogs.menu.open = None;
        self.dialogs.menu.sub = None;
        self.run(command.id);
    }

    /// A click: on a title it opens or closes the menu, on an item it runs
    /// it, and outside it closes the menu. It gives true when it used the
    /// click.
    pub fn menu_click(&mut self, column: u16, row: u16) -> bool {
        let inside = |r: Rect| column >= r.x && column < r.x + r.width && row >= r.y && row < r.y + r.height;
        if let Some(index) = self.dialogs.menu.titles.iter().position(|r| inside(*r)) {
            if self.dialogs.menu.open == Some(index) {
                self.dialogs.menu.open = None;
            } else {
                let _ = self.dialogs.menu.open_bar(index);
            }
            return true;
        }
        if !self.dialogs.menu.is_open() {
            return false;
        }
        if self.dialogs.menu.sub.is_some() && inside(self.dialogs.menu.sub_list) {
            let index = (row - self.dialogs.menu.sub_list.y) as usize + self.dialogs.menu.sub_top;
            if index < self.dialogs.menu.sub_items().len() {
                self.dialogs.menu.sub = Some(index);
                self.menu_choose();
            }
            return true;
        }
        if inside(self.dialogs.menu.list) {
            let index = (row - self.dialogs.menu.list.y) as usize + self.dialogs.menu.list_top;
            if index < self.dialogs.menu.items().len() {
                self.dialogs.menu.item = index;
                self.dialogs.menu.sub = None;
                self.menu_choose();
            }
            return true;
        }
        self.dialogs.menu.open = None;
        self.dialogs.menu.sub = None;
        true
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
        let open = app.dialogs.menu.open == Some(index);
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
    let project = app.shared.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let right = format!("{project} ");
    let w = width(&right) as u16;
    if !theme.ws.windowed && x + w + 2 < area.x + area.width {
        frame.render_widget(Paragraph::new(Span::styled(right, theme.ws.bar.patch(theme.faint))), Rect { x: area.x + area.width - w, y: area.y, width: w, height: 1 });
    }
    app.dialogs.menu.titles = titles;
}

// piton: Workstation.actionBar
/// The first row of a list of `count` rows in `visible` rows, so that the
/// focus shows. The list moves only when the focus leaves the rows.
fn scroll_to(top: usize, focus: Option<usize>, visible: usize, count: usize) -> usize {
    let visible = visible.max(1);
    let mut top = top.min(count.saturating_sub(visible));
    if let Some(focus) = focus {
        if focus < top {
            top = focus;
        } else if focus >= top + visible {
            top = focus + 1 - visible;
        }
    }
    top
}

/// The lines of a menu: each item with its check, its title, its mnemonic,
/// its key and its submenu mark. A list taller than the screen scrolls from
/// `top`. It gives the area of the items and the first item that shows.
#[allow(clippy::too_many_arguments)]
fn draw_list(frame: &mut Frame, x: u16, y: u16, items: &[&'static Command], focus: Option<usize>, top: usize, in_sub: bool, app: &App) -> (Rect, usize) {
    let theme = &app.look.theme;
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
    let top = scroll_to(top, focus, content.height as usize, items.len());
    for (index, command) in items.iter().enumerate().skip(top) {
        let row = content.y + (index - top) as u16;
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
    (content, top)
}

/// Draws the open menu and its submenu over the screen.
pub fn draw_open(frame: &mut Frame, app: &mut App) {
    let Some(open) = app.dialogs.menu.open else {
        app.dialogs.menu.list = Rect::default();
        app.dialogs.menu.sub_list = Rect::default();
        return;
    };
    let Some(title) = app.dialogs.menu.titles.get(open).copied() else {
        // The title of the menu no longer fits: the menu closes.
        app.dialogs.menu.open = None;
        return;
    };
    let items = app.dialogs.menu.items();
    // While the submenu has the focus, the list stays where it was, with
    // its open group in view.
    let focus = if app.dialogs.menu.sub.is_none() { Some(app.dialogs.menu.item) } else { None };
    let (list, top) = draw_list(frame, title.x, title.y + 1, &items, focus, app.dialogs.menu.list_top, false, app);
    app.dialogs.menu.list = list;
    app.dialogs.menu.list_top = top;
    if app.dialogs.menu.sub.is_some() {
        // The open group keeps a quiet mark while its submenu has the focus.
        let row = list.y + app.dialogs.menu.item.saturating_sub(top) as u16;
        let sub_items = app.dialogs.menu.sub_items();
        let (content, sub_top) = draw_list(frame, list.x + list.width, row.saturating_sub(1), &sub_items, app.dialogs.menu.sub, app.dialogs.menu.sub_top, true, app);
        app.dialogs.menu.sub_list = content;
        app.dialogs.menu.sub_top = sub_top;
    } else {
        app.dialogs.menu.sub_list = Rect::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(shown: usize) -> MenuState {
        MenuState { titles: vec![Rect::default(); shown], ..Default::default() }
    }

    // piton: Workstation.actionBar
    #[test]
    fn only_the_menus_of_the_bar_open() {
        let mut menu = bar(2);
        assert!(!menu.open_bar(5));
        assert!(!menu.is_open());
        assert!(menu.open_bar(1));
        menu.turn(1);
        assert_eq!(menu.open, Some(0));
        menu.turn(-1);
        assert_eq!(menu.open, Some(1));
        // Without a bar, no menu opens.
        assert!(!bar(0).open_bar(0));
    }

    // piton: Workstation.actionBar
    #[test]
    fn a_long_menu_scrolls_with_its_focus() {
        assert_eq!(scroll_to(0, Some(3), 5, 20), 0);
        assert_eq!(scroll_to(0, Some(7), 5, 20), 3);
        assert_eq!(scroll_to(3, Some(5), 5, 20), 3);
        assert_eq!(scroll_to(3, Some(1), 5, 20), 1);
        assert_eq!(scroll_to(10, None, 5, 8), 3);
        assert_eq!(scroll_to(0, Some(19), 0, 20), 19);
    }
}
