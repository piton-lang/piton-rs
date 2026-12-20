//! Shows the orbs of the opening screen in the terminal, with the colours of the specification.

use std::time::Duration;

/// A colour in sRGB. The application owns the type; the build script fills in the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Easing {
    Linear,
    EaseInOut,
}

/// One orb of the opening screen.
#[derive(Clone, Copy, Debug)]
pub struct Orb {
    pub colour: Rgb,
    pub radius: f32,
    pub glow: f32,
}

/// The design data. build.rs writes it from spec/design and spec/scene.pi.
// piton: OpeningScene
mod design {
    use super::{Duration, Easing, Orb, Rgb};
    include!(concat!(env!("OUT_DIR"), "/design.rs"));
}

fn swatch(colour: Rgb, text: &str) -> String {
    format!("\x1b[48;2;{};{};{}m{text}\x1b[0m", colour.r, colour.g, colour.b)
}

fn main() {
    println!("background {}", swatch(design::BACKGROUND, "        "));
    for orb in design::ORBS {
        let Rgb { r, g, b } = orb.colour;
        println!("orb #{r:02X}{g:02X}{b:02X} radius {:>4} glow {:.1} {}", orb.radius, orb.glow, swatch(orb.colour, "      "));
    }
    println!("primary button {}", swatch(design::BLUE, " Start "));
    println!("pulse {:?} {:?}, drift {} px/s", design::PULSE_PERIOD, design::EASING, design::DRIFT_PIXELS_PER_SECOND);
    let _ = (design::MAGENTA, design::TEAL, design::INK, Easing::Linear);
}
