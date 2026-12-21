//! The colours of the themes in the terminal. The themes themselves are in
//! [`piton_chat_core::palette`].

use ratatui::style::Color;

pub use piton_chat_core::palette::*;

/// The terminal colours of a theme.
pub trait Paint {
    /// The colour of a role, as RGB or as the nearest of 256 colours.
    fn color(&self, role: &str, truecolor: bool) -> Color;
    /// A colour between two roles: `amount` of `role` over `base`.
    fn blend(&self, role: &str, base: &str, amount: f32, truecolor: bool) -> Color;
}

fn terminal((r, g, b): (u8, u8, u8), truecolor: bool) -> Color {
    if truecolor {
        Color::Rgb(r, g, b)
    } else {
        Color::Indexed(nearest_256(r, g, b))
    }
}

impl Paint for Palette {
    fn color(&self, role: &str, truecolor: bool) -> Color {
        terminal(self.rgb(role), truecolor)
    }

    fn blend(&self, role: &str, base: &str, amount: f32, truecolor: bool) -> Color {
        terminal(self.blend_rgb(role, base, amount), truecolor)
    }
}
