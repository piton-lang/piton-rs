//! The themes of the workstation, from the specification.
//!
//! piton: WorkstationThemes
//!
//! `spec/scope/tooling/cli/ChatThemes.pi` holds the colours of each theme
//! and the marks of the frames. The binary embeds that file and compiles it
//! once with its own compiler. No colour of a theme is in the code.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use ratatui::style::Color;
use serde_json::Value;

const SOURCE: &str = include_str!("../../../../spec/scope/tooling/cli/ChatThemes.pi");
const CONFIG: &str = "use @piton/config\n\nexport piton-config Themes:\n    root: .\n    entry: ./ChatThemes.pi\n";

/// One theme: its title, whether it is light, whether menus have shadows,
/// whether it is windowed, and an RGB colour for each role.
#[derive(Debug, Clone)]
pub struct Palette {
    pub name: String,
    pub title: String,
    pub light: bool,
    pub shadow: bool,
    pub windowed: bool,
    colors: BTreeMap<String, (u8, u8, u8)>,
}

/// The marks of frames, menus and trees.
#[derive(Debug, Clone)]
pub struct Frame {
    pub horizontal: String,
    pub vertical: String,
    pub top_left: String,
    pub top_right: String,
    pub bottom_left: String,
    pub bottom_right: String,
    pub tee_left: String,
    pub tee_right: String,
    pub rule: String,
    pub check: String,
    pub submenu: String,
    pub open: String,
    pub closed: String,
    pub prompt: String,
}

#[derive(Debug)]
pub struct Themes {
    pub default: String,
    pub order: Vec<String>,
    pub palettes: BTreeMap<String, Palette>,
    pub unicode: Frame,
    pub ascii: Frame,
    /// The unicode marks with the double frame marks over them.
    pub double: Frame,
}

fn hex(text: &str) -> Option<(u8, u8, u8)> {
    let text = text.trim().trim_start_matches('#');
    if text.len() != 6 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&text[i..i + 2], 16).ok();
    Some((byte(0)?, byte(2)?, byte(4)?))
}

fn string(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn frame(value: &Value) -> Frame {
    let get = |key: &str| string(value, key);
    Frame {
        horizontal: get("horizontal"),
        vertical: get("vertical"),
        top_left: get("topLeft"),
        top_right: get("topRight"),
        bottom_left: get("bottomLeft"),
        bottom_right: get("bottomRight"),
        tee_left: get("teeLeft"),
        tee_right: get("teeRight"),
        rule: get("rule"),
        check: get("check"),
        submenu: get("submenu"),
        open: get("open"),
        closed: get("closed"),
        prompt: get("prompt"),
    }
}

fn load() -> Result<Themes, String> {
    let files = vec![("piton.config.pi".to_string(), CONFIG.to_string()), ("ChatThemes.pi".to_string(), SOURCE.to_string())];
    let anchors = crate::guidance::compile_data("themes", &files)?;
    let themes = anchors.get("WorkstationThemes").ok_or("ChatThemes.pi has no WorkstationThemes")?;
    let glyphs = anchors.get("WorkstationGlyphs").ok_or("ChatThemes.pi has no WorkstationGlyphs")?;
    let order: Vec<String> = themes.get("order").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let mut palettes = BTreeMap::new();
    for name in &order {
        let Some(value) = themes.get(name) else { return Err(format!("the theme {name} is not in ChatThemes.pi")) };
        let mut colors = BTreeMap::new();
        for (role, text) in value.get("colors").and_then(Value::as_object).into_iter().flatten() {
            let text = text.as_str().unwrap_or("");
            colors.insert(role.clone(), hex(text).ok_or_else(|| format!("the colour {role} of {name} is not #RRGGBB: {text}"))?);
        }
        palettes.insert(
            name.clone(),
            Palette {
                name: name.clone(),
                title: string(value, "title"),
                light: value.get("light").and_then(Value::as_bool).unwrap_or(false),
                shadow: value.get("shadow").and_then(Value::as_bool).unwrap_or(false),
                windowed: value.get("windowed").and_then(Value::as_bool).unwrap_or(false),
                colors,
            },
        );
    }
    let unicode = frame(glyphs.get("unicode").unwrap_or(&Value::Null));
    let double = overlay(&unicode, glyphs.get("double").unwrap_or(&Value::Null));
    Ok(Themes { default: string(themes, "default"), order, palettes, unicode, ascii: frame(glyphs.get("ascii").unwrap_or(&Value::Null)), double })
}

/// A frame with the marks of `value` over the marks of `base`. A mark that
/// `value` does not give stays as in `base`.
fn overlay(base: &Frame, value: &Value) -> Frame {
    let mark = |key: &str, old: &String| match value.get(key).and_then(Value::as_str) {
        Some(text) => text.to_string(),
        None => old.clone(),
    };
    Frame {
        horizontal: mark("horizontal", &base.horizontal),
        vertical: mark("vertical", &base.vertical),
        top_left: mark("topLeft", &base.top_left),
        top_right: mark("topRight", &base.top_right),
        bottom_left: mark("bottomLeft", &base.bottom_left),
        bottom_right: mark("bottomRight", &base.bottom_right),
        tee_left: mark("teeLeft", &base.tee_left),
        tee_right: mark("teeRight", &base.tee_right),
        rule: mark("rule", &base.rule),
        ..base.clone()
    }
}

/// The themes of the specification. An error means that the embedded file
/// does not compile; the interface then uses the plain theme.
pub fn themes() -> Result<&'static Themes, String> {
    static THEMES: OnceLock<Result<Themes, String>> = OnceLock::new();
    THEMES.get_or_init(load).as_ref().map_err(|e| e.clone())
}

