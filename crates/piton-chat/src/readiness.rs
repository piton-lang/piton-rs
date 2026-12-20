//! The check of new specification work before it goes to the implementer.
//!
//! piton: ImplementationLifecycle.readiness
//!
//! The harness checks what it can check: a named declaration exists, its
//! resolved text holds the required value, a technology that the user names
//! is in some declaration, and the entry point reaches the work of a new
//! project. The author judges whether the prose says enough.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::guidance::{Entry, Library, Role, Signals, Terms};

/// A durable constraint of the user with the declaration that holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constraint {
    /// The constraint in the words of the author.
    pub constraint: String,
    /// The key of the declaration or the property.
    pub key: String,
    pub value: Option<String>,
}

/// The constraints of a project, and the terms that are no constraint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constraints {
    pub held: Vec<Constraint>,
    /// A term of a request that the author judged no durable constraint,
    /// with the reason.
    pub waived: BTreeMap<String, String>,
}

impl Constraints {
    /// The declarations that hold the constraints, without their property.
    pub fn declarations(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in &self.held {
            let key = match c.key.split_once('#') {
                Some((file, name)) => format!("{file}#{}", name.split('.').next().unwrap_or(name)),
                None => c.key.clone(),
            };
            if !out.contains(&key) {
                out.push(key);
            }
        }
        out
    }

    /// One line for the task: keys and values only.
    pub fn line(&self) -> Option<String> {
        let list: Vec<String> = self.held.iter().map(|c| format!("`{}`{}", c.key.rsplit('#').next().unwrap_or(&c.key), c.value.as_ref().map(|v| format!(" ({v})")).unwrap_or_default())).collect();
        (!list.is_empty()).then(|| format!("The declarations that hold the durable constraints: {}.", list.join(", ")))
    }
}

/// One item of the mapping that the author gives.
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub constraint: String,
    pub declaration: Option<String>,
    pub value: Option<String>,
    pub durable: bool,
    pub why: Option<String>,
}

/// Reads the mapping from the input of the handoff. `None` without one.
pub fn items(input: &Value) -> Option<Vec<Item>> {
    let list = input.get("constraints")?.as_array()?;
    let text = |item: &Value, key: &str| {
        item.get(key).and_then(|v| match v {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
            _ => None,
        }).filter(|s| !s.is_empty())
    };
    Some(
        list.iter()
            .map(|item| Item {
                constraint: text(item, "constraint").or(item.as_str().map(str::to_string)).unwrap_or_default(),
                declaration: text(item, "declaration"),
                value: text(item, "value"),
                durable: item.get("durable").and_then(Value::as_bool).unwrap_or(true),
                why: text(item, "why"),
            })
            .collect(),
    )
}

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

/// The technologies that some texts name. The names are the languages and
/// the dependencies of the disciplines of the library and its packages.
pub fn technologies(library: &Library, texts: &[String]) -> BTreeSet<String> {
    let bundled = crate::guidance::catalogue().map(|c| c.as_slice()).unwrap_or_default();
    let disciplines: Vec<&Entry> = library.entries.iter().chain(bundled).filter(|e| e.level == "discipline").collect();
    let mut signals = Signals::new(Role::Author);
    for text in texts {
        signals.add_words(text);
    }
    Terms::new(&signals, &disciplines).named
}

/// How a text names a technology.
// piton: ImplementationLifecycle.readiness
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

/// The last statement of the user about a technology. A comparison and an
/// incidental name say nothing.
fn wanted(requests: &[String], name: &str) -> Option<Use> {
    requests.iter().flat_map(|r| uses(r, name)).rfind(|u| !matches!(u, Use::Compared | Use::Incidental))
}

/// True when a text affirms a value: it has the words, and not only in a
/// negation.
fn affirms(text: &str, value: &str) -> bool {
    holds(text, value) && {
        let found = uses(text, value);
        found.is_empty() || found.iter().any(|u| !matches!(u, Use::Prohibited | Use::Replaced))
    }
}

/// The most words of a value that must stand in a declaration as it is.
const EXACT_WORDS: usize = 3;

/// True when a text holds a value: a short value word for word, and a
/// longer one by its numbers and most of its significant words.
// piton: ImplementationLifecycle.readiness
fn says(text: &str, value: &str) -> bool {
    if affirms(text, value) {
        return true;
    }
    if plain(value).split_whitespace().count() <= EXACT_WORDS {
        return false;
    }
    let held = spaced(text);
    let held: BTreeSet<&str> = held.split_whitespace().collect();
    let numbers = |w: &&str| w.chars().any(|c| c.is_ascii_digit());
    let value = spaced(value);
    let (exact, words): (Vec<&str>, Vec<&str>) = value.split_whitespace().filter(|w| numbers(w) || w.chars().count() > 3).partition(numbers);
    // "files" and "file" are one word here.
    let root = |w: &str| w.strip_suffix('s').unwrap_or(w).to_string();
    let roots: BTreeSet<String> = held.iter().map(|w| root(w)).collect();
    let found = words.iter().filter(|w| roots.contains(&root(w))).count();
    exact.iter().all(|n| held.contains(n)) && !words.is_empty() && found * 3 >= words.len() * 2
}

