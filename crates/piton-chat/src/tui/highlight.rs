//! Syntax colours for code, and the ANSI colours of command output.
//!
//! The syntax definitions load once, in the background at the start. A
//! code block that renders before they are ready has no colours, and the
//! next render has them.

use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, ThemeSet};
use syntect::parsing::{SyntaxDefinition, SyntaxSet};

use super::theme::Theme;

struct Engine {
    syntaxes: SyntaxSet,
    themes: ThemeSet,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

const PITON: &str = include_str!("../../../../editors/sublime/Piton.sublime-syntax");

fn load() -> Engine {
    let mut builder = SyntaxSet::load_defaults_newlines().into_builder();
    if let Ok(piton) = SyntaxDefinition::load_from_str(PITON, true, Some("Piton")) {
        builder.add(piton);
    }
    Engine { syntaxes: builder.build(), themes: ThemeSet::load_defaults() }
}

/// Loads the definitions on a thread of its own.
pub fn warm_up() {
    std::thread::spawn(|| {
        ENGINE.get_or_init(load);
    });
}

fn engine() -> Option<&'static Engine> {
    ENGINE.get()
}

/// The language of a fence tag or a file name.
fn syntax<'a>(engine: &'a Engine, lang: &str) -> Option<&'a syntect::parsing::SyntaxReference> {
    let lang = lang.trim().to_lowercase();
    let token = match lang.as_str() {
        "" => return None,
        "pi" | "piton" => return engine.syntaxes.find_syntax_by_name("Piton"),
        "ts" | "typescript" | "tsx" => "js",
        "shell" | "sh" | "zsh" | "console" | "bash" => "sh",
        "rs" | "rust" => "rs",
        "py" | "python" => "py",
        "yml" => "yaml",
        "jsonl" | "json5" => "json",
        "toml" => "toml",
        other => other,
    };
    engine
        .syntaxes
        .find_syntax_by_token(token)
        .or_else(|| engine.syntaxes.find_syntax_by_extension(token))
        .or_else(|| (token == "toml").then(|| engine.syntaxes.find_syntax_by_extension("ini")).flatten())
}

/// The language for a path, from its extension.
pub fn language_of(path: &str) -> String {
    path.rsplit('.').next().filter(|ext| !ext.contains('/')).unwrap_or("").to_string()
}

fn convert(color: syntect::highlighting::Color, truecolor: bool) -> Color {
    if truecolor {
        Color::Rgb(color.r, color.g, color.b)
    } else {
        // The 6×6×6 cube of 256 colours.
        let level = |v: u8| if v < 48 { 0 } else if v < 115 { 1 } else { (v - 35) / 40 };
        Color::Indexed(16 + 36 * level(color.r) + 6 * level(color.g) + level(color.b))
    }
}

/// Coloured lines of code, or none when the language is unknown, the
/// definitions are not ready, or the theme has no colours.
pub fn code(text: &str, lang: &str, theme: &Theme) -> Option<Vec<Vec<Span<'static>>>> {
    if theme.plain || theme.syntax.is_empty() {
        return None;
    }
    let engine = engine()?;
    let syntax = syntax(engine, lang)?;
    let syntect_theme = engine.themes.themes.get(theme.syntax)?;
    let mut highlighter = HighlightLines::new(syntax, syntect_theme);
    let mut out = Vec::new();
    for line in syntect::util::LinesWithEndings::from(text) {
        let regions = highlighter.highlight_line(line, &engine.syntaxes).ok()?;
        let spans = regions
            .into_iter()
            .map(|(style, piece)| {
                let mut s = Style::default().fg(convert(style.foreground, theme.truecolor));
                if style.font_style.contains(FontStyle::BOLD) {
                    s = s.add_modifier(Modifier::BOLD);
                }
                if style.font_style.contains(FontStyle::ITALIC) {
                    s = s.add_modifier(Modifier::ITALIC);
                }
                Span::styled(piece.trim_end_matches(['\n', '\r']).to_string(), s)
            })
            .filter(|s| !s.content.is_empty())
            .collect();
        out.push(spans);
    }
    Some(out)
}

