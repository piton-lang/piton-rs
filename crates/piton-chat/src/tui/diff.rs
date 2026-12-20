//! Diffs: unified, or side by side when the width permits, with line
//! numbers and the syntax colours of the file.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::highlight;
use super::text::{pad, truncate_line, width};
use super::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Context,
    Added,
    Removed,
}

struct Row {
    kind: Kind,
    old: Option<usize>,
    new: Option<usize>,
    text: String,
}

enum Part {
    Hunk(String),
    Row(Row),
}

fn parse(diff: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let (mut old, mut new) = (0usize, 0usize);
    for line in diff.lines() {
        if line.starts_with("---") || line.starts_with("+++") || line.starts_with("diff ") || line.starts_with("index ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("@@") {
            // @@ -a,b +c,d @@ heading
            let numbers: Vec<usize> = rest
                .split_whitespace()
                .take(2)
                .filter_map(|n| n.trim_start_matches(['-', '+']).split(',').next().and_then(|v| v.parse().ok()))
                .collect();
            if numbers.len() == 2 {
                old = numbers[0];
                new = numbers[1];
            }
            let heading = rest.split("@@").nth(1).unwrap_or("").trim().to_string();
            parts.push(Part::Hunk(heading));
            continue;
        }
        let (kind, text) = match line.chars().next() {
            Some('+') => (Kind::Added, &line[1..]),
            Some('-') => (Kind::Removed, &line[1..]),
            Some(' ') => (Kind::Context, &line[1..]),
            Some('\\') => continue,
            _ => (Kind::Context, line),
        };
        let row = match kind {
            Kind::Context => {
                let r = Row { kind, old: Some(old), new: Some(new), text: text.to_string() };
                old += 1;
                new += 1;
                r
            }
            Kind::Added => {
                let r = Row { kind, old: None, new: Some(new), text: text.to_string() };
                new += 1;
                r
            }
            Kind::Removed => {
                let r = Row { kind, old: Some(old), new: None, text: text.to_string() };
                old += 1;
                r
            }
        };
        parts.push(Part::Row(row));
    }
    parts
}

fn content(text: &str, lang: &str, theme: &Theme) -> Vec<Span<'static>> {
    let text = text.replace('\t', "    ");
    match highlight::code(&text, lang, theme) {
        Some(mut lines) if !lines.is_empty() => lines.swap_remove(0),
        _ => vec![Span::raw(text)],
    }
}

fn with_bg(spans: Vec<Span<'static>>, style: Style) -> Vec<Span<'static>> {
    spans.into_iter().map(|s| Span::styled(s.content, style.patch(s.style))).collect()
}

/// The lines of a diff for a width. At most `limit` rows show; the rest
/// is counted.
pub fn render(diff: &str, path: &str, width_: usize, limit: usize, theme: &Theme) -> Vec<Line<'static>> {
    let parts = parse(diff);
    let lang = highlight::language_of(path);
    let numbers = parts.iter().filter_map(|p| if let Part::Row(r) = p { r.old.max(r.new) } else { None }).max().unwrap_or(1);
    let gutter = numbers.to_string().len().max(2);
    let side = width_ >= 150;
    let mut out = Vec::new();
    let mut shown = 0;
    let total = parts.iter().filter(|p| matches!(p, Part::Row(_))).count();
    let ellipsis = theme.glyphs.ellipsis;
    let hunk_line = |heading: &str| {
        let mut spans = vec![Span::styled(format!("{:>w$} ", "", w = gutter), theme.faint), Span::styled(theme.glyphs.ellipsis.to_string(), theme.faint)];
        if !heading.is_empty() {
            spans.push(Span::styled(format!(" {heading}"), theme.faint));
        }
        Line::from(spans)
    };
    if side {
        let half = (width_ - 1) / 2;
        let mut index = 0;
        let mut first_hunk = true;
        while index < parts.len() && shown < limit {
            match &parts[index] {
                Part::Hunk(heading) => {
                    if !first_hunk {
                        out.push(hunk_line(heading));
                    }
                    first_hunk = false;
                    index += 1;
                }
                Part::Row(row) if row.kind == Kind::Context => {
                    let left = cell(row.old, &row.text, Kind::Context, half, gutter, &lang, theme);
                    let right = cell(row.new, &row.text, Kind::Context, half, gutter, &lang, theme);
                    out.push(join(left, right));
                    shown += 1;
                    index += 1;
                }
                Part::Row(_) => {
                    // A run of removed rows and added rows pairs up.
                    let mut removed = Vec::new();
                    let mut added = Vec::new();
                    while let Some(Part::Row(row)) = parts.get(index) {
                        match row.kind {
                            Kind::Removed if added.is_empty() => removed.push(row),
                            Kind::Removed | Kind::Context => break,
                            Kind::Added => added.push(row),
                        }
                        index += 1;
                    }
                    for i in 0..removed.len().max(added.len()) {
                        let left = removed.get(i).map(|r| cell(r.old, &r.text, Kind::Removed, half, gutter, &lang, theme)).unwrap_or_else(|| Line::from(" ".repeat(half)));
                        let right = added.get(i).map(|r| cell(r.new, &r.text, Kind::Added, half, gutter, &lang, theme)).unwrap_or_default();
                        out.push(join(left, right));
                    }
                    // The count is of diff rows, so that the rest is right.
                    shown += removed.len() + added.len();
                }
            }
        }
    } else {
        let mut first_hunk = true;
        for part in &parts {
            if shown >= limit {
                break;
            }
            match part {
                Part::Hunk(heading) => {
                    if !first_hunk {
                        out.push(hunk_line(heading));
                    }
                    first_hunk = false;
                }
                Part::Row(row) => {
                    let number = match row.kind {
                        Kind::Removed => row.old,
                        _ => row.new,
                    };
                    out.push(cell(number, &row.text, row.kind, width_, gutter, &lang, theme));
                    shown += 1;
                }
            }
        }
    }
    if shown < total {
        out.push(Line::from(Span::styled(format!("{:>w$} {ellipsis} {} more lines", "", total - shown, w = gutter), theme.faint)));
    }
    out
}

