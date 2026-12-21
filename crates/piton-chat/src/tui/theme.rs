//! Colours, text styles and marks.
//!
//! The colours come from the themes of the specification (see
//! [`super::palette`]). The code names a role, never a colour. `NO_COLOR` or
//! the theme `plain` keeps only bold, italic, dim and reverse. Without a
//! UTF-8 locale, the marks are ASCII.

use ratatui::style::{Modifier, Style};

use super::palette::Paint;

/// The look of the interface: the theme and the appearance settings.
pub struct Look {
    pub theme: Theme,
    pub appearance: piton_chat_core::config::Appearance,
}

impl Look {
    /// The theme with the bar colour of the mode.
    pub fn shown(&self, spec_only: bool) -> Theme {
        if spec_only {
            self.theme.clone().spec_only()
        } else {
            self.theme.clone()
        }
    }
}

/// The marks of the interface.
#[derive(Debug, Clone)]
pub struct Glyphs {
    pub bar: &'static str,
    pub ok: &'static str,
    pub fail: &'static str,
    pub denied: &'static str,
    pub stopped: &'static str,
    pub pending: &'static str,
    pub spinner: &'static [&'static str],
    pub collapsed: &'static str,
    pub expanded: &'static str,
    pub bullet: &'static str,
    pub dot: &'static str,
    pub arrow: &'static str,
    pub down: &'static str,
    pub ellipsis: &'static str,
    pub handoff: &'static str,
    pub rule: &'static str,
    pub quote: &'static str,
    pub gutter: &'static str,
}

const UNICODE: Glyphs = Glyphs {
    bar: "▌",
    ok: "✓",
    fail: "✗",
    denied: "⊘",
    stopped: "■",
    pending: "○",
    spinner: &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
    collapsed: "▸",
    expanded: "▾",
    bullet: "•",
    dot: "·",
    arrow: "→",
    down: "↓",
    ellipsis: "…",
    handoff: "◆",
    rule: "─",
    quote: "│",
    gutter: "▏",
};

const ASCII: Glyphs = Glyphs {
    bar: "|",
    ok: "+",
    fail: "x",
    denied: "-",
    stopped: "#",
    pending: "o",
    spinner: &["|", "/", "-", "\\"],
    collapsed: ">",
    expanded: "v",
    bullet: "*",
    dot: "-",
    arrow: "->",
    down: "v",
    ellipsis: "...",
    handoff: "*",
    rule: "-",
    quote: "|",
    gutter: "|",
};

#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub plain: bool,
    pub truecolor: bool,
    pub glyphs: Glyphs,
    pub dim: Style,
    pub faint: Style,
    pub heading: Style,
    pub link: Style,
    pub code: Style,
    pub code_block: Style,
    pub quote: Style,
    pub keyword: Style,
    pub string: Style,
    pub number: Style,
    pub comment: Style,
    pub added: Style,
    pub removed: Style,
    pub added_line: Style,
    pub removed_line: Style,
    pub user: Style,
    pub tool: Style,
    pub ok: Style,
    pub error: Style,
    pub warning: Style,
    pub status: Style,
    pub accent: Style,
    pub specification: Style,
    pub implementation: Style,
    pub selection: Style,
    pub search: Style,
    pub search_current: Style,
    pub panel: Style,
    /// The syntect theme for code, or empty for no colour.
    pub syntax: &'static str,
    /// The surfaces and frames of the workstation.
    pub ws: Surfaces,
}

/// The styles of the workstation: the surfaces, the frames and the roles.
#[derive(Debug, Clone)]
pub struct Surfaces {
    /// The title of the theme, as the menu shows it.
    pub title: String,
    /// The text on the background of the screen.
    pub screen: Style,
    /// Title rows, the action bar, the command area and the status rows.
    pub surface: Style,
    /// Menus, dialogs and the selected tab.
    pub raised: Style,
    /// True when the theme draws the conversation in a framed window.
    pub windowed: bool,
    /// The menu bar and the status line.
    pub bar: Style,
    /// The marked letters and the keys on the bars.
    pub bar_key: Style,
    /// The cells of a shadow, or None for no shadow.
    pub shadow: Option<Style>,
    /// Separators and frames.
    pub border: Style,
    /// The selected item of a menu, and the title of the focused pane.
    pub highlight: Style,
    pub bright: Style,
    pub secondary: Style,
    pub author: Style,
    pub implementer: Style,
    pub reviewer: Style,
    pub frame: super::palette::Frame,
}

