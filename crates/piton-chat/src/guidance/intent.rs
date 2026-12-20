//! The objectives of the work: the statements of a request, an execution
//! brief or a specification, each with its importance. The markers come
//! from the reference guidance IntentMarkers.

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

    fn parse(text: &str) -> Option<Kind> {
        match text.trim() {
            "primary" => Some(Kind::Primary),
            "supporting" => Some(Kind::Supporting),
            "limited" => Some(Kind::Limited),
            "preserved" => Some(Kind::Preserved),
            "excluded" => Some(Kind::Excluded),
            _ => None,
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
    /// The request, the execution brief, or a property of a declaration.
    pub source: String,
}

/// The markers of IntentMarkers.
#[derive(Default)]
struct Markers {
    primary: Vec<String>,
    preserved: Vec<String>,
    limited: Vec<String>,
    excluded: Vec<String>,
    properties: Vec<(String, Kind)>,
}

fn markers(library: &Library) -> Markers {
    let Some(entry) = library.get("IntentMarkers") else { return Markers::default() };
    let list = |key: &str| -> Vec<String> {
        entry.properties.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).map(normal).collect()).unwrap_or_default()
    };
    let properties = entry
        .properties
        .iter()
        .find(|(k, _)| k == "properties")
        .and_then(|(_, v)| v.as_object())
        .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), Kind::parse(v.as_str()?)?))).collect())
        .unwrap_or_default();
    Markers { primary: list("primary"), preserved: list("preserved"), limited: list("limited"), excluded: list("excluded"), properties }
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

/// The objectives of the priority of an execution brief: each statement
/// that is not a constraint is primary.
pub fn priority(library: &Library, text: &str) -> Vec<Objective> {
    let mut out = read(library, text, "the execution brief");
    for o in &mut out {
        if matches!(o.kind, Kind::Supporting | Kind::Limited) {
            o.kind = Kind::Primary;
        }
    }
    out
}

// piton: InstructionLibrary.intent
/// The objectives that a resolved specification states in the properties
/// that IntentMarkers names. The text is the rendered context of the
/// work: `## Declaration`, then `- **property** — ...` and its value.
pub fn specification(library: &Library, context: &str) -> Vec<Objective> {
    let markers = markers(library);
    if markers.properties.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut declaration = String::new();
    let mut current: Option<(String, Kind, String)> = None;
    let mut fenced = false;
    let flush = |current: &mut Option<(String, Kind, String)>, out: &mut Vec<Objective>, declaration: &str| {
        if let Some((property, kind, text)) = current.take() {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                out.push(Objective { kind, subject: text.clone(), text, source: format!("the specification, {declaration}.{property}") });
            }
        }
    };
    for line in context.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            flush(&mut current, &mut out, &declaration);
            declaration = name.trim().to_string();
            continue;
        }
        if line.starts_with("### ") {
            flush(&mut current, &mut out, &declaration);
            continue;
        }
        if let Some(rest) = line.strip_prefix("- **") {
            flush(&mut current, &mut out, &declaration);
            let name = rest.split("**").next().unwrap_or("");
            if let Some((_, kind)) = markers.properties.iter().find(|(p, _)| p == name) {
                current = Some((name.to_string(), *kind, String::new()));
            }
            continue;
        }
        // A value is indented below its property, or in a fence.
        if let Some((_, _, text)) = current.as_mut() {
            if line.trim().starts_with("```") {
                fenced = !fenced;
            } else if fenced || line.starts_with("  ") {
                text.push(' ');
                text.push_str(line.trim());
            } else if !line.trim().is_empty() {
                flush(&mut current, &mut out, &declaration);
            }
        }
    }
    flush(&mut current, &mut out, &declaration);
    out
}

/// The subjects of the statements of some kinds, joined.
pub fn text_of(objectives: &[Objective], kinds: &[Kind]) -> String {
    objectives.iter().filter(|o| kinds.contains(&o.kind)).map(|o| o.subject.as_str()).collect::<Vec<_>>().join(". ")
}

// piton: InstructionLibrary.intent
/// The objectives of a handed-off work: the intent properties of its
/// resolved specification, and the priority of the execution brief. A
/// priority of the brief leads, and the primary objectives of the
/// specification are then supporting.
pub fn of_work(library: &Library, specification_text: &str, priority: Option<&str>) -> Vec<Objective> {
    let mut out = specification(library, specification_text);
    if let Some(priority) = priority.map(str::trim).filter(|p| !p.is_empty()) {
        for o in &mut out {
            if o.kind == Kind::Primary {
                o.kind = Kind::Supporting;
            }
        }
        out.extend(self::priority(library, priority));
    }
    out
}
