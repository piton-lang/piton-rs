//! The screen: the menu bar, the conversation, the queue, the composer or
//! the question, and the status line. Views open over it on demand.

use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use super::entries::Context;
use super::text::{self, truncate, width};
use super::theme::Theme;
use super::transcript::Body;
use super::{overlay, widgets, App, Areas, Focus};
use piton_chat_core::permissions::{Action, Mode};

// piton: Workstation.layout
pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    if area.width < 20 || area.height < 8 {
        // Without the bar no menu has a place, so none opens.
        app.dialogs.menu.titles.clear();
        app.dialogs.menu.open = None;
        return;
    }
    let theme = app.shown_theme();
    widgets::fill(frame, area, theme.ws.screen);

    // The menu bar, the conversation and the composer, and the status line.
    let bar = Rect { height: 1, ..area };
    let status_row = Rect { y: area.y + area.height - 1, height: 1, ..area };
    let body = Rect { y: area.y + 1, height: area.height - 2, ..area };
    app.layout.areas.keys.clear();
    // piton: Workstation.layout
    // A windowed theme puts the session in a framed window.
    let session = if theme.ws.windowed && body.width >= 30 && body.height >= 8 {
        let project = app.shared.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        widgets::window(frame, body, &project, &theme)
    } else {
        body
    };
    draw_session(frame, app, session, &theme);
    super::menu::draw_bar(frame, bar, app);
    draw_status(frame, app, status_row, &theme);
    // A step of a view, such as a diff, replaces the view for a moment.
    if app.dialogs.overlay.is_none() && app.sheet_open() {
        super::sheet::draw(frame, app, body);
    }
    if let Some(overlay) = &mut app.dialogs.overlay {
        overlay::draw(frame, overlay, &theme);
    }
    super::menu::draw_open(frame, app);
}

/// The conversation, the queue and the composer, in one column.
fn draw_session(frame: &mut Frame, app: &mut App, area: Rect, theme: &Theme) {
    // The lower part: the question, the search, or the composer.
    let lower = lower_lines(app, theme, area.width as usize, area.height as usize);
    // The question fits itself to this height, so its actions stay visible.
    let lower_height = (lower.height as u16).min(area.height.saturating_sub(3));
    let lower_area = Rect { y: area.y + area.height - lower_height, height: lower_height, ..area };
    let queued = app.shared.queued();
    let queue_height = if app.question.pending.is_some() { 0 } else { queued.len().min(3) as u16 + u16::from(queued.len() > 3) };
    let queue_height = queue_height.min(area.height.saturating_sub(lower_height + 3));
    let queue_area = Rect { y: lower_area.y - queue_height, height: queue_height, ..area };
    // One blank row parts the conversation from the composer.
    // A blank row under the menu bar and one above the composer give the
    // conversation room.
    let transcript_area = Rect { x: area.x + 2, y: area.y + 1, width: area.width.saturating_sub(3), height: (queue_area.y - area.y).saturating_sub(2) };

    draw_transcript(frame, app, transcript_area, theme);
    draw_empty_hint(frame, app, transcript_area, theme);
    draw_queue(frame, &queued, Rect { x: area.x + 2, width: area.width.saturating_sub(3), ..queue_area }, theme);
    widgets::fill(frame, lower_area, theme.ws.surface);
    frame.render_widget(Paragraph::new(lower.lines).style(theme.ws.surface), lower_area);
    app.layout.areas.composer = lower_area;
    if let Some((x, y)) = lower.cursor {
        if app.dialogs.overlay.is_none() && !app.dialogs.menu.is_open() && app.layout.focus == Focus::Composer {
            frame.set_cursor_position(Position { x: lower_area.x + x as u16, y: lower_area.y + y as u16 });
        }
    }
    if app.layout.focus == Focus::Composer && app.dialogs.overlay.is_none() && app.question.pending.is_none() && app.transcript.search.is_none() {
        draw_completion(frame, app, lower_area, theme);
    }
}