/// The plain words of a text. A camelCase key gives its words.
fn spaced(text: &str) -> String {
    let mut out = String::new();
    let mut lower = false;
    for c in text.chars() {
        if c.is_uppercase() && lower {
            out.push(' ');
        }
        lower = c.is_lowercase() || c.is_ascii_digit();
        out.push(c);
    }
    plain(&out)
}

/// One declaration as the check reads it: its key, the text of each
/// property, and whether it belongs to the work.
#[derive(Debug, Clone)]
pub struct Stated {
    pub key: String,
    pub texts: Vec<String>,
    pub work: bool,
}

impl Stated {
    pub fn of(declaration: &piton_query::snapshot::DeclSnapshot, work: bool) -> Stated {
        let mut texts = Vec::new();
        for (name, value) in &declaration.resolved {
            leaves(name, value, &mut texts);
        }
        Stated { key: declaration.key.clone(), texts, work }
    }

    fn uses(&self, name: &str) -> Vec<Use> {
        self.texts.iter().flat_map(|t| uses(t, name)).collect()
    }

    fn short(&self) -> &str {
        crate::ledger::short(&self.key)
    }
}

fn leaves(name: &str, value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => map.iter().for_each(|(k, v)| leaves(k, v, out)),
        Value::Array(items) => items.iter().for_each(|v| leaves(name, v, out)),
        Value::String(text) => out.push(format!("{name} {text}")),
        Value::Null => {}
        other => out.push(format!("{name} {other}")),
    }
}

/// The languages that a technology belongs to, from the disciplines.
fn languages_of(library: &Library, name: &str) -> BTreeSet<String> {
    let bundled = crate::guidance::catalogue().map(|c| c.as_slice()).unwrap_or_default();
    let all = || library.entries.iter().chain(bundled).filter(|e| e.level == "discipline");
    if all().any(|e| e.languages.iter().any(|l| l.eq_ignore_ascii_case(name))) {
        return BTreeSet::from([name.to_lowercase()]);
    }
    all().filter(|e| e.dependencies.iter().any(|d| d.eq_ignore_ascii_case(name))).flat_map(|e| e.languages.iter().map(|l| l.to_lowercase())).collect()
}

/// What the check of a handoff needs.
pub struct Work<'a> {
    pub items: Option<Vec<Item>>,
    /// The requests of the user for this work.
    pub requests: &'a [String],
    /// The questions that the user answered in these requests.
    pub answered: &'a [String],
    /// Technologies that the project already uses.
    pub present: &'a BTreeSet<String>,
    /// All declarations of the project.
    pub specification: &'a [Stated],
    /// True when the project has no implemented state.
    pub fresh: bool,
}

/// The result of the check: the constraints, the problems, and the
/// exemptions that the user must see.
pub struct Checked {
    pub constraints: Constraints,
    pub problems: Vec<String>,
    pub exempted: Vec<(String, String)>,
}