fn utf8_locale() -> bool {
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if value.is_empty() {
                continue;
            }
            let lower = value.to_lowercase();
            return lower.contains("utf-8") || lower.contains("utf8");
        }
    }
    // Without a locale, a modern terminal still shows UTF-8.
    true
}

fn truecolor() -> bool {
    matches!(std::env::var("COLORTERM").as_deref(), Ok("truecolor") | Ok("24bit"))
}

impl Theme {
    /// The theme of a palette of the specification.
    pub fn from_palette(palette: &super::palette::Palette, frame: &super::palette::Frame) -> Theme {
        let tc = truecolor();
        let c = |role: &str| palette.color(role, tc);
        let fg = |role: &str| Style::default().fg(c(role));
        let bg = |role: &str| Style::default().bg(c(role));
        let blend = |role: &str, amount: f32| Style::default().bg(palette.blend(role, "background", amount, tc));
        let dim = fg("dim");
        let faint = fg("faint");
        let highlight = Style::default().bg(c("highlight")).fg(c("highlightText"));
        let unicode = utf8_locale();
        Theme {
            name: palette.name.clone(),
            plain: false,
            truecolor: tc,
            glyphs: if unicode { UNICODE } else { ASCII },
            dim,
            faint,
            heading: fg("bright").add_modifier(Modifier::BOLD),
            link: fg("secondary").add_modifier(Modifier::UNDERLINED),
            code: fg("code"),
            code_block: bg("codeBlock"),
            quote: dim.add_modifier(Modifier::ITALIC),
            keyword: fg("secondary"),
            string: fg("ok"),
            number: fg("accent"),
            comment: faint.add_modifier(Modifier::ITALIC),
            added: fg("ok"),
            removed: fg("error"),
            added_line: blend("ok", 0.16),
            removed_line: blend("error", 0.16),
            user: fg("accent"),
            tool: fg("secondary"),
            ok: fg("ok"),
            error: fg("error"),
            warning: fg("warning"),
            status: fg("text"),
            accent: fg("accent"),
            specification: fg("author"),
            implementation: fg("implementer"),
            selection: bg("selection").fg(c("bright")),
            search: blend("accent", 0.35),
            search_current: Style::default().bg(c("accent")).fg(c("background")),
            panel: bg("raised"),
            syntax: if palette.light { "InspiredGitHub" } else { "base16-eighties.dark" },
            ws: Surfaces {
                title: palette.title.clone(),
                screen: bg("background").fg(c("text")),
                surface: bg("surface").fg(c("text")),
                raised: bg("raised").fg(c("text")),
                windowed: palette.windowed,
                bar: bg("bar").fg(c("barText")),
                bar_key: bg("bar").fg(c("mnemonic")),
                shadow: palette.shadow.then(|| bg("shadow").fg(c("faint"))),
                border: fg("border"),
                highlight,
                bright: fg("bright"),
                secondary: fg("secondary"),
                author: fg("author"),
                implementer: fg("implementer"),
                reviewer: fg("reviewer"),
                frame: frame.clone(),
            },
        }
    }

    /// The theme while only the specification is written: the bars take the
    /// accent colour. The plain theme has no colour to change.
    // piton: SpecificationOnlyMode.interface
    pub fn spec_only(mut self) -> Theme {
        if let Some(accent) = self.accent.fg {
            self.ws.bar = self.ws.bar.bg(accent);
            self.ws.bar_key = self.ws.bar_key.bg(accent);
        }
        self
    }