/// The empty conversation shows one short hint, and nothing more.
fn draw_empty_hint(frame: &mut Frame, app: &App, area: Rect, theme: &Theme) {
    let started = app.transcript.entries.iter().any(|e| matches!(e.body, Body::User { .. } | Body::Assistant { .. } | Body::Tools(_)));
    if started || area.height < 4 || !app.composer.is_empty() {
        return;
    }
    let row = area.y + area.height * 2 / 5;
    if app.transcript.total() > (row - area.y) as usize {
        return;
    }
    let hint = "Type a message to start · F10 or Alt-N opens the menu";
    let hint = truncate(hint, area.width as usize, theme.glyphs.ellipsis);
    let x = area.x + (area.width.saturating_sub(width(&hint) as u16)) / 2;
    frame.render_widget(Paragraph::new(Span::styled(hint.clone(), theme.faint)), Rect { x, y: row, width: width(&hint) as u16, height: 1 });
}

fn draw_transcript(frame: &mut Frame, app: &mut App, area: Rect, theme: &Theme) {
    // One column at the right stays free, so that text never touches a
    // panel or the edge.
    let width_ = (area.width as usize).saturating_sub(1).max(10);
    let ctx = Context { theme, width: width_, appearance: app.look.appearance.clone() };
    app.transcript.layout(&ctx);
    let height = area.height as usize;
    app.layout.page = height.max(1);
    let top = app.transcript.top(height);
    app.layout.areas = Areas { transcript: area, top, ..std::mem::take(&mut app.layout.areas) };
    let current = app.transcript.current_match();
    let matches: std::collections::BTreeSet<usize> =
        app.transcript.search.as_ref().map(|s| s.matches.iter().map(|(e, l)| app.transcript.offset(*e) + l).collect()).unwrap_or_default();
    let drag = app.layout.drag.map(|d| if d.from <= d.to { (d.from, d.to) } else { (d.to, d.from) });
    for row in 0..height {
        let absolute = top + row;
        let Some((entry, at)) = app.transcript.locate(absolute) else { break };
        let mut line = app.transcript.lines(entry)[at].clone();
        if app.layout.selected == Some(entry) {
            line = text::pad(line, width_, theme.selection);
            line = Line::from(line.spans.into_iter().map(|s| Span::styled(s.content, s.style.patch(theme.selection))).collect::<Vec<_>>());
        }
        if Some(absolute) == current {
            line = Line::from(line.spans.into_iter().map(|s| Span::styled(s.content, s.style.patch(theme.search_current))).collect::<Vec<_>>());
        } else if matches.contains(&absolute) {
            line = Line::from(line.spans.into_iter().map(|s| Span::styled(s.content, s.style.patch(theme.search))).collect::<Vec<_>>());
        }
        if let Some((from, to)) = drag {
            if absolute >= from.0 && absolute <= to.0 {
                let start = if absolute == from.0 { from.1 } else { 0 };
                let end = if absolute == to.0 { to.1 + 1 } else { usize::MAX };
                line = highlight_columns(line, start, end, theme.selection);
            }
        }
        frame.render_widget(Paragraph::new(line), Rect { y: area.y + row as u16, height: 1, ..area });
    }
    // A mark for the lines below the view.
    let (below, new) = app.transcript.below(height);
    if below > 0 {
        let text = if new > 0 { format!(" {} {} ", theme.glyphs.down, text::plural(new, "new line")) } else { format!(" {} {} below ", theme.glyphs.down, below) };
        let w = width(&text) as u16;
        if w + 2 < area.width {
            let rect = Rect { x: area.x + area.width - w - 2, y: area.y + area.height - 1, width: w, height: 1 };
            let style = if new > 0 { theme.accent.add_modifier(Modifier::REVERSED) } else { theme.faint.add_modifier(Modifier::REVERSED) };
            frame.render_widget(Clear, rect);
            frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
        }
    }
}