impl Palette {
    /// The colour of a role, as RGB or as the nearest of 256 colours.
    pub fn color(&self, role: &str, truecolor: bool) -> Color {
        let (r, g, b) = self.colors.get(role).copied().unwrap_or((128, 128, 128));
        if truecolor {
            Color::Rgb(r, g, b)
        } else {
            Color::Indexed(nearest_256(r, g, b))
        }
    }

    /// A colour between two roles: `amount` of `role` over `base`.
    pub fn blend(&self, role: &str, base: &str, amount: f32, truecolor: bool) -> Color {
        let a = self.colors.get(role).copied().unwrap_or((128, 128, 128));
        let b = self.colors.get(base).copied().unwrap_or((0, 0, 0));
        let mix = |x: u8, y: u8| (x as f32 * amount + y as f32 * (1.0 - amount)).round() as u8;
        let (r, g, b) = (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2));
        if truecolor {
            Color::Rgb(r, g, b)
        } else {
            Color::Indexed(nearest_256(r, g, b))
        }
    }
}

/// The nearest colour of the 6×6×6 cube and the gray ramp of xterm.
fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| LEVELS.iter().enumerate().min_by_key(|(_, l)| (**l as i32 - v as i32).abs()).map(|(i, _)| i).unwrap_or(0);
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let distance = |c: (u8, u8, u8)| {
        let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2);
        d(c.0, r) + d(c.1, g) + d(c.2, b)
    };
    let average = (r as u32 + g as u32 + b as u32) / 3;
    let gray_index = ((average.saturating_sub(8)) / 10).min(23) as u8;
    let gray = 8 + gray_index * 10;
    if distance((gray, gray, gray)) < distance(cube) {
        232 + gray_index
    } else {
        16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_themes_of_the_specification_compile() {
        let themes = super::themes().unwrap();
        assert_eq!(themes.default, "turbo");
        assert_eq!(themes.order, ["turbo"]);
        assert!(themes.palettes["turbo"].windowed);
        assert_eq!(themes.double.top_left, "╔");
        assert_eq!(themes.double.prompt, "›");
        for palette in themes.palettes.values() {
            for role in ["background", "surface", "bar", "barText", "mnemonic", "raised", "border", "text", "accent", "secondary", "ok", "warning", "error", "highlight", "highlightText"] {
                assert!(palette.colors.contains_key(role), "{} has no {role}", palette.name);
            }
        }
        assert_eq!(themes.unicode.prompt, "›");
    }

    #[test]
    fn the_nearest_colour_of_256() {
        assert_eq!(super::nearest_256(0, 0, 0), 16);
        assert_eq!(super::nearest_256(255, 255, 255), 231);
        assert_eq!(super::nearest_256(128, 128, 128), 244);
    }
}
