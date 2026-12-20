//! The components of the workstation: surfaces, rules, pane titles, frames,
//! shadows, key rows and tab rows.
//!
//! piton: Workstation.grammar
//!
//! Each component draws with the roles of the theme, so every screen has
//! the same look.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::text::{self, width};
use super::Theme;

/// Fills an area with a style: every cell gets a space and the style.
pub fn fill(frame: &mut Frame, area: Rect, style: Style) {
    let buffer = frame.buffer_mut();
    let area = area.intersection(buffer.area);
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buffer.cell_mut((x, y)) {
                cell.reset();
                cell.set_symbol(" ");
                cell.set_style(style);
            }
        }
    }
}

/// Writes a line at a position with a base style under it. The line is cut
/// at the width.
pub fn put(frame: &mut Frame, x: u16, y: u16, width_: u16, line: Line<'static>, base: Style) {
    let area = Rect { x, y, width: width_, height: 1 };
    let line = text::truncate_line(line, width_ as usize, "…");
    frame.render_widget(Paragraph::new(line).style(base), area);
}

/// A horizontal rule.
pub fn rule(frame: &mut Frame, area: Rect, theme: &Theme) {
    let line = theme.ws.frame.horizontal.repeat(area.width as usize);
    frame.render_widget(Paragraph::new(Span::styled(line, theme.ws.border)), Rect { height: 1, ..area });
}

/// A vertical rule.
pub fn vrule(frame: &mut Frame, x: u16, y: u16, height: u16, theme: &Theme) {
    for row in y..y + height {
        frame.render_widget(Paragraph::new(Span::styled(theme.ws.frame.vertical.clone(), theme.ws.border)), Rect { x, y: row, width: 1, height: 1 });
    }
}

/// The title row of a pane: the title at the left, in the highlight when
/// the pane has the focus, and a note at the right.
pub fn pane_title(frame: &mut Frame, area: Rect, title: &str, focused: bool, right: Vec<Span<'static>>, theme: &Theme) {
    let row = Rect { height: 1, ..area };
    fill(frame, row, theme.ws.surface);
    let title_style = if focused { theme.ws.highlight.add_modifier(Modifier::BOLD) } else { theme.ws.surface.patch(theme.heading) };
    let left = vec![Span::styled(format!(" {} ", title.to_uppercase()), title_style)];
    let line = spread(left, right, area.width as usize);
    frame.render_widget(Paragraph::new(line).style(theme.ws.surface), row);
}

/// A line with spans at the left and spans at the right, with space between.
pub fn spread(left: Vec<Span<'static>>, right: Vec<Span<'static>>, width_: usize) -> Line<'static> {
    let used: usize = left.iter().chain(right.iter()).map(|s| width(&s.content)).sum();
    let mut spans = left;
    if used < width_ {
        spans.push(Span::raw(" ".repeat(width_ - used)));
        spans.extend(right);
    }
    text::truncate_line(Line::from(spans), width_, "…")
}

/// A raised frame with a title in its top border. It returns the area
/// inside the border.
pub fn frame_box(frame: &mut Frame, area: Rect, title: &str, theme: &Theme) -> Rect {
    shadow(frame, area, theme);
    frame_flat(frame, area, title, theme)
}

/// A frame as [`frame_box`] draws it, without a shadow, for a view that
/// fills the area under the menu bar.
pub fn frame_flat(frame: &mut Frame, area: Rect, title: &str, theme: &Theme) -> Rect {
    fill(frame, area, theme.ws.raised);
    let f = &theme.ws.frame;
    let inner_width = area.width.saturating_sub(2) as usize;
    let border = theme.ws.raised.patch(theme.ws.border);
    let mut top = vec![Span::styled(f.top_left.clone(), border)];
    if title.is_empty() {
        top.push(Span::styled(f.horizontal.repeat(inner_width), border));
    } else {
        let label = format!(" {title} ");
        let label = text::truncate(&label, inner_width.saturating_sub(2), "…");
        let rest = inner_width.saturating_sub(width(&label) + 1);
        top.push(Span::styled(f.horizontal.clone(), border));
        top.push(Span::styled(label, theme.ws.raised.patch(theme.heading)));
        top.push(Span::styled(f.horizontal.repeat(rest), border));
    }
    top.push(Span::styled(f.top_right.clone(), border));
    frame.render_widget(Paragraph::new(Line::from(top)), Rect { height: 1, ..area });
    for y in area.y + 1..area.y + area.height.saturating_sub(1) {
        frame.render_widget(Paragraph::new(Span::styled(f.vertical.clone(), border)), Rect { x: area.x, y, width: 1, height: 1 });
        frame.render_widget(Paragraph::new(Span::styled(f.vertical.clone(), border)), Rect { x: area.x + area.width - 1, y, width: 1, height: 1 });
    }
    let bottom = format!("{}{}{}", f.bottom_left, f.horizontal.repeat(inner_width), f.bottom_right);
    frame.render_widget(Paragraph::new(Span::styled(bottom, border)), Rect { y: area.y + area.height - 1, height: 1, ..area });
    Rect { x: area.x + 1, y: area.y + 1, width: area.width.saturating_sub(2), height: area.height.saturating_sub(2) }
}