/// Gives a style to the columns from `start` to `end` of a line.
pub fn highlight_columns(line: Line<'static>, start: usize, end: usize, style: Style) -> Line<'static> {
    let mut out = Vec::new();
    let mut column = 0;
    for span in line.spans {
        let mut inside = String::new();
        let mut outside = String::new();
        let mut parts: Vec<(String, bool)> = Vec::new();
        // Columns count graphemes, as the wrap of the lines does.
        for g in unicode_segmentation::UnicodeSegmentation::graphemes(span.content.as_ref(), true) {
            let w = width(g);
            let selected = column >= start && column < end;
            if selected {
                if !outside.is_empty() {
                    parts.push((std::mem::take(&mut outside), false));
                }
                inside.push_str(g);
            } else {
                if !inside.is_empty() {
                    parts.push((std::mem::take(&mut inside), true));
                }
                outside.push_str(g);
            }
            column += w;
        }
        if !inside.is_empty() {
            parts.push((inside, true));
        }
        if !outside.is_empty() {
            parts.push((outside, false));
        }
        for (text, selected) in parts {
            out.push(Span::styled(text, if selected { span.style.patch(style) } else { span.style }));
        }
    }
    Line::from(out)
}

fn draw_queue(frame: &mut Frame, queued: &[String], area: Rect, theme: &Theme) {
    if area.height == 0 {
        return;
    }
    let width_ = area.width as usize;
    for (index, message) in queued.iter().take(3).enumerate() {
        let first = message.lines().next().unwrap_or("");
        let more = if message.lines().count() > 1 { format!(" {}", theme.glyphs.ellipsis) } else { String::new() };
        let line = Line::from(vec![
            Span::styled(format!("{} queued ", theme.glyphs.pending), theme.faint),
            Span::styled(truncate(&format!("{first}{more}"), width_.saturating_sub(10), theme.glyphs.ellipsis), theme.dim),
        ]);
        frame.render_widget(Paragraph::new(line), Rect { y: area.y + index as u16, height: 1, ..area });
    }
    if queued.len() > 3 {
        let line = Line::styled(format!("  and {} more · Session > Activity shows them", queued.len() - 3), theme.faint);
        frame.render_widget(Paragraph::new(line), Rect { y: area.y + 3, height: 1, ..area });
    }
}

pub struct Lower {
    pub lines: Vec<Line<'static>>,
    pub height: usize,
    pub cursor: Option<(usize, usize)>,
}

/// One labelled action of the question: the key, then its words.
fn action(letter: &str, word: &str, theme: &Theme) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!("[{letter}]"), theme.ws.surface.patch(theme.accent).add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {word}   "), theme.ws.surface),
    ]
}

// piton: Workstation.question
/// The permission question: the decision and its target, the consequence,
/// and a few labelled actions. No action is the default.
/// A small screen loses the rare actions first, then the consequence and the
/// target. The line of the actions always shows.
fn question_lines(app: &App, action_: &Action, reason: Option<&String>, theme: &Theme, width_: usize, room: usize) -> Lower {
    let (decision, target, consequence) = match action_ {
        Action::Run { command } => ("Run this command?", command.clone(), "It runs as you, in the project. Commands are not sandboxed."),
        Action::Read { path, sensitive: true, .. } => ("Read a sensitive file?", path.clone(), "Its text goes to the model."),
        Action::Read { path, .. } => ("Read a file outside the project?", path.clone(), "Its text goes to the model."),
        Action::Edit { paths, outside: true, .. } => ("Edit outside the project?", paths.join(", "), "The files change on disk."),
        Action::Edit { paths, .. } => ("Edit these files?", paths.join(", "), "The files change on disk."),
        Action::Web { kind, target } => ("Use the web?", format!("{kind}: {target}"), "The request goes to a web service."),
        other => ("Allow this action?", other.describe(), "The harness records your answer."),
    };
    let header = Line::from(vec![
        Span::styled(format!(" {} ", theme.glyphs.bar), theme.ws.surface.patch(theme.warning)),
        Span::styled(decision, theme.ws.surface.add_modifier(Modifier::BOLD)),
        Span::styled("  waiting for you", theme.ws.surface.patch(theme.warning)),
    ]);
    let mut target_lines = text::wrap(vec![Span::styled(target, theme.ws.surface.patch(theme.ws.bright).add_modifier(Modifier::BOLD))], width_.saturating_sub(4), vec![Span::raw("   ")], vec![Span::raw("   ")]);
    target_lines.truncate(5);
    let consequence_lines: Vec<Line<'static>> =
        text::wrap(vec![Span::styled(consequence.to_string(), theme.ws.surface.patch(theme.dim))], width_.saturating_sub(4), vec![Span::raw("   ")], vec![Span::raw("   ")]).into_iter().take(2).collect();
    let saved = action_.saved_rule();
    let mut keys = vec![Span::raw("   ")];
    keys.extend(action("y", "Allow once", theme));
    keys.extend(action("s", "Allow for this session", theme));
    keys.extend(action("n", "Deny", theme));
    // The rarer actions and the reason of auto mode are on their own line.
    let mut more: Vec<String> = Vec::new();
    if let Some((_, entry)) = saved {
        let what = match action_ {
            Action::Run { .. } => format!("`{entry}` commands"),
            Action::Read { .. } | Action::Edit { .. } => format!("reads and edits in {entry}"),
            Action::Web { kind: "fetch", .. } => format!("pages of {entry}"),
            _ => format!("each {entry}"),
        };
        more.push(format!("p always allow {what}"));
    }
    let modes = app.question.offered_modes(&app.shared.snapshot.mode);
    if modes.contains(&Mode::Auto) {
        more.push("a switch to auto mode".into());
    }
    if modes.contains(&Mode::Full) {
        more.push("f switch to full mode".into());
    }
    let mut extra = String::new();
    if !more.is_empty() {
        extra = format!("also: {}", more.join(" · "));
    }
    if let Some(reason) = reason {
        if !extra.is_empty() {
            extra.push_str("  ·  ");
        }
        extra.push_str(&format!("auto mode asks because: {reason}"));
    }
    let mut extra_lines = Vec::new();
    if !extra.is_empty() {
        extra_lines.extend(text::wrap(vec![Span::styled(extra, theme.ws.surface.patch(theme.faint))], width_.saturating_sub(4), vec![Span::raw("   ")], vec![Span::raw("   ")]).into_iter().take(3));
    }
    let lines = fit_question(header, target_lines, consequence_lines, Line::from(keys), extra_lines, room);
    let height = lines.len();
    Lower { lines, height, cursor: None }
}

