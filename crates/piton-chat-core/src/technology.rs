//! How a text names a technology.
//!
//! piton: InstructionLibrary.disciplines
//!
//! A name can be a requirement, a prohibition, a comparison or an ordinary
//! word. The words before the name decide.

fn plain(text: &str) -> String {
    let mut out = String::from(" ");
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.push(' ');
    out
}

/// True when a text holds a value as whole words.
pub fn holds(text: &str, value: &str) -> bool {
    let value = plain(value);
    plain(text).contains(&format!(" {} ", value.trim()))
}

/// How a text names a technology.
// piton: InstructionLibrary.disciplines
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// The text says to use it: "use Rust", "built with egui".
    Required,
    /// The text names it without more. It can be a requirement.
    Named,
    Prohibited,
    /// The thing that another one replaces: "replace React with Svelte".
    Replaced,
    /// A comparison or an example: "faster than Electron".
    Compared,
    /// Another meaning of the word: the name of a palette.
    Incidental,
}

/// True when a text requires a technology whose name is also an ordinary
/// word, such as React or Ink. The name must follow its cue directly or in a
/// list: "uses Ink and React", but not "buttons that react".
// piton: InstructionLibrary.disciplines
pub fn demands(text: &str, name: &str, known: &dyn Fn(&str) -> bool) -> bool {
    const VERBS: &[&str] = &["use", "uses", "using", "require", "requires", "need", "needs", "stack", "framework", "toolkit"];
    let name = name.to_lowercase();
    text.split(['.', '!', '?', ';', '\n']).any(|sentence| {
        let tokens: Vec<&str> = sentence.split_whitespace().flat_map(|w| if w.len() > 1 && w.ends_with([',', ':']) { vec![&w[..w.len() - 1], &w[w.len() - 1..]] } else { vec![w] }).collect();
        (0..tokens.len()).any(|at| {
            let word = tokens[at].trim_matches(|c: char| !c.is_alphanumeric());
            let plain = word == tokens[at].trim_end_matches(')').trim_start_matches('(');
            if word.to_lowercase() != name || !plain || !uses(sentence, &name).contains(&Use::Required) {
                return false;
            }
            let capital = word.chars().next().is_some_and(char::is_uppercase);
            let mut i = at;
            while i > 0 {
                i -= 1;
                let before = tokens[i].to_lowercase();
                match before.as_str() {
                    "," | "and" | "or" | "plus" | "both" | "either" => continue,
                    // An ampersand also joins the words of a proper name.
                    "&" if i > 0 && known(&tokens[i - 1].to_lowercase()) => continue,
                    ":" => return capital && i > 0 && VERBS.contains(&tokens[i - 1].to_lowercase().as_str()),
                    w if VERBS.contains(&w) => return true,
                    w if CUES.contains(&w) => return capital,
                    // An item of the list before the name.
                    w if tokens.get(i + 1).is_some_and(|n| matches!(*n, "," | "and" | "or" | "plus" | "&")) && (known(w) || tokens[i].chars().next().is_some_and(char::is_uppercase)) => continue,
                    _ => return false,
                }
            }
            false
        })
    })
}

/// How each sentence of a text names a technology, in order. It reads the
/// words before the name, up to the cue that decides.
pub fn uses(text: &str, name: &str) -> Vec<Use> {
    let name: Vec<String> = plain(name).split_whitespace().map(str::to_string).collect();
    if name.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for sentence in text.split(['.', '!', '?', ';', '\n']).flat_map(|s| s.split(" - ")) {
        let mut tokens: Vec<String> = Vec::new();
        let mut word = String::new();
        for c in sentence.chars().chain(std::iter::once(' ')) {
            if c.is_alphanumeric() {
                word.extend(c.to_lowercase());
                continue;
            }
            if !word.is_empty() {
                tokens.push(std::mem::take(&mut word));
            }
            if matches!(c, ',' | '"' | '\u{201c}' | '\u{201d}' | '&') {
                tokens.push(if matches!(c, ',' | '&') { c } else { '"' }.to_string());
            }
        }
        for at in 0..tokens.len() {
            if tokens[at..].starts_with(&name) {
                out.push(named(&tokens[..at], &tokens[at + name.len()..]));
            }
        }
    }
    out
}

const PALETTE: &[&str] = &["palette", "palettes", "color", "colors", "colour", "colours", "coloured", "colored", "hue", "hues", "tint", "tints", "shade", "shades", "swatch", "swatches", "theme", "themes"];
const CUES: &[&str] = &["use", "uses", "using", "with", "in", "on", "via", "written", "built", "build", "need", "needs", "require", "requires", "required", "want", "stack", "language", "languages", "framework", "toolkit", "runtime", "platform", "keep"];
const NEGATIONS: &[&str] = &["not", "no", "never", "without", "avoid", "avoids", "exclude", "excludes", "excluding", "ban", "bans", "forbid", "forbids", "drop", "remove", "neither", "nor", "don", "doesn", "isn", "instead", "rather"];
const MOVES: &[&str] = &["migrate", "move", "switch", "port", "convert", "rewrite"];

