//! Markdown to styled, wrapped terminal lines.
//!
//! The renderer wraps the text itself, so that list items, quotations and
//! tables keep their indentation, and tables fit the width. Incomplete
//! Markdown, such as an open code fence while an answer streams, renders
//! as far as it goes.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use super::highlight;
use super::text::{line_width, pad, width, wrap};
use super::theme::Theme;

struct ListState {
    next: Option<u64>,
}

enum Container {
    Quote,
    Item { marker: String, first: bool },
}

struct Table {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Vec<Span<'static>>>>,
    header_rows: usize,
}

struct Renderer<'t> {
    theme: &'t Theme,
    width: usize,
    out: Vec<Line<'static>>,
    inline: Vec<Span<'static>>,
    styles: Vec<Style>,
    containers: Vec<Container>,
    lists: Vec<ListState>,
    heading: Option<HeadingLevel>,
    code: Option<(String, String)>,
    link: Option<String>,
    link_text: String,
    table: Option<Table>,
    cell: Option<Vec<Span<'static>>>,
    blank_before: bool,
}

impl<'t> Renderer<'t> {
    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    fn push_style(&mut self, f: impl FnOnce(Style) -> Style) {
        let style = f(self.style());
        self.styles.push(style);
    }

    /// The prefixes of the first line and of the rest, from the containers.
    fn prefixes(&mut self) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
        let mut first = Vec::new();
        let mut rest = Vec::new();
        let quote = self.theme.glyphs.quote;
        for container in self.containers.iter_mut() {
            match container {
                Container::Quote => {
                    first.push(Span::styled(format!("{quote} "), self.theme.faint));
                    rest.push(Span::styled(format!("{quote} "), self.theme.faint));
                }
                Container::Item { marker, first: is_first } => {
                    let w = width(marker);
                    if *is_first {
                        first.push(Span::styled(marker.clone(), self.theme.dim));
                        *is_first = false;
                    } else {
                        first.push(Span::raw(" ".repeat(w)));
                    }
                    rest.push(Span::raw(" ".repeat(w)));
                }
            }
        }
        (first, rest)
    }

    fn blank(&mut self) {
        if self.blank_before && !self.out.is_empty() {
            let (_, rest) = self.prefixes_peek();
            self.out.push(Line::from(rest));
        }
        self.blank_before = false;
    }

    /// The continuation prefix without consuming the first-line markers.
    fn prefixes_peek(&self) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
        let mut rest = Vec::new();
        let quote = self.theme.glyphs.quote;
        for container in &self.containers {
            match container {
                Container::Quote => rest.push(Span::styled(quote.to_string(), self.theme.faint)),
                Container::Item { .. } => {}
            }
        }
        (Vec::new(), rest)
    }

    fn flush(&mut self) {
        if self.inline.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.inline);
        let (first, rest) = self.prefixes();
        let lines = wrap(spans, self.width, first, rest);
        self.out.extend(lines);
    }

    fn text(&mut self, text: &str) {
        if let Some(cell) = &mut self.cell {
            cell.push(Span::styled(text.to_string(), self.styles.last().copied().unwrap_or_default()));
            return;
        }
        if let Some((_, code)) = &mut self.code {
            code.push_str(text);
            return;
        }
        if self.link.is_some() {
            self.link_text.push_str(text);
        }
        let style = self.style();
        self.inline.push(Span::styled(text.to_string(), style));
    }

    fn code_block(&mut self, lang: &str, code: &str) {
        let (first, rest) = self.prefixes();
        let indent_w: usize = rest.iter().map(|s| width(&s.content)).sum();
        let inner = self.width.saturating_sub(indent_w).max(10);
        let block_style = self.theme.code_block;
        let code = code.strip_suffix('\n').unwrap_or(code);
        let coloured = highlight::code(code, lang, self.theme);
        let raw: Vec<Vec<Span<'static>>> = match coloured {
            Some(lines) => lines,
            None => code.split('\n').map(|l| vec![Span::styled(l.replace('\t', "    "), self.theme.code)]).collect(),
        };
        let shaded = block_style.bg.is_some();
        let gutter = if shaded { 1 } else { 2 };
        if !lang.is_empty() {
            let mut label = first.clone();
            label.push(Span::styled(format!("{}{}", " ".repeat(gutter), lang), self.theme.faint));
            self.out.push(Line::from(label));
        }
        for (index, spans) in raw.into_iter().enumerate() {
            let prefix = if index == 0 && lang.is_empty() { first.clone() } else { rest.clone() };
            let mut lead = prefix.clone();
            if shaded {
                lead.push(Span::styled(" ", block_style));
            } else {
                lead.push(Span::styled(format!("{} ", self.theme.glyphs.gutter), self.theme.faint));
            }
            let spans: Vec<Span<'static>> = spans.into_iter().map(|s| Span::styled(s.content.replace('\t', "    "), block_style.patch(s.style))).collect();
            let mut cont = rest.clone();
            if shaded {
                cont.push(Span::styled(" ", block_style));
            } else {
                cont.push(Span::styled(format!("{} ", self.theme.glyphs.gutter), self.theme.faint));
            }
            for line in hard_wrap(spans, inner.saturating_sub(gutter), lead, cont) {
                self.out.push(if shaded { pad(line, self.width, block_style) } else { line });
            }
        }
    }

    fn table(&mut self, table: Table) {
        let (first, rest) = self.prefixes();
        let indent: usize = rest.iter().map(|s| width(&s.content)).sum();
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let gap = 2;
        let available = self.width.saturating_sub(indent + gap * (columns - 1)).max(columns * 3);
        let mut widths: Vec<usize> = (0..columns)
            .map(|c| table.rows.iter().filter_map(|r| r.get(c)).map(|cell| cell.iter().map(|s| width(&s.content)).sum::<usize>()).max().unwrap_or(1).max(1))
            .collect();
        while widths.iter().sum::<usize>() > available {
            let (index, widest) = widths.iter().copied().enumerate().max_by_key(|(_, w)| *w).unwrap();
            if widest <= 3 {
                break;
            }
            widths[index] = widest - 1;
        }
        for (row_index, row) in table.rows.iter().enumerate() {
            let header = row_index < table.header_rows;
            let cells: Vec<Vec<Line<'static>>> = (0..columns)
                .map(|c| {
                    let spans: Vec<Span<'static>> = row.get(c).cloned().unwrap_or_default();
                    let spans = if header { spans.into_iter().map(|s| Span::styled(s.content, s.style.add_modifier(Modifier::BOLD))).collect() } else { spans };
                    wrap(spans, widths[c], Vec::new(), Vec::new())
                })
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1);
            for line_index in 0..height {
                let mut spans = if row_index == 0 && line_index == 0 { first.clone() } else { rest.clone() };
                for (c, cell) in cells.iter().enumerate() {
                    let line = cell.get(line_index).cloned().unwrap_or_default();
                    let w = line_width(&line);
                    let room = widths[c].saturating_sub(w);
                    let (left, right) = match table.alignments.get(c) {
                        Some(Alignment::Right) => (room, 0),
                        Some(Alignment::Center) => (room / 2, room - room / 2),
                        _ => (0, room),
                    };
                    spans.push(Span::raw(" ".repeat(left)));
                    spans.extend(line.spans);
                    if c + 1 < columns {
                        spans.push(Span::raw(" ".repeat(right + gap)));
                    }
                }
                self.out.push(Line::from(spans));
            }
            if header && row_index + 1 == table.header_rows {
                let mut spans = rest.clone();
                let total = widths.iter().sum::<usize>() + gap * (columns - 1);
                spans.push(Span::styled(self.theme.glyphs.rule.repeat(total), self.theme.faint));
                self.out.push(Line::from(spans));
            }
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => self.blank(),
                Tag::Heading { level, .. } => {
                    if !self.out.is_empty() {
                        self.blank_before = true;
                    }
                    self.blank();
                    self.heading = Some(level);
                    let accent = self.theme.accent;
                    self.push_style(|s| match level {
                        HeadingLevel::H1 => s.patch(accent).add_modifier(Modifier::BOLD),
                        HeadingLevel::H2 => s.add_modifier(Modifier::BOLD),
                        _ => s.add_modifier(Modifier::BOLD | Modifier::ITALIC),
                    });
                }
                Tag::BlockQuote(_) => {
                    self.blank();
                    self.containers.push(Container::Quote);
                    let quote = self.theme.quote;
                    self.push_style(|s| s.patch(quote));
                }
                Tag::CodeBlock(kind) => {
                    self.blank();
                    let lang = match kind {
                        CodeBlockKind::Fenced(lang) => lang.split([' ', ',']).next().unwrap_or("").to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    self.code = Some((lang, String::new()));
                }
                Tag::List(start) => {
                    if self.lists.is_empty() {
                        self.blank();
                    } else {
                        self.flush();
                    }
                    self.lists.push(ListState { next: start });
                }
                Tag::Item => {
                    self.flush();
                    let bullet = self.theme.glyphs.bullet;
                    let marker = match self.lists.last_mut() {
                        Some(ListState { next: Some(n) }) => {
                            let m = format!("{n}. ");
                            *n += 1;
                            m
                        }
                        _ => format!("{bullet} "),
                    };
                    self.containers.push(Container::Item { marker, first: true });
                }
                Tag::Emphasis => self.push_style(|s| s.add_modifier(Modifier::ITALIC)),
                Tag::Strong => self.push_style(|s| s.add_modifier(Modifier::BOLD)),
                Tag::Strikethrough => self.push_style(|s| s.add_modifier(Modifier::CROSSED_OUT)),
                Tag::Link { dest_url, .. } => {
                    self.link = Some(dest_url.to_string());
                    self.link_text.clear();
                    let link = self.theme.link;
                    self.push_style(|s| s.patch(link));
                }
                Tag::Image { dest_url, .. } => {
                    self.link = Some(dest_url.to_string());
                    self.link_text.clear();
                    let dim = self.theme.dim;
                    self.push_style(|s| s.patch(dim));
                    self.text("[image: ");
                }
                Tag::Table(alignments) => {
                    self.blank();
                    self.table = Some(Table { alignments, rows: Vec::new(), header_rows: 0 });
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some(table) = &mut self.table {
                        table.rows.push(Vec::new());
                    }
                }
                Tag::TableCell => self.cell = Some(Vec::new()),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    self.flush();
                    self.blank_before = true;
                }
                TagEnd::Heading(_) => {
                    self.flush();
                    self.styles.pop();
                    self.heading = None;
                    self.blank_before = true;
                }
                TagEnd::BlockQuote(_) => {
                    self.flush();
                    self.containers.pop();
                    self.styles.pop();
                    self.blank_before = true;
                }
                TagEnd::CodeBlock => {
                    if let Some((lang, code)) = self.code.take() {
                        self.code_block(&lang, &code);
                    }
                    self.blank_before = true;
                }
                TagEnd::List(_) => {
                    self.flush();
                    self.lists.pop();
                    self.blank_before = self.lists.is_empty();
                }
                TagEnd::Item => {
                    self.flush();
                    self.containers.pop();
                    self.blank_before = false;
                }
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                    self.styles.pop();
                }
                TagEnd::Link | TagEnd::Image => {
                    self.styles.pop();
                    if matches!(tag, TagEnd::Image) {
                        self.text("]");
                    }
                    if let Some(url) = self.link.take() {
                        let shown = self.link_text.trim();
                        if !url.is_empty() && shown != url && !url.starts_with('#') {
                            let faint = self.theme.faint;
                            self.inline.push(Span::styled(format!(" ({url})"), faint));
                        }
                    }
                }
                TagEnd::TableHead => {
                    if let Some(table) = &mut self.table {
                        table.header_rows = table.rows.len();
                    }
                }
                TagEnd::TableCell => {
                    if let (Some(cell), Some(table)) = (self.cell.take(), &mut self.table) {
                        if let Some(row) = table.rows.last_mut() {
                            row.push(cell);
                        }
                    }
                }
                TagEnd::Table => {
                    if let Some(table) = self.table.take() {
                        self.table(table);
                    }
                    self.blank_before = true;
                }
                _ => {}
            },
            Event::Text(text) => self.text(&text),
            Event::Code(code) => {
                if let Some(cell) = &mut self.cell {
                    cell.push(Span::styled(code.to_string(), self.theme.code));
                } else {
                    if self.link.is_some() {
                        self.link_text.push_str(&code);
                    }
                    let style = self.style().patch(self.theme.code);
                    self.inline.push(Span::styled(code.to_string(), style));
                }
            }
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.text("\n"),
            Event::Rule => {
                self.blank();
                let (first, _) = self.prefixes();
                let used: usize = first.iter().map(|s| width(&s.content)).sum();
                let mut spans = first;
                spans.push(Span::styled(self.theme.glyphs.rule.repeat(self.width.saturating_sub(used).min(72)), self.theme.faint));
                self.out.push(Line::from(spans));
                self.blank_before = true;
            }
            Event::TaskListMarker(done) => {
                let mark = if done { "[x] " } else { "[ ] " };
                let dim = self.theme.dim;
                self.inline.push(Span::styled(mark, dim));
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let dim = self.theme.dim;
                for (index, line) in html.lines().enumerate() {
                    if index > 0 {
                        self.inline.push(Span::raw("\n"));
                    }
                    self.inline.push(Span::styled(line.to_string(), dim));
                }
            }
            Event::FootnoteReference(name) => self.text(&format!("[{name}]")),
            _ => {}
        }
    }
}