fn cell(number: Option<usize>, text: &str, kind: Kind, width_: usize, gutter: usize, lang: &str, theme: &Theme) -> Line<'static> {
    let (sign, sign_style, bg) = match kind {
        Kind::Added => ("+", theme.added, theme.added_line),
        Kind::Removed => ("-", theme.removed, theme.removed_line),
        Kind::Context => (" ", theme.faint, Style::default()),
    };
    let number = number.map(|n| n.to_string()).unwrap_or_default();
    let mut spans = vec![Span::styled(format!("{number:>gutter$} "), theme.faint), Span::styled(sign.to_string(), bg.patch(sign_style)), Span::styled(" ", bg)];
    let body = content(text, lang, theme);
    let body = if kind == Kind::Context { body.into_iter().map(|s| Span::styled(s.content, s.style)).collect() } else { with_bg(body, bg) };
    spans.extend(body);
    let line = truncate_line(Line::from(spans), width_, theme.glyphs.ellipsis);
    if bg.bg.is_some() {
        pad(line, width_, bg)
    } else {
        line
    }
}

fn join(left: Line<'static>, right: Line<'static>) -> Line<'static> {
    let mut spans = left.spans;
    spans.push(Span::raw(" "));
    spans.extend(right.spans);
    Line::from(spans)
}

/// The counts of a diff, for headers: added and removed lines.
pub fn counts(diff: &str) -> (usize, usize) {
    let mut added = 0;
    let mut removed = 0;
    for line in diff.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            removed += 1;
        }
    }
    (added, removed)
}

/// The width of the widest line, for tests.
#[allow(dead_code)]
pub fn widest(lines: &[Line]) -> usize {
    lines.iter().map(|l| l.spans.iter().map(|s| width(&s.content)).sum::<usize>()).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::text::plain;

    const DIFF: &str = "--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,3 @@\n fn a() {}\n-fn b() {}\n+fn b(x: u8) {}\n fn c() {}\n";

    #[test]
    fn unified_and_side_by_side_fit() {
        let theme = Theme::plain();
        let lines = render(DIFF, "x.rs", 60, 100, &theme);
        let texts: Vec<String> = lines.iter().map(plain).collect();
        assert_eq!(texts.len(), 4);
        assert!(texts[1].contains("- fn b() {}") && texts[2].contains("+ fn b(x: u8) {}"), "{texts:?}");
        let side = render(DIFF, "x.rs", 160, 100, &theme);
        let side_texts: Vec<String> = side.iter().map(plain).collect();
        assert_eq!(side.len(), 3, "the changed pair shares a row: {side_texts:#?}");
        assert!(widest(&side) <= 160);
        assert_eq!(counts(DIFF), (1, 1));
    }
}
