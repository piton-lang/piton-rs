//! The objectives of the work: the statements of a request, each with its
//! importance. The markers come from the reference guidance IntentMarkers.

use super::Library;

/// The importance of a statement of the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The main challenge or the priority of the work.
    Primary,
    /// Other work that the request asks for.
    Supporting,
    /// A deliberately limited scope.
    Limited,
    /// Behaviour that the work must keep.
    Preserved,
    /// What the work does not do. Its terms never select guidance.
    Excluded,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Primary => "primary",
            Kind::Supporting => "supporting",
            Kind::Limited => "limited scope",
            Kind::Preserved => "preserve",
            Kind::Excluded => "excluded",
        }
    }
}

/// One statement of the work with its importance and its source.
#[derive(Debug, Clone, PartialEq)]
pub struct Objective {
    pub kind: Kind,
    pub text: String,
    /// The statement without its markers of importance, such as "focus
    /// on": the subject that guidance matches.
    pub subject: String,
    /// Where the statement comes from.
    pub source: String,
}

/// The markers of IntentMarkers.
#[derive(Default)]
struct Markers {
    primary: Vec<String>,
    preserved: Vec<String>,
    limited: Vec<String>,
    excluded: Vec<String>,
}

fn markers(library: &Library) -> Markers {
    let Some(entry) = library.get("IntentMarkers") else { return Markers::default() };
    let list = |key: &str| -> Vec<String> {
        entry.properties.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).map(normal).collect()).unwrap_or_default()
    };
    Markers { primary: list("primary"), preserved: list("preserved"), limited: list("limited"), excluded: list("excluded") }
}

/// A text in lower case with single spaces and a space at each end, so
/// that a marker matches whole words only.
fn normal(text: &str) -> String {
    let words: Vec<String> = text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-')).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    format!(" {} ", words.join(" "))
}

fn has(statement: &str, marker: &str) -> bool {
    statement.contains(marker)
}

/// The statements of a text: its sentences, and the part of a sentence
/// from a marker of preserved behaviour, such as "while preserving".
fn statements(text: &str, markers: &Markers) -> Vec<String> {
    let mut out = Vec::new();
    for sentence in text.split(['.', '!', '?', ';', '\n']) {
        let sentence = sentence.trim();
        if sentence.is_empty() {
            continue;
        }
        let lower = normal(sentence);
        // A marker splits the sentence only when it introduces what follows
        // it, as in "improve x while preserving y"; "as it is" ends one.
        let split = markers.preserved.iter().filter_map(|m| lower.find(m.as_str()).filter(|i| *i > 0 && !lower[i + m.len()..].trim().is_empty())).min();
        match split {
            Some(index) => {
                // The index is in the normal form; the parts stay normal.
                out.push(lower[..index].trim().to_string());
                out.push(lower[index..].trim().to_string());
            }
            None => out.push(lower.trim().to_string()),
        }
    }
    out.retain(|s| s.split_whitespace().count() >= 2);
    out
}

/// The kind of one statement.
fn kind(statement: &str, markers: &Markers) -> Kind {
    let padded = format!(" {statement} ");
    if markers.preserved.iter().any(|m| has(&padded, m)) {
        Kind::Preserved
    } else if markers.primary.iter().any(|m| has(&padded, m)) {
        Kind::Primary
    } else if markers.excluded.iter().any(|m| has(&padded, m)) {
        Kind::Excluded
    } else if markers.limited.iter().any(|m| has(&padded, m)) {
        Kind::Limited
    } else {
        Kind::Supporting
    }
}

// piton: InstructionLibrary.intent
/// The objectives of a request or a brief. Without a mark, no statement
/// is primary, and each counts the same.
pub fn read(library: &Library, text: &str, source: &str) -> Vec<Objective> {
    let markers = markers(library);
    statements(text, &markers).into_iter().map(|s| Objective { kind: kind(&s, &markers), subject: subject(&s, &markers), text: s, source: source.to_string() }).collect()
}

/// A statement without its markers of importance.
fn subject(statement: &str, markers: &Markers) -> String {
    let mut out = format!(" {statement} ");
    for marker in markers.primary.iter().chain(&markers.preserved).chain(&markers.limited).chain(&markers.excluded) {
        while let Some(index) = out.find(marker.as_str()) {
            out.replace_range(index..index + marker.len(), " ");
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The subjects of the statements of some kinds, joined.
pub fn text_of(objectives: &[Objective], kinds: &[Kind]) -> String {
    objectives.iter().filter(|o| kinds.contains(&o.kind)).map(|o| o.subject.as_str()).collect::<Vec<_>>().join(". ")
}