/// The window of a windowed theme: the double frame on the background of
/// the screen, with the title in the centre of the top edge. It returns
/// the area inside the frame.
pub fn window(frame: &mut Frame, area: Rect, title: &str, theme: &Theme) -> Rect {
    fill(frame, area, theme.ws.screen);
    let f = &theme.ws.frame;
    let inner_width = area.width.saturating_sub(2) as usize;
    let border = theme.ws.screen.patch(theme.ws.border);
    let label = if title.is_empty() { String::new() } else { text::truncate(&format!(" {title} "), inner_width.saturating_sub(2), "…") };
    let before = inner_width.saturating_sub(width(&label)) / 2;
    let after = inner_width.saturating_sub(width(&label) + before);
    let top = Line::from(vec![
        Span::styled(format!("{}{}", f.top_left, f.horizontal.repeat(before)), border),
        Span::styled(label, theme.ws.screen.patch(theme.ws.bright).add_modifier(Modifier::BOLD)),
        Span::styled(format!("{}{}", f.horizontal.repeat(after), f.top_right), border),
    ]);
    frame.render_widget(Paragraph::new(top), Rect { height: 1, ..area });
    for y in area.y + 1..area.y + area.height.saturating_sub(1) {
        frame.render_widget(Paragraph::new(Span::styled(f.vertical.clone(), border)), Rect { x: area.x, y, width: 1, height: 1 });
        frame.render_widget(Paragraph::new(Span::styled(f.vertical.clone(), border)), Rect { x: area.x + area.width - 1, y, width: 1, height: 1 });
    }
    let bottom = format!("{}{}{}", f.bottom_left, f.horizontal.repeat(inner_width), f.bottom_right);
    frame.render_widget(Paragraph::new(Span::styled(bottom, border)), Rect { y: area.y + area.height - 1, height: 1, ..area });
    Rect { x: area.x + 1, y: area.y + 1, width: area.width.saturating_sub(2), height: area.height.saturating_sub(2) }
}

/// A separator row inside a frame: ├────┤.
pub fn frame_rule(frame: &mut Frame, outer: Rect, y: u16, theme: &Theme) {
    let f = &theme.ws.frame;
    let border = theme.ws.raised.patch(theme.ws.border);
    let line = format!("{}{}{}", f.tee_left, f.rule.repeat(outer.width.saturating_sub(2) as usize), f.tee_right);
    frame.render_widget(Paragraph::new(Span::styled(line, border)), Rect { x: outer.x, y, width: outer.width, height: 1 });
}

/// The shadow at the right and the bottom of a raised area, when the theme
/// has shadows. The text under it stays, in the colour of the shadow.
pub fn shadow(frame: &mut Frame, area: Rect, theme: &Theme) {
    let Some(style) = theme.ws.shadow else { return };
    let buffer: &mut Buffer = frame.buffer_mut();
    let bounds = buffer.area;
    let mut darken = |x: u16, y: u16| {
        if x < bounds.x + bounds.width && y < bounds.y + bounds.height {
            if let Some(cell) = buffer.cell_mut((x, y)) {
                cell.set_style(style);
            }
        }
    };
    for y in area.y + 1..=area.y + area.height {
        darken(area.x + area.width, y);
    }
    for x in area.x + 1..=area.x + area.width {
        darken(x, area.y + area.height);
    }
}

/// A row of keys: each key in the accent and its label after it. It gives
/// the area of each key, for the mouse.
pub fn key_row(frame: &mut Frame, area: Rect, keys: &[(&str, &str, &str)], theme: &Theme) -> Vec<(Rect, String)> {
    fill(frame, area, theme.ws.surface);
    let mut x = area.x + 1;
    let mut out = Vec::new();
    for (key, label, id) in keys {
        let text_ = format!("{key}={label}");
        let w = width(&text_) as u16;
        if x + w > area.x + area.width {
            break;
        }
        let line = Line::from(vec![Span::styled(key.to_string(), theme.ws.surface.patch(theme.accent).add_modifier(Modifier::BOLD)), Span::styled(format!("={label}"), theme.ws.surface.patch(theme.dim))]);
        frame.render_widget(Paragraph::new(line), Rect { x, y: area.y, width: w, height: 1 });
        out.push((Rect { x, y: area.y, width: w, height: 1 }, id.to_string()));
        x += w + 2;
    }
    out
}

/// A row of tabs: the selected tab is raised, the others are flat. It gives
/// the area of each tab.
pub fn tab_row(frame: &mut Frame, area: Rect, tabs: &[&str], selected: Option<usize>, focused: bool, theme: &Theme) -> Vec<Rect> {
    fill(frame, Rect { height: 1, ..area }, theme.ws.surface);
    let mut x = area.x;
    let mut out = Vec::new();
    for (index, tab) in tabs.iter().enumerate() {
        let label = format!(" {tab} ");
        let w = width(&label) as u16;
        if x + w > area.x + area.width {
            break;
        }
        let style = if Some(index) == selected {
            if focused {
                theme.ws.highlight.add_modifier(Modifier::BOLD)
            } else {
                theme.ws.raised.patch(theme.heading)
            }
        } else {
            theme.ws.surface.patch(theme.dim)
        };
        frame.render_widget(Paragraph::new(Span::styled(label, style)), Rect { x, y: area.y, width: w, height: 1 });
        out.push(Rect { x, y: area.y, width: w, height: 1 });
        x += w;
    }
    out
}

/// The rows of a form: each label at the same column, then its value.
pub fn form_line(label: &str, value: Vec<Span<'static>>, label_width: usize, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::styled(format!("{label:>label_width$} ", label_width = label_width), theme.dim)];
    spans.push(Span::styled(". ", theme.faint));
    spans.extend(value);
    Line::from(spans)
}