/// The prompt mark of the composer, with a space at each side.
fn prompt(theme: &Theme) -> String {
    format!(" {} ", theme.ws.frame.prompt)
}

/// The width of the text of the composer in an area of `total` columns.
/// The drawing and the keys Up and Down use the same rows.
pub fn composer_width(total: usize, theme: &Theme) -> usize {
    total.saturating_sub(width(&prompt(theme)) + 1).max(4)
}

// piton: Workstation.question
/// The parts of the question in a height. The rare actions go first, then
/// the consequence, the target and the decision. The actions always stay.
fn fit_question(header: Line<'static>, mut target: Vec<Line<'static>>, mut consequence: Vec<Line<'static>>, keys: Line<'static>, mut extra: Vec<Line<'static>>, room: usize) -> Vec<Line<'static>> {
    let mut header = Some(header);
    loop {
        let count = usize::from(header.is_some()) + target.len() + consequence.len() + 1 + extra.len();
        if count <= room.max(1) {
            break;
        }
        // One line of the target stays longer than the decision.
        let dropped = extra.pop().is_some() || consequence.pop().is_some() || (target.len() > 1 && target.pop().is_some()) || header.take().is_some() || target.pop().is_some();
        if !dropped {
            break;
        }
    }
    let mut lines: Vec<Line<'static>> = header.into_iter().collect();
    lines.extend(target);
    lines.extend(consequence);
    lines.push(keys);
    lines.extend(extra);
    lines
}

// piton: Workstation.commandArea
fn lower_lines(app: &App, theme: &Theme, width_: usize, screen: usize) -> Lower {
    // The question takes the place of the composer.
    if let Some((action_, reason, _)) = &app.question.pending {
        return question_lines(app, action_, reason.as_ref(), theme, width_, screen.saturating_sub(3));
    }
    let focused = app.layout.focus == Focus::Composer && app.dialogs.overlay.is_none() && !app.dialogs.menu.is_open() && !app.sheet_open();
    // The search takes the place of the composer.
    if let Some(search) = &app.transcript.search {
        let count = if search.query.is_empty() {
            String::new()
        } else if search.matches.is_empty() {
            "no match".into()
        } else {
            format!("{} of {}", search.current + 1, search.matches.len())
        };
        let left = vec![Span::styled(" Find › ", theme.ws.surface.patch(theme.accent).add_modifier(Modifier::BOLD)), Span::styled(search.query.clone(), theme.ws.surface)];
        let cursor = width(" Find › ") + width(&search.query);
        let right = format!("{count}   Enter next · Esc close ");
        let line = Line::from(vec![left, vec![Span::raw(" ".repeat(width_.saturating_sub(cursor + width(&right)).max(1))), Span::styled(right, theme.ws.surface.patch(theme.faint))]].concat());
        return Lower { lines: vec![line], height: 1, cursor: Some((cursor, 0)) };
    }
    // The composer, after its prompt mark. The mark is bold with the focus.
    let prompt = prompt(theme);
    let prefix = width(&prompt);
    let inner = composer_width(width_, theme);
    let rows = app.composer.rows(inner);
    let max_rows = (screen / 3).max(3);
    let (cursor_row, cursor_col) = app.composer.cursor_position(inner);
    let visible = rows.len().clamp(1, max_rows);
    let first = if cursor_row >= visible { cursor_row + 1 - visible } else { 0 };
    let text = app.composer.text();
    let selection = app.composer.selection();
    let tokens = app.composer.tokens();
    let marker_style = if focused { theme.ws.surface.patch(theme.accent).add_modifier(Modifier::BOLD) } else { theme.ws.surface.patch(theme.faint) };
    let mut lines = Vec::new();
    if text.is_empty() {
        let placeholder = if app.turn.busy.is_some() { "Write a message for the agent; it waits for the next step" } else { "Ask, or type / for commands" };
        let placeholder = truncate(placeholder, inner, theme.glyphs.ellipsis);
        lines.push(Line::from(vec![Span::styled(prompt.clone(), marker_style), Span::styled(placeholder, theme.ws.surface.patch(theme.faint))]));
        return Lower { lines, height: 1, cursor: Some((prefix, 0)) };
    }
    for (index, row) in rows.iter().enumerate().skip(first).take(visible) {
        let marker = if index == 0 { prompt.clone() } else { " ".repeat(prefix) };
        let mut spans = vec![Span::styled(marker, marker_style)];
        // The row in pieces: selected text, paste tokens and plain text.
        let mut at = row.start;
        let mut piece = String::new();
        let mut piece_style = theme.ws.surface;
        while at < row.end {
            let c = text[at..].chars().next().unwrap();
            let selected = selection.is_some_and(|(a, b)| at >= a && at < b);
            let token = tokens.iter().any(|(a, b)| at >= *a && at < *b);
            let style = if selected {
                theme.selection
            } else if token {
                theme.ws.surface.patch(theme.accent)
            } else {
                theme.ws.surface
            };
            if style != piece_style && !piece.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut piece), piece_style));
            }
            piece_style = style;
            if c != '\n' {
                piece.push(c);
            }
            at += c.len_utf8();
        }
        if !piece.is_empty() {
            spans.push(Span::styled(piece, piece_style));
        }
        lines.push(Line::from(spans));
    }
    let height = lines.len();
    Lower { lines, height, cursor: Some((prefix + cursor_col, cursor_row - first)) }
}