/// Breaks lines of code at the width, by graphemes, without word wrap.
fn hard_wrap(spans: Vec<Span<'static>>, width_: usize, first: Vec<Span<'static>>, rest: Vec<Span<'static>>) -> Vec<Line<'static>> {
    let width_ = width_.max(4);
    let mut lines = Vec::new();
    let mut current = first;
    let mut used = 0;
    for span in spans {
        let mut part = String::new();
        for g in span.content.graphemes(true) {
            let w = width(g);
            if used + w > width_ {
                if !part.is_empty() {
                    current.push(Span::styled(std::mem::take(&mut part), span.style));
                }
                lines.push(Line::from(std::mem::replace(&mut current, rest.clone())));
                used = 0;
            }
            part.push_str(g);
            used += w;
        }
        if !part.is_empty() {
            current.push(Span::styled(part, span.style));
        }
    }
    lines.push(Line::from(current));
    lines
}

/// Renders Markdown to lines that fit the width.
pub fn render(text: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut renderer = Renderer {
        theme,
        width: width.max(10),
        out: Vec::new(),
        inline: Vec::new(),
        styles: Vec::new(),
        containers: Vec::new(),
        lists: Vec::new(),
        heading: None,
        code: None,
        link: None,
        link_text: String::new(),
        table: None,
        cell: None,
        blank_before: false,
    };
    for event in Parser::new_ext(text, options) {
        renderer.event(event);
    }
    // An open code fence or table at the end of streamed text.
    if let Some((lang, code)) = renderer.code.take() {
        renderer.code_block(&lang, &code);
    }
    if let Some(table) = renderer.table.take() {
        renderer.table(table);
    }
    renderer.flush();
    renderer.out
}

/// The byte index after the last complete block: a blank line outside a
/// code fence. Text before it renders the same when more text follows.
pub fn stable_prefix(text: &str) -> usize {
    let mut fence: Option<String> = None;
    let mut boundary = 0;
    let mut offset = 0;
    let mut previous_blank = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let complete = line.ends_with('\n');
        if !complete {
            break;
        }
        let marker: String = trimmed.chars().take_while(|c| *c == '`' || *c == '~').collect();
        if marker.len() >= 3 {
            match &fence {
                Some(open) if marker.starts_with(open.as_str()) && trimmed.trim() == marker => fence = None,
                None => fence = Some(marker),
                _ => {}
            }
        }
        offset += line.len();
        let blank = trimmed.trim().is_empty();
        // A blank line ends a block, but not inside a fence, and not
        // when the next line could continue a list item.
        if blank && fence.is_none() && !previous_blank {
            boundary = offset;
        }
        previous_blank = blank;
    }
    boundary
}