    /// Only bold, italic, dim and reverse.
    pub fn plain() -> Theme {
        let none = Style::default();
        let dim = Style::default().add_modifier(Modifier::DIM);
        let bold = Style::default().add_modifier(Modifier::BOLD);
        Theme {
            name: "plain".into(),
            plain: true,
            truecolor: false,
            glyphs: if utf8_locale() { UNICODE } else { ASCII },
            dim,
            faint: dim,
            heading: bold,
            link: Style::default().add_modifier(Modifier::UNDERLINED),
            code: bold,
            code_block: none,
            quote: dim.add_modifier(Modifier::ITALIC),
            keyword: bold,
            string: none,
            number: none,
            comment: dim.add_modifier(Modifier::ITALIC),
            added: bold,
            removed: dim,
            added_line: none,
            removed_line: none,
            user: bold,
            tool: none,
            ok: none,
            error: bold,
            warning: bold,
            status: none,
            accent: bold,
            specification: bold,
            implementation: none,
            selection: Style::default().add_modifier(Modifier::REVERSED),
            search: Style::default().add_modifier(Modifier::UNDERLINED),
            search_current: Style::default().add_modifier(Modifier::REVERSED),
            panel: none,
            syntax: "",
            ws: Surfaces {
                title: "Plain".into(),
                screen: none,
                surface: none,
                raised: none,
                windowed: false,
                bar: none,
                bar_key: bold,
                shadow: None,
                border: dim,
                highlight: Style::default().add_modifier(Modifier::REVERSED),
                bright: bold,
                secondary: none,
                author: bold,
                implementer: none,
                reviewer: none,
                frame: frame_marks(),
            },
        }
    }

    /// The theme by name: one of the specification, `plain`, or `auto`,
    /// `dark` and `light`. `auto` reads `PITON_CHAT_THEME`, then
    /// `COLORFGBG`. `dark` gives the default theme and `light` the first
    /// light theme.
    pub fn named(name: &str) -> Theme {
        if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            return Theme::plain();
        }
        let name = if name == "auto" || name.is_empty() {
            match std::env::var("PITON_CHAT_THEME") {
                Ok(value) if !value.is_empty() => value,
                _ => match std::env::var("COLORFGBG").ok().and_then(|v| v.rsplit(';').next().and_then(|b| b.parse::<u8>().ok())) {
                    Some(bg) if bg == 7 || bg >= 9 => "light".into(),
                    _ => "dark".into(),
                },
            }
        } else {
            name.to_string()
        };
        if matches!(name.as_str(), "plain" | "none") {
            return Theme::plain();
        }
        let Ok(themes) = super::palette::themes() else { return Theme::plain() };
        let palette = match name.as_str() {
            "light" => themes.palettes.values().find(|p| p.light),
            "dark" => themes.palettes.get(&themes.default),
            other => themes.palettes.get(other),
        }
        .or_else(|| themes.palettes.get(&themes.default));
        let marks = |p: &super::palette::Palette| match (utf8_locale(), p.windowed) {
            (false, _) => &themes.ascii,
            (true, true) => &themes.double,
            (true, false) => &themes.unicode,
        };
        match palette {
            Some(palette) => Theme::from_palette(palette, marks(palette)),
            None => Theme::plain(),
        }
    }
}

/// The marks of frames for the plain theme, from the specification.
fn frame_marks() -> super::palette::Frame {
    match super::palette::themes() {
        Ok(themes) if utf8_locale() => themes.unicode.clone(),
        Ok(themes) => themes.ascii.clone(),
        Err(_) => super::palette::Frame {
            horizontal: "-".into(),
            vertical: "|".into(),
            top_left: "+".into(),
            top_right: "+".into(),
            bottom_left: "+".into(),
            bottom_right: "+".into(),
            tee_left: "+".into(),
            tee_right: "+".into(),
            rule: "-".into(),
            check: "x".into(),
            submenu: ">".into(),
            open: "v".into(),
            closed: ">".into(),
            prompt: "===>".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bars change in spec-only mode, and their text stays.
    #[test]
    fn spec_only_bars_take_the_accent() {
        let themes = super::super::palette::themes().unwrap();
        let theme = Theme::from_palette(&themes.palettes[&themes.default], &themes.unicode);
        let shown = theme.clone().spec_only();
        assert_ne!(theme.ws.bar.bg, shown.ws.bar.bg);
        assert_eq!((shown.ws.bar.bg, shown.ws.bar_key.bg), (theme.accent.fg, theme.accent.fg));
        assert_eq!((shown.ws.bar.fg, shown.ws.bar_key.fg), (theme.ws.bar.fg, theme.ws.bar_key.fg));
        assert_eq!(Theme::plain().spec_only().ws.bar, Theme::plain().ws.bar);
    }
}