fn draw_completion(frame: &mut Frame, app: &App, composer: Rect, theme: &Theme) {
    let items = &app.completion.items;
    if items.is_empty() {
        return;
    }
    let height = items.len().min(8) as u16;
    if composer.y < height {
        return;
    }
    let label_width = items.iter().map(|i| width(&i.label)).max().unwrap_or(0).min(40);
    let total = (composer.width as usize).min(96);
    // The list ends on the blank row above the text of the composer.
    let rect = Rect { x: composer.x, y: composer.y + 1 - height, width: total as u16, height };
    widgets::fill(frame, rect, theme.ws.raised);
    let selected = app.completion.selected.min(items.len() - 1);
    let first = if selected >= height as usize { selected + 1 - height as usize } else { 0 };
    for (row, (index, item)) in items.iter().enumerate().skip(first).take(height as usize).enumerate() {
        let mark = match item.kind {
            super::complete::Kind::Declaration => "◆ ",
            super::complete::Kind::Directory => "▸ ",
            _ => "  ",
        };
        let mark = if theme.glyphs.ok == "+" { "  " } else { mark };
        let mut spans = vec![
            Span::styled(format!(" {mark}"), theme.specification),
            Span::styled(format!("{:<w$}", truncate(&item.label, label_width, theme.glyphs.ellipsis), w = label_width), if item.kind == super::complete::Kind::Declaration { theme.specification } else { Style::default() }),
        ];
        if !item.detail.is_empty() {
            let room = total.saturating_sub(label_width + 6);
            spans.push(Span::styled(format!("  {}", truncate(&item.detail.replace('\n', " "), room, theme.glyphs.ellipsis)), theme.faint));
        }
        let line = text::pad(Line::from(spans), total, Style::default());
        let style = if index == selected { theme.selection } else { theme.panel };
        frame.render_widget(Paragraph::new(line).style(style), Rect { y: rect.y + row as u16, height: 1, ..rect });
    }
}