/// Checks the mapping. `resolve` gives the key and the resolved text of a
/// declaration. Each problem names one constraint.
// piton: ImplementationLifecycle.readiness
pub fn check(work: &Work<'_>, library: &Library, known: &Constraints, resolve: &dyn Fn(&str) -> Result<(String, String), String>) -> Checked {
    let mut found = known.clone();
    let mut problems = Vec::new();
    let mut exempted: Vec<(String, String)> = Vec::new();
    if work.fresh && work.items.is_none() {
        problems.push("this is the first work of the project, and `constraints` is missing. Give each explicit durable constraint of the user with the declaration that holds it, or an empty list when the user gave none.".to_string());
    }
    let names = technologies(library, work.requests);
    for item in work.items.iter().flatten() {
        if !item.durable {
            let why = item.why.clone().unwrap_or_default();
            if why.split_whitespace().filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 1).count() < 3 {
                problems.push(format!("\"{}\" is marked as no durable constraint without a reason in words in `why`.", item.constraint));
                continue;
            }
            let insists = names.iter().filter(|n| holds(&item.constraint, n)).find(|n| {
                matches!(wanted(work.requests, n), Some(Use::Required | Use::Prohibited)) && !work.answered.iter().any(|q| holds(q, n))
            });
            if let Some(name) = insists {
                problems.push(format!("the user asked for \"{}\" explicitly ({name}), so it cannot be exempt. Write it in the specification, or ask the user to change it.", item.constraint));
                continue;
            }
            exempted.push((item.constraint.clone(), why.clone()));
            found.waived.insert(plain(&item.constraint).trim().to_string(), why);
            continue;
        }
        let Some(declaration) = &item.declaration else {
            problems.push(format!("\"{}\" names no declaration that holds it.", item.constraint));
            continue;
        };
        match resolve(declaration) {
            Err(error) => problems.push(format!("\"{}\": {error}.", item.constraint)),
            Ok((key, text)) => {
                let Some(value) = &item.value else {
                    problems.push(format!("\"{}\" has no `value`. Give the required value as {key} holds it.", item.constraint));
                    continue;
                };
                // "No cloud" with the value "cloud" needs a text that
                // excludes it.
                let excludes = uses(&item.constraint, value).first() == Some(&Use::Prohibited);
                let held = if excludes { holds(&text, value) && uses(&text, value).contains(&Use::Prohibited) } else { says(&text, value) };
                if !held {
                    problems.push(format!("\"{}\": {key} does not {} the value {value}.", item.constraint, if excludes { "exclude" } else if holds(&text, value) { "affirm" } else { "hold" }));
                    continue;
                }
                found.held.retain(|c| c.key != key || c.value != item.value);
                found.held.push(Constraint { constraint: item.constraint.clone(), key, value: item.value.clone() });
            }
        }
    }
    let exempt = |name: &str| exempted.iter().any(|(w, _)| holds(w, name));
    let affirming = |s: &&Stated, name: &str| s.uses(name).iter().any(|u| matches!(u, Use::Required | Use::Named));
    let holding: BTreeSet<String> = found.declarations().into_iter().collect();
    let applies = |s: &&Stated| s.work || holding.contains(&s.key);
    let mut required = BTreeSet::new();
    for name in names.iter().filter(|n| !exempt(n)) {
        match wanted(work.requests, name) {
            Some(usage @ (Use::Required | Use::Named)) => {
                if usage == Use::Required {
                    required.insert(name.clone());
                }
                let held = work.specification.iter().find(|s| affirming(s, name));
                if held.is_none() && !work.present.contains(name) {
                    problems.push(format!("the user names {name}, and no declaration affirms it."));
                }
                if let Some(against) = work.specification.iter().filter(applies).find(|s| s.uses(name).contains(&Use::Prohibited) && !affirming(s, name)) {
                    problems.push(format!("the user asks for {name}, and {} excludes it{}.", against.short(), held.map(|h| format!(", while {} affirms it", h.short())).unwrap_or_default()));
                }
            }
            Some(usage @ (Use::Prohibited | Use::Replaced)) => {
                if let Some(against) = work.specification.iter().filter(applies).find(|s| affirming(s, name) && !s.uses(name).contains(&Use::Prohibited)) {
                    problems.push(format!("the user excludes {name}, and {} affirms it.", against.short()));
                } else if usage == Use::Prohibited && !work.specification.iter().any(|s| s.uses(name).contains(&Use::Prohibited)) {
                    problems.push(format!("the user excludes {name}, and no declaration excludes it."));
                }
            }
            _ => {}
        }
    }
    // A declaration of the work that builds on another language than the
    // user required, with a technology that the user never named.
    let wanted_languages: BTreeSet<String> = required.iter().flat_map(|n| languages_of(library, n)).collect();
    if !wanted_languages.is_empty() {
        for stated in work.specification.iter().filter(|s| s.work) {
            let other = technologies(library, &stated.texts).into_iter().find(|name| {
                let theirs = languages_of(library, name);
                !names.contains(name) && !work.present.contains(name) && !theirs.is_empty() && theirs.is_disjoint(&wanted_languages) && stated.uses(name).contains(&Use::Required)
            });
            if let Some(name) = other {
                let all = required.iter().cloned().collect::<Vec<_>>().join(", ");
                problems.push(format!("the user asks for {all}, and {} builds on {name}, which the user never named. Correct it, or ask the user.", stated.short()));
            }
        }
    }
    Checked { constraints: found, problems, exempted }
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
        assert!(affirms("Runs at no more than 60 fps", "60 fps") && affirms("In memory only, never on disk", "in memory"));
        assert!(!affirms("Not Rust and not egui. Use Electron.", "Rust"));
    }

    // piton: ImplementationLifecycle.readiness
    #[test]
    fn a_long_value_matches_by_its_words() {
        let board = "description The cards of the board live in one file named board.json, which is JSON. format json framesPerSecond 60";
        assert!(says(board, "One JSON file named board.json for the cards"));
        assert!(says(board, "60 frames per second for the cards"));
        assert!(!says(board, "cards drawn at 30 frames per second"), "a number must match");
        assert!(!says(board, "Synchronize between devices through a server"));
        // A short value is exact.
        assert!(!says(board, "SQLite") && !says(board, "board file json"));
        assert!(!says("Not Rust and not egui. Use Electron.", "Rust"));
    }

    // piton: ImplementationLifecycle.readiness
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
        let later = ["Use Electron.".to_string(), "No, not Electron. Use Rust.".to_string()];
        assert_eq!((wanted(&later, "electron"), wanted(&later, "rust")), (Some(Use::Prohibited), Some(Use::Required)));
    }
}
