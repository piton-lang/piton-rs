//! Makes Rust constants from the design data of the specification.
//!
//! piton-build runs Piton and tells Cargo each file that the values come from.
//! This script decides the native types. It writes a file only when its text
//! changes, so a change of prose in the specification rebuilds nothing.

use std::fmt::Write;

use piton_build::{rust, write_if_changed, Error, Export};

fn main() -> Result<(), Error> {
    let design = Export::load("spec/design/index.pi", "piton/design.json")?;
    let scene = Export::load("spec/scene.pi", "piton/scene.json")?;

    // piton: Palette
    let mut code = rust::header(&design);
    code.insert_str(code.find("\n").unwrap() + 1, "// The orbs come from spec/scene.pi.\n");
    for name in design.object("Palette")?.keys().filter(|key| *key != "description") {
        let path = format!("Palette.{name}");
        let [r, g, b] = rust::hex_bytes(design.str(&path)?).map_err(|e| design.error(&path, e))?;
        writeln!(code, "pub const {}: Rgb = Rgb::new({r}, {g}, {b});", rust::const_name(name)).unwrap();
    }

    // piton: Motion
    let period = design.number("Motion.pulsePeriodMs")?;
    let drift = design.number("Motion.driftPixelsPerSecond")?;
    let easing = match design.str("Motion.easing")? {
        "linear" => "Easing::Linear",
        "ease-in-out" => "Easing::EaseInOut",
        other => return Err(design.error("Motion.easing", format!("is `{other}`; the app knows linear and ease-in-out"))),
    };
    writeln!(code, "\npub const PULSE_PERIOD: Duration = Duration::from_millis({});", period as u64).unwrap();
    writeln!(code, "pub const DRIFT_PIXELS_PER_SECOND: f32 = {};", rust::float(drift)).unwrap();
    writeln!(code, "pub const EASING: Easing = {easing};").unwrap();

    // piton: OpeningScene
    let orbs = scene.list("OpeningScene.orbs")?;
    writeln!(code, "\npub const ORBS: [Orb; {}] = [", orbs.len()).unwrap();
    for (index, orb) in orbs.iter().enumerate() {
        let path = format!("OpeningScene.orbs.{index}");
        let field = |key: &str| orb.get(key).ok_or_else(|| scene.error(&path, format!("has no {key}")));
        let colour = field("colour")?.as_str().ok_or_else(|| scene.error(&path, "has a colour that is not a string"))?;
        let [r, g, b] = rust::hex_bytes(colour).map_err(|e| scene.error(&path, e))?;
        let radius = field("radius")?.as_f64().ok_or_else(|| scene.error(&path, "has a radius that is not a number"))?;
        let glow = field("glow")?.as_f64().ok_or_else(|| scene.error(&path, "has a glow that is not a number"))?;
        writeln!(code, "    Orb {{ colour: Rgb::new({r}, {g}, {b}), radius: {}, glow: {} }},", rust::float(radius), rust::float(glow)).unwrap();
    }
    code.push_str("];\n");
    let [r, g, b] = rust::hex_bytes(scene.str("OpeningScene.background")?).map_err(|e| scene.error("OpeningScene.background", e))?;
    writeln!(code, "pub const BACKGROUND: Rgb = Rgb::new({r}, {g}, {b});").unwrap();

    write_if_changed(rust::out_dir().join("design.rs"), &code)?;
    Ok(())
}