// piton: Workstation.status
fn draw_status(frame: &mut Frame, app: &App, area: Rect, theme: &Theme) {
    if !theme.ws.windowed {
        let line = status_line(app, theme, area.width as usize);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }
    widgets::fill(frame, area, theme.ws.bar);
    let legend = legend(app, theme, area.width < 150);
    let used: usize = legend.iter().map(|s| width(&s.content)).sum();
    let rest = status_line(app, theme, (area.width as usize).saturating_sub(used));
    let mut spans = legend;
    spans.extend(on_bar(rest, theme).spans);
    frame.render_widget(Paragraph::new(Line::from(spans)).style(theme.ws.bar), area);
}

/// The legend of keys at the left of a windowed status line.
fn legend(app: &App, theme: &Theme, narrow: bool) -> Vec<Span<'static>> {
    let keys: &[(&str, &str)] = if app.question.pending.is_some() {
        &[]
    } else if app.turn.busy.is_some() {
        &[("Esc", "Stop")]
    } else if narrow {
        &[("F2", "Help"), ("F10", "Menu")]
    } else {
        &[("F2", "Help"), ("F5", "Build"), ("F7", "Test"), ("Alt-X", "Commands"), ("F10", "Menu")]
    };
    let mut spans = Vec::new();
    for (key, word) in keys {
        spans.push(Span::styled(format!(" {key}"), theme.ws.bar_key.add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(format!(" {word} "), theme.ws.bar));
    }
    if !spans.is_empty() {
        spans.push(Span::styled(theme.glyphs.quote, theme.ws.bar));
    }
    spans
}