/// Lines of a code block with the language, for diffs and views.
pub fn code_lines(lang: &str, code: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    render(&format!("```{lang}\n{code}\n```\n"), width, theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::text::plain;

    fn texts(text: &str, width: usize) -> Vec<String> {
        render(text, width, &Theme::plain()).iter().map(plain).collect()
    }

    #[test]
    fn lists_wrap_with_their_indent() {
        let lines = texts("- one two three four five\n- six\n  1. seven\n", 14);
        assert_eq!(lines[0], "• one two");
        assert_eq!(lines[1], "  three four");
        assert!(lines.iter().any(|l| l.trim_start().starts_with("1. seven")), "{lines:?}");
    }

    #[test]
    fn tables_fit_the_width() {
        let lines = texts("| a | b |\n|---|--:|\n| long cell text here | 1 |\n", 20);
        assert!(lines.iter().all(|l| width(l) <= 20), "{lines:?}");
        assert!(lines[1].contains('─'));
    }

    #[test]
    fn open_fence_and_stable_prefix() {
        let lines = texts("text\n\n```rust\nfn x() {", 40);
        assert!(lines.iter().any(|l| l.contains("fn x() {")), "{lines:?}");
        let streamed = "para one\n\n```\na\n\nb\n```\n\npara two";
        let cut = stable_prefix(streamed);
        assert_eq!(&streamed[..cut], "para one\n\n```\na\n\nb\n```\n\n");
    }

    #[test]
    fn links_show_their_target() {
        let lines = texts("see [docs](https://example.com) and <https://x.io>", 80);
        assert_eq!(lines[0], "see docs (https://example.com) and https://x.io");
    }
}