/// One line of command output with its ANSI colours. Other escape
/// sequences go away.
pub fn ansi(text: &str, base: Style) -> Line<'static> {
    let mut spans = Vec::new();
    let mut style = base;
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                let mut params = String::new();
                let mut end = ' ';
                for p in chars.by_ref() {
                    if p.is_ascii_alphabetic() || p == '~' {
                        end = p;
                        break;
                    }
                    params.push(p);
                }
                if end == 'm' {
                    if !current.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut current), style));
                    }
                    style = sgr(&params, style, base);
                }
            } else if chars.peek() == Some(&']') {
                // An operating system command ends with BEL or ST.
                while let Some(p) = chars.next() {
                    if p == '\x07' || (p == '\x1b' && chars.peek() == Some(&'\\')) {
                        if p == '\x1b' {
                            chars.next();
                        }
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        match c {
            '\r' => current.clear(),
            '\t' => current.push_str("    "),
            c if c.is_control() => {}
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        spans.push(Span::styled(current, style));
    }
    Line::from(spans)
}

fn basic(n: u16) -> Color {
    match n {
        0 => Color::Black,
        1 => Color::Red,
        2 => Color::Green,
        3 => Color::Yellow,
        4 => Color::Blue,
        5 => Color::Magenta,
        6 => Color::Cyan,
        7 => Color::Gray,
        8 => Color::DarkGray,
        9 => Color::LightRed,
        10 => Color::LightGreen,
        11 => Color::LightYellow,
        12 => Color::LightBlue,
        13 => Color::LightMagenta,
        14 => Color::LightCyan,
        _ => Color::White,
    }
}

fn sgr(params: &str, mut style: Style, base: Style) -> Style {
    let codes: Vec<u16> = if params.is_empty() { vec![0] } else { params.split(';').map(|p| p.parse().unwrap_or(0)).collect() };
    let mut i = 0;
    while i < codes.len() {
        match codes[i] {
            0 => style = base,
            1 => style = style.add_modifier(Modifier::BOLD),
            2 => style = style.add_modifier(Modifier::DIM),
            3 => style = style.add_modifier(Modifier::ITALIC),
            4 => style = style.add_modifier(Modifier::UNDERLINED),
            7 => style = style.add_modifier(Modifier::REVERSED),
            22 => style = style.remove_modifier(Modifier::BOLD | Modifier::DIM),
            23 => style = style.remove_modifier(Modifier::ITALIC),
            24 => style = style.remove_modifier(Modifier::UNDERLINED),
            27 => style = style.remove_modifier(Modifier::REVERSED),
            n @ 30..=37 => style = style.fg(basic(n - 30)),
            n @ 90..=97 => style = style.fg(basic(n - 90 + 8)),
            n @ 40..=47 => style = style.bg(basic(n - 40)),
            n @ 100..=107 => style = style.bg(basic(n - 100 + 8)),
            39 => style.fg = base.fg,
            49 => style.bg = base.bg,
            n @ (38 | 48) => {
                let color = match codes.get(i + 1) {
                    Some(5) => {
                        i += 2;
                        codes.get(i).map(|c| Color::Indexed(*c as u8))
                    }
                    Some(2) => {
                        i += 4;
                        match (codes.get(i - 2), codes.get(i - 1), codes.get(i)) {
                            (Some(r), Some(g), Some(b)) => Some(Color::Rgb(*r as u8, *g as u8, *b as u8)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(color) = color {
                    style = if n == 38 { style.fg(color) } else { style.bg(color) };
                }
            }
            _ => {}
        }
        i += 1;
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_colours_and_other_escapes() {
        let line = ansi("\x1b[1;31merror\x1b[0m: bad \x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\ \x1b[38;5;42mok\x1b[K", Style::default());
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "error: bad link ok");
        assert_eq!(line.spans[0].style.fg, Some(Color::Red));
        assert!(line.spans[0].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(line.spans.last().unwrap().style.fg, Some(Color::Indexed(42)));
    }

    #[test]
    fn piton_and_rust_have_colours() {
        ENGINE.get_or_init(load);
        let theme = Theme::named("dark");
        assert!(code("fn main() {}\n", "rust", &theme).is_some());
        assert!(code("export anchor A:\n    description: x\n", "piton", &theme).is_some());
        assert!(code("x", "no-such-language", &theme).is_none());
    }
}