/// The status line in the colours of the bar. Warnings and errors take
/// the mnemonic colour, and the other text takes the text of the bar.
fn on_bar(line: Line<'static>, theme: &Theme) -> Line<'static> {
    let loud = [theme.warning.fg, theme.error.fg];
    let spans = line
        .spans
        .into_iter()
        .map(|span| {
            let base = if span.style.fg.is_some() && loud.contains(&span.style.fg) { theme.ws.bar_key } else { theme.ws.bar };
            let style = base.add_modifier(span.style.add_modifier);
            Span::styled(span.content, style)
        })
        .collect::<Vec<_>>();
    Line::from(spans)
}

impl App {
    /// The state of the turn that runs, in one word, from the context of
    /// the harness.
    pub fn work_state(&self) -> (std::borrow::Cow<'static, str>, Style) {
        let theme = &self.look.theme;
        if self.turn.busy.as_ref().is_some_and(|b| b.cancel.is_cancelled()) {
            return ("Stopping".into(), theme.warning);
        }
        // piton: TopicResearch.interface
        if self.turn.phase.starts_with("researching ") {
            return (text::truncate(&sentence(&self.turn.phase), 48, "…").into(), theme.ws.author);
        }
        let (state, style) = match self.turn.phase.as_str() {
            "implementation" | "correcting findings" => ("Implementing", theme.ws.implementer),
            "verification" => ("Checking", theme.ws.implementer),
            "review" => ("Reviewing", theme.ws.reviewer),
            "understanding the request" => ("Understanding", theme.ws.author),
            "checking the specification against the brief" => ("Checking", theme.ws.author),
            "strategy comparison" => ("Comparing strategies", theme.ws.author),
            _ if self.importing() => ("Importing", theme.ws.author),
            _ if self.shared.ctx.piton.is_some() => ("Authoring", theme.ws.author),
            _ => ("Working", theme.accent),
        };
        (state.into(), style)
    }
}

/// The status line. While a turn runs it leads with the state, the action
/// and the time. The facts of the session are always at the right. A narrow
/// line drops the less important values first.
fn status_line(app: &App, theme: &Theme, width_: usize) -> Line<'static> {
    let mut left: Vec<Span<'static>> = vec![Span::raw(" ")];
    // Each value at the right with its priority: a lower one goes first.
    let mut right: Vec<(u8, Vec<Span<'static>>)> = Vec::new();
    // piton: ChatTesting.running
    if let Some(tests) = app.screens.tests.status() {
        right.push((9, vec![Span::styled(tests, theme.accent)]));
    }
    // piton: CodebaseImport.interface
    if app.importing() {
        if let Some(state) = app.shared.ctx.import.peek() {
            let name = state.current().map(|a| a.title.clone()).unwrap_or_else(|| if state.next().is_some() || state.areas.is_empty() { "survey".into() } else { "review".into() });
            right.push((9, vec![Span::styled(format!("import {}/{} · {name}", state.count(piton_chat_core::import::state::AreaState::Adopted), state.scope()), theme.accent)]));
        }
    }
    match (&app.turn.busy, &app.question.pending) {
        (_, Some(_)) => {
            let waited = app.question.since.map(|t| format!(" · {}", text::since(t))).unwrap_or_default();
            left.push(Span::styled(format!("{} Waiting for you{waited}", theme.glyphs.bar), theme.warning.add_modifier(Modifier::BOLD)));
            left.push(Span::styled("  answer the question above", theme.dim));
            right.push((9, vec![Span::styled("y allow · n deny", theme.dim)]));
        }
        (Some(busy), None) => {
            let (state, style) = app.work_state();
            left.push(Span::styled(format!("{} ", text::spinner(theme, busy.since)), theme.accent));
            left.push(Span::styled(state, style.add_modifier(Modifier::BOLD)));
            left.push(Span::styled(" · ", theme.faint));
            left.push(Span::raw(sentence(&busy.phase)));
            left.push(Span::styled(format!(" · {}", text::since(busy.since)), theme.dim));
            // The legend of a window names the key already.
            if !theme.ws.windowed {
                right.push((8, vec![Span::styled("Esc stops", theme.dim)]));
            }
        }
        (None, None) => {
            if let Some((word, style)) = &app.turn.last_end {
                left.push(Span::styled(word.clone(), style.add_modifier(Modifier::BOLD)));
            }
        }
    }
    if !app.layout.mouse {
        right.push((0, vec![Span::styled("terminal has the mouse", theme.faint)]));
    }
    right.extend(facts(app, theme));
    let left = text::truncate_line(Line::from(left), width_.saturating_sub(2), theme.glyphs.ellipsis).spans;
    let left_width: usize = left.iter().map(|s| width(&s.content)).sum();
    let measure = |items: &[(u8, Vec<Span<'static>>)]| items.iter().map(|(_, spans)| spans.iter().map(|s| width(&s.content)).sum::<usize>() + 3).sum::<usize>();
    while !right.is_empty() && left_width + measure(&right) + 2 > width_ {
        let lowest = right.iter().enumerate().min_by_key(|(_, (p, _))| *p).map(|(i, _)| i).unwrap();
        right.remove(lowest);
    }
    let mut spans = left;
    let mut tail = Vec::new();
    for (index, (_, items)) in right.into_iter().enumerate() {
        if index > 0 {
            tail.push(Span::styled(" · ", theme.faint));
        }
        tail.extend(items);
    }
    tail.push(Span::raw(" "));
    let tail_width: usize = tail.iter().map(|s| width(&s.content)).sum();
    let used: usize = spans.iter().map(|s| width(&s.content)).sum();
    if used + tail_width < width_ {
        spans.push(Span::raw(" ".repeat(width_ - used - tail_width)));
        spans.extend(tail);
    }
    text::truncate_line(Line::from(spans), width_, theme.glyphs.ellipsis)
}

/// The values that the status line always ends with, each with its priority.
// piton: ChatLimits.workstation
/// True when the context is more than the warning share of the window.
fn context_full(tokens: u64, window: u64) -> bool {
    window > 0 && tokens * 100 > window * piton_chat_core::limits::WORKSTATION_CONTEXT_WARNING_PERCENT
}

// piton: Workstation.status
fn facts(app: &App, theme: &Theme) -> Vec<(u8, Vec<Span<'static>>)> {
    let s = &app.shared.snapshot;
    let totals = app.shared.ledger.totals();
    let short = |n: u64| text::tokens(n).replace(".0", "");
    let window = if s.window > 0 { format!("/{}", short(s.window)) } else { String::new() };
    let full = context_full(s.tokens, s.window);
    let cost = if totals.unknown_cost == 0 {
        format!("${:.2}", totals.known_cost)
    } else if totals.unknown_cost < totals.requests {
        format!("≥${:.2}", totals.known_cost)
    } else {
        "price unknown".into()
    };
    let used = totals.input + totals.cache_read + totals.cache_write + totals.output;
    let mut out = vec![
        (9, vec![Span::styled(s.model.clone(), theme.status)]),
        (6, vec![Span::styled(format!("context ~{}{window}", short(s.tokens)), if full { theme.warning } else { theme.dim })]),
        (5, vec![Span::styled(format!("{}{} tokens", if totals.estimated > 0 { "~" } else { "" }, short(used)), theme.dim)]),
        (7, vec![Span::styled(cost, theme.dim)]),
        if s.mode == "full" { (8, vec![Span::styled("full access", theme.warning)]) } else { (4, vec![Span::styled(s.mode.clone(), theme.dim)]) },
    ];
    // piton: SpecificationOnlyMode.interface
    if s.spec_only {
        out.push((10, vec![Span::styled("Spec writing", theme.accent)]));
    }
    out
}

/// The phase of a turn as a sentence: its first letter in upper case.
fn sentence(phase: &str) -> String {
    let mut chars = phase.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_context_warns_only_when_more_than_the_share_is_full() {
        assert!(!super::context_full(80, 100));
        assert!(super::context_full(81, 100));
        assert!(!super::context_full(500, 0));
    }

    use super::*;

    // piton: Workstation.commandArea
    /// The keys Up and Down and the drawing wrap the composer at the same
    /// width, also with the long ASCII prompt mark.
    #[test]
    fn the_composer_width_leaves_room_for_the_prompt_mark() {
        let mut ascii = Theme::plain();
        ascii.ws.frame.prompt = "===>".into();
        let mut unicode = Theme::plain();
        unicode.ws.frame.prompt = "›".into();
        assert_eq!(composer_width(40, &unicode), 40 - 3 - 1);
        assert_eq!(composer_width(40, &ascii), 40 - 6 - 1);
        assert_eq!(composer_width(5, &ascii), 4);
    }

    // piton: Chat.interface.conversation
    /// A drag never splits a grapheme, such as an emoji of several characters.
    #[test]
    fn a_drag_selects_whole_graphemes() {
        let style = Style::default().add_modifier(Modifier::REVERSED);
        let line = highlight_columns(Line::raw("x\u{1f469}\u{200d}\u{1f4bb}yz"), 1, 2, style);
        let selected: String = line.spans.iter().filter(|s| s.style == style).map(|s| s.content.as_ref()).collect();
        assert_eq!(selected, "\u{1f469}\u{200d}\u{1f4bb}");
        let text = "x\u{1f469}\u{200d}\u{1f4bb}yz";
        let at = super::super::transcript::column_index(text, 1 + width("\u{1f469}\u{200d}\u{1f4bb}"));
        assert_eq!(&text[at..], "yz");
    }

    // piton: Workstation.question
    #[test]
    fn a_small_screen_keeps_the_actions_of_the_question() {
        let line = |t: &str| Line::raw(t.to_string());
        let fit = |room| {
            let lines = fit_question(line("Run?"), vec![line("t1"), line("t2")], vec![line("c1")], line("[y] [s] [n]"), vec![line("also")], room);
            lines.iter().map(text::plain).collect::<Vec<_>>()
        };
        assert_eq!(fit(10), ["Run?", "t1", "t2", "c1", "[y] [s] [n]", "also"]);
        assert_eq!(fit(4), ["Run?", "t1", "t2", "[y] [s] [n]"]);
        assert_eq!(fit(2), ["t1", "[y] [s] [n]"]);
        assert_eq!(fit(0), ["[y] [s] [n]"]);
    }
}
