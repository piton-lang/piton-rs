//! Text helpers: display widths, truncation, word wrap with styles, and
//! times. Widths count terminal cells of grapheme clusters, so wide
//! characters and combined characters take their real space.

use std::time::Instant;

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use super::theme::Theme;

pub use piton_chat_core::text::{truncate, width};

pub fn line_width(line: &Line) -> usize {
    line.spans.iter().map(|s| width(&s.content)).sum()
}

/// The text of a line without styles.
pub fn plain(line: &Line) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

// piton: Chat.interface.composer
/// Makes text safe for the screen. A tab becomes spaces to the next stop of
/// four columns. A carriage return before a line break goes. The other
/// control characters go too, but a line break stays.
pub fn clean(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(|c| c.is_control() && c != '\n') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut column = 0;
    for g in text.graphemes(true) {
        match g {
            "\n" | "\r\n" => {
                out.push('\n');
                column = 0;
            }
            "\t" => {
                let spaces = 4 - column % 4;
                out.push_str(&" ".repeat(spaces));
                column += spaces;
            }
            _ => {
                let kept: String = g.chars().filter(|c| !c.is_control()).collect();
                column += width(&kept);
                out.push_str(&kept);
            }
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Cuts a line of spans to a width.
pub fn truncate_line(line: Line<'static>, max: usize, ellipsis: &str) -> Line<'static> {
    if line_width(&line) <= max {
        return line;
    }
    let room = max.saturating_sub(width(ellipsis));
    let mut spans = Vec::new();
    let mut used = 0;
    let mut last = Style::default();
    for span in line.spans {
        last = span.style;
        let w = width(&span.content);
        if used + w <= room {
            used += w;
            spans.push(span);
            continue;
        }
        let mut part = String::new();
        for g in span.content.graphemes(true) {
            let gw = width(g);
            if used + gw > room {
                break;
            }
            used += gw;
            part.push_str(g);
        }
        spans.push(Span::styled(part, span.style));
        break;
    }
    spans.push(Span::styled(ellipsis.to_string(), last));
    Line { spans, style: line.style, alignment: line.alignment }
}

/// Pads a line with spaces of a style to a width.
pub fn pad(mut line: Line<'static>, to: usize, style: Style) -> Line<'static> {
    let w = line_width(&line);
    if w < to {
        line.spans.push(Span::styled(" ".repeat(to - w), style));
    }
    line
}

/// Word wrap of styled text. Each output line starts with `first` or
/// `rest`. A word that is wider than the line breaks at graphemes. Line
/// breaks in the text start new lines.
pub fn wrap(spans: Vec<Span<'static>>, width_: usize, first: Vec<Span<'static>>, rest: Vec<Span<'static>>) -> Vec<Line<'static>> {
    let first_w: usize = first.iter().map(|s| width(&s.content)).sum();
    let rest_w: usize = rest.iter().map(|s| width(&s.content)).sum();
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut current: Vec<Span<'static>> = first.clone();
    let mut used = first_w;
    let mut limit = width_.max(first_w + 1);
    // A pending space goes out only before the next word on the same line.
    let mut space: Option<Style> = None;
    let new_line = |lines: &mut Vec<Line<'static>>, current: &mut Vec<Span<'static>>, used: &mut usize, limit: &mut usize| {
        lines.push(Line::from(std::mem::take(current)));
        *current = rest.clone();
        *used = rest_w;
        *limit = width_.max(rest_w + 1);
    };
    for span in spans {
        let style = span.style;
        // A control character has no width on the screen.
        let content = clean(&span.content);
        for (index, segment) in content.split('\n').enumerate() {
            if index > 0 {
                new_line(&mut lines, &mut current, &mut used, &mut limit);
                space = None;
            }
            for token in split_words(segment) {
                if token.chars().all(char::is_whitespace) {
                    if used > if lines.is_empty() { first_w } else { rest_w } {
                        space = Some(style);
                    }
                    continue;
                }
                let w = width(token);
                let gap = usize::from(space.is_some());
                if used + gap + w > limit && used > if lines.is_empty() { first_w } else { rest_w } {
                    new_line(&mut lines, &mut current, &mut used, &mut limit);
                    space = None;
                }
                if let Some(space_style) = space.take() {
                    push(&mut current, " ", space_style);
                    used += 1;
                }
                if used + w <= limit {
                    push(&mut current, token, style);
                    used += w;
                    continue;
                }
                // A long word breaks at graphemes.
                for g in token.graphemes(true) {
                    let gw = width(g);
                    if used + gw > limit && used > rest_w.min(first_w) {
                        new_line(&mut lines, &mut current, &mut used, &mut limit);
                    }
                    push(&mut current, g, style);
                    used += gw;
                }
            }
        }
    }
    lines.push(Line::from(current));
    lines
}

fn push(spans: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if let Some(last) = spans.last_mut() {
        if last.style == style {
            last.content.to_mut().push_str(text);
            return;
        }
    }
    spans.push(Span::styled(text.to_string(), style));
}

/// Splits text into words and runs of white space.
fn split_words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_space: Option<bool> = None;
    for (index, c) in text.char_indices() {
        let space = c.is_whitespace();
        if in_space.is_some_and(|s| s != space) {
            out.push(&text[start..index]);
            start = index;
        }
        in_space = Some(space);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// Wraps lines that are wider than the width, with an indent for the
/// continuation.
pub fn rewrap(lines: Vec<Line<'static>>, width_: usize, indent: usize) -> Vec<Line<'static>> {
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        if line_width(&line) <= width_ {
            out.push(line);
        } else {
            out.extend(wrap(line.spans, width_, Vec::new(), vec![Span::raw(" ".repeat(indent))]));
        }
    }
    out
}

pub fn spinner(theme: &Theme, since: Instant) -> &'static str {
    let frames = theme.glyphs.spinner;
    frames[(since.elapsed().as_millis() / 90) as usize % frames.len()]
}

/// A short form of a time: 850ms, 4.2s, 1m 12s, 2h 3m.
pub fn duration(ms: u64) -> String {
    match ms {
        0..=999 => format!("{ms}ms"),
        1000..=9_999 => format!("{:.1}s", ms as f64 / 1000.0),
        10_000..=59_999 => format!("{}s", ms / 1000),
        60_000..=3_599_999 => format!("{}m {}s", ms / 60_000, ms % 60_000 / 1000),
        _ => format!("{}h {}m", ms / 3_600_000, ms % 3_600_000 / 60_000),
    }
}

pub fn since(start: Instant) -> String {
    duration(start.elapsed().as_millis() as u64)
}

/// Seconds of an elapsed time, for the overlays.
pub fn seconds(start: Instant) -> String {
    format!("{}s", start.elapsed().as_secs())
}

pub fn tokens(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=99_999 => format!("{:.1}k", n as f64 / 1000.0),
        100_000..=999_999 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

pub fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else if word.ends_with('s') || word.ends_with("ch") {
        format!("{n} {word}es")
    } else if let Some(stem) = word.strip_suffix('y') {
        format!("{n} {stem}ies")
    } else {
        format!("{n} {word}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: &[Line]) -> Vec<String> {
        lines.iter().map(plain).collect()
    }

    #[test]
    fn wraps_words_with_prefixes_and_wide_characters() {
        let lines = wrap(vec![Span::raw("alpha beta gamma delta")], 12, vec![Span::raw("- ")], vec![Span::raw("  ")]);
        assert_eq!(texts(&lines), ["- alpha beta", "  gamma", "  delta"]);
        let lines = wrap(vec![Span::raw("日本語のテキスト")], 6, vec![], vec![]);
        assert!(lines.iter().all(|l| line_width(l) <= 6), "{:?}", texts(&lines));
        let lines = wrap(vec![Span::raw("a\nb")], 10, vec![], vec![]);
        assert_eq!(texts(&lines), ["a", "b"]);
    }

    #[test]
    fn breaks_long_words_and_truncates() {
        let lines = wrap(vec![Span::raw("abcdefghij")], 4, vec![], vec![]);
        assert_eq!(texts(&lines), ["abcd", "efgh", "ij"]);
        assert_eq!(truncate("hello world", 8, "…"), "hello w…");
        assert_eq!(width(&truncate("日本語日本語", 5, "…")), 5);
    }

    // piton: Chat.interface.composer
    #[test]
    fn clean_expands_tabs_and_drops_control_characters() {
        assert_eq!(clean("plain\ntext"), "plain\ntext");
        assert_eq!(clean("a\tb\n\tc"), "a   b\n    c");
        assert_eq!(clean("ab\r\ncd\re\u{1b}[31mf\u{9b}g\u{7f}"), "ab\ncde[31mfg");
        let lines = wrap(vec![Span::raw("x\ty\u{7}z")], 20, vec![], vec![]);
        // Prose keeps one space for a run of white space.
        assert_eq!(texts(&lines), ["x yz"]);
    }
}