fn named(before: &[String], after: &[String]) -> Use {
    let is = |word: &String, list: &[&str]| list.contains(&word.as_str());
    let next = |n: usize| after.get(n).map(String::as_str).unwrap_or("");
    let joins = |w: &str| matches!(w, "," | "&" | "and" | "or" | "nor");
    // The palette that the name belongs to: "Bone & Ink palette".
    let quoted = next(0) == "\"" && before.iter().filter(|w| *w == "\"").count() % 2 == 1;
    if quoted || is(&next(0).to_string(), PALETTE) || (joins(next(0)) && is(&next(2).to_string(), PALETTE)) {
        return Use::Incidental;
    }
    if matches!(next(0), "forbidden" | "banned") || matches!(next(0), "is" | "are") && matches!(next(1), "forbidden" | "banned" | "excluded") || (matches!(next(0), "is" | "are") && next(1) == "not" && matches!(next(2), "allowed" | "permitted" | "wanted")) {
        return Use::Prohibited;
    }
    // The words since the last separator of a list.
    let (mut extra, mut first) = (0, true);
    for (index, word) in before.iter().enumerate().rev() {
        let earlier = |n: usize| index.checked_sub(n).map(|i| before[i].as_str()).unwrap_or("");
        match word.as_str() {
            "," | "&" => {
                if extra > if first { 0 } else { 2 } {
                    return Use::Named;
                }
                (extra, first) = (0, false);
                continue;
            }
            "and" | "or" => {
                first = first && extra > 0;
                continue;
            }
            "but" | "just" | "except" | "besides" => return Use::Named,
            "than" if matches!(earlier(1), "rather" | "other") => return if earlier(1) == "rather" { Use::Prohibited } else { Use::Named },
            "than" | "unlike" | "vs" | "versus" => return Use::Compared,
            "like" if !matches!(earlier(1), "would" | "d" | "should") => return Use::Compared,
            "to" if matches!(earlier(1), "similar" | "compared" | "comparable") => return Use::Compared,
            "with" if earlier(1) == "compared" => return Use::Compared,
            "as" if earlier(2) == "as" => return Use::Compared,
            "by" if earlier(1) == "inspired" => return Use::Compared,
            "as" if earlier(1) == "such" => return Use::Compared,
            "example" | "eg" => return Use::Compared,
            "from" if before[..index].iter().any(|w| is(w, MOVES)) => return Use::Replaced,
            "to" | "into" if before[..index].iter().any(|w| is(w, MOVES)) => return Use::Required,
            "replace" | "replaces" | "replacing" => return Use::Replaced,
            w if PALETTE.contains(&w) => return Use::Incidental,
            "not" if before.get(index + 1).is_some_and(|w| w == "only") => return Use::Named,
            w if NEGATIONS.contains(&w) => return Use::Prohibited,
            // "The palette uses Bone and Ink": the subject gives the meaning.
            w if CUES.contains(&w) && PALETTE.contains(&earlier(1)) => return Use::Incidental,
            w if CUES.contains(&w) => {
                let near = &before[index.saturating_sub(4)..index];
                let negated = near.iter().rposition(|w| is(w, NEGATIONS)).is_some_and(|n| !near[n..].iter().any(|w| matches!(w.as_str(), "," | "but" | "only")));
                let replaced = before[..index].iter().any(|w| w == "replace");
                let clause = before[..index].iter().rposition(|w| w == ",").map(|c| c + 1).unwrap_or(0);
                let compared = before[clause..index].iter().enumerate().any(|(i, w)| matches!(w.as_str(), "than" | "unlike") && before.get((clause + i).wrapping_sub(1)).is_none_or(|p| p != "rather"));
                return if compared && !replaced { Use::Compared } else if negated { Use::Prohibited } else { Use::Required };
            }
            _ => extra += 1,
        }
    }
    Use::Named
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_match_as_whole_words() {
        assert!(holds("Built in Rust, with egui and eframe.", "rust"));
        assert!(holds("Built with egui/eframe.", "egui eframe"));
        assert!(!holds("A trusted source.", "rust"));
        assert!(!holds("PNG sequences", "SVG"));
    }

    #[test]
    fn a_text_names_a_technology_in_different_ways() {
        for (text, name, want) in [
            ("Build it in Rust with egui.", "egui", Use::Required),
            ("Use Rust, egui and wgpu.", "wgpu", Use::Required),
            ("I would like egui", "egui", Use::Named),
            ("a small Rust app", "rust", Use::Named),
            ("Not Rust, use Electron.", "rust", Use::Prohibited),
            ("Not Rust, use Electron.", "electron", Use::Required),
            ("Do not use tokio", "tokio", Use::Prohibited),
            ("Don't build it with Electron", "electron", Use::Prohibited),
            ("No Electron, Tauri, or React.", "react", Use::Prohibited),
            ("No dependency on tokio", "tokio", Use::Prohibited),
            ("No account, no cloud, just a Rust app", "rust", Use::Named),
            ("It must start faster than Electron and React.", "react", Use::Compared),
            ("Faster than apps built with Electron", "electron", Use::Compared),
            ("It feels like React", "react", Use::Compared),
            ("Use Rust rather than Go", "go", Use::Prohibited),
            ("Use Svelte instead of React", "react", Use::Prohibited),
            ("Replace React with Svelte", "react", Use::Replaced),
            ("Replace React with Svelte", "svelte", Use::Required),
            ("Migrate from Electron to Tauri", "electron", Use::Replaced),
            ("Migrate from Electron to Tauri", "tauri", Use::Required),
            ("Add the Bone & Ink palette", "ink", Use::Incidental),
            ("Use the Ink & Bone palette", "ink", Use::Incidental),
            ("The palette has bone, ink, rust", "rust", Use::Incidental),
            ("A terminal app with Ink", "ink", Use::Required),
            ("Electron is not allowed", "electron", Use::Prohibited),
        ] {
            assert_eq!(uses(text, name).last(), Some(&want), "{text}: {name}");
        }
    }
}
