//! The durable state of an import, in `.piton/import/state.json`.
//!
//! piton: ImportAdoption.durability
//!
//! The specification does not need this file. Its deletion ends the import
//! and leaves each adopted declaration as it is.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Running,
    Paused,
    Done,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaState {
    #[default]
    Discovered,
    /// The author got its evidence.
    Analysed,
    /// The author wrote declarations of it that are not adopted yet.
    Specified,
    Adopted,
    /// The evidence of an adopted area changed.
    Stale,
    Failed,
    /// A neighbour that the request does not cover.
    Later,
    /// The user left it out.
    Excluded,
}

impl AreaState {
    pub fn label(self) -> &'static str {
        match self {
            AreaState::Discovered => "discovered",
            AreaState::Analysed => "analysed",
            AreaState::Specified => "specified",
            AreaState::Adopted => "adopted",
            AreaState::Stale => "changed since its adoption",
            AreaState::Failed => "failed",
            AreaState::Later => "for later",
            AreaState::Excluded => "left out",
        }
    }

    /// True while the area needs work of this import.
    pub fn open(self) -> bool {
        matches!(self, AreaState::Discovered | AreaState::Analysed | AreaState::Specified | AreaState::Stale)
    }
}

/// A place in the source: a file, and a symbol in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

impl Place {
    /// Reads `path` or `path#symbol`.
    pub fn parse(text: &str) -> Place {
        let text = text.trim().trim_start_matches("./");
        match text.split_once('#') {
            Some((path, symbol)) if !symbol.trim().is_empty() => Place { path: path.into(), symbol: Some(symbol.trim().into()) },
            _ => Place { path: text.trim_end_matches('#').into(), symbol: None },
        }
    }

    pub fn text(&self) -> String {
        match &self.symbol {
            Some(symbol) => format!("{}#{symbol}", self.path),
            None => self.path.clone(),
        }
    }
}

/// The evidence of one adopted declaration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Adoption {
    pub places: Vec<Place>,
    /// How the harness connected the declaration with the places.
    pub ground: String,
}

/// A hypothesis about one responsibility of the software.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Area {
    pub id: String,
    pub title: String,
    pub responsibility: String,
    pub technologies: Vec<String>,
    pub places: Vec<Place>,
    /// The areas that come first.
    pub after: Vec<String>,
    pub state: AreaState,
    /// The revision of each file that the author saw for this area.
    pub seen: BTreeMap<String, String>,
    /// The adopted declarations by key.
    pub adopted: BTreeMap<String, Adoption>,
    /// Why the area failed, or what stays open in it.
    pub note: String,
    /// What the specification leaves out on purpose, in the words of the
    /// author.
    pub omitted: String,
}

/// How much a question matters. The order is the order of each list.
// piton: ImportQuestions.weight
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    /// It can harm security, privacy or data.
    Risk,
    /// It is wrong or contradictory for a user.
    #[default]
    Defect,
    /// Each answer is acceptable.
    Choice,
}

impl Weight {
    pub fn label(self) -> &'static str {
        match self {
            Weight::Risk => "risk",
            Weight::Defect => "defect",
            Weight::Choice => "choice",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Question {
    pub id: String,
    pub area: Option<String>,
    pub text: String,
    pub evidence: String,
    pub options: Vec<String>,
    pub answer: Option<String>,
    pub weight: Weight,
    /// The declarations that have the open behaviour in `undecided`.
    pub declarations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionKind {
    /// The behaviour stays and is a requirement.
    Preserve,
    /// The detail is free for an implementation.
    Free,
    /// The software must change. The change stays outstanding.
    Change,
}

/// A decision of the user. It wins over the evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    pub text: String,
    pub kind: DecisionKind,
    #[serde(default)]
    pub area: Option<String>,
    /// For a change: the declarations that stay outstanding.
    #[serde(default)]
    pub declarations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exclusion {
    pub pattern: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: u32,
    /// The project that the state belongs to.
    pub project: String,
    /// True for an import of the whole project.
    pub whole: bool,
    /// The subject of an import of a part.
    pub subject: String,
    pub status: Status,
    pub active: Option<String>,
    pub areas: Vec<Area>,
    pub questions: Vec<Question>,
    pub decisions: Vec<Decision>,
    /// The declarations that named source files before the import.
    #[serde(default)]
    pub linked: BTreeSet<String>,
    pub exclusions: Vec<Exclusion>,
    /// The declarations of the import without an adoption, for the display.
    pub loose: BTreeSet<String>,
    /// The declarations that stay without an adoption, each with the reason
    /// of the author.
    pub accepted: BTreeMap<String, String>,
    /// True after the review of the assembled specification.
    pub reviewed: bool,
    /// The outstanding declarations before the turn of the import that runs.
    /// A state with this value belongs to a turn that did not end.
    pub obligations: Option<BTreeSet<String>>,
}

pub fn directory(root: &Path) -> PathBuf {
    root.join(".piton").join("import")
}

fn project(root: &Path) -> String {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf()).to_string_lossy().into_owned()
}

impl State {
    pub fn new(root: &Path, whole: bool, subject: &str) -> State {
        State { version: VERSION, project: project(root), whole, subject: subject.into(), ..State::default() }
    }

    /// The state of a project. A damaged file and a file of another project
    /// are errors, so that nothing overwrites them in silence.
    pub fn load(root: &Path) -> Result<Option<State>, String> {
        let path = directory(root).join("state.json");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let state: State = serde_json::from_str(&text).map_err(|e| format!("the state of the import is damaged ({}: {e}). Move or delete the file to start a new import; the specification stays as it is", path.display()))?;
        if state.version > VERSION {
            return Err(format!("{} comes from a newer version of Piton Chat", path.display()));
        }
        if state.project != project(root) {
            return Err(format!("the state of the import in {} belongs to another project ({}). Move or delete it to start a new import", path.display(), state.project));
        }
        Ok(Some(state))
    }

    /// Writes a temporary file first, so a crash never leaves a part.
    pub fn save(&self, root: &Path) -> Result<(), String> {
        write(&directory(root).join("state.json"), &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
    }

    pub fn area(&self, id: &str) -> Option<&Area> {
        self.areas.iter().find(|a| a.id == id || a.title.eq_ignore_ascii_case(id))
    }

    pub fn area_mut(&mut self, id: &str) -> Option<&mut Area> {
        self.areas.iter_mut().find(|a| a.id == id || a.title.eq_ignore_ascii_case(id))
    }

    pub fn current(&self) -> Option<&Area> {
        self.active.as_deref().and_then(|id| self.area(id))
    }

    /// The next open area whose earlier areas are done. With a circle, the
    /// first open area.
    pub fn next(&self) -> Option<&Area> {
        let open = |id: &str| self.areas.iter().any(|a| a.id == id && a.state.open());
        let mut waiting = self.areas.iter().filter(|a| a.state.open());
        let first = waiting.clone().next();
        waiting.find(|a| !a.after.iter().any(|b| *b != a.id && open(b))).or(first)
    }

    /// The questions without an answer. The risks come first.
    pub fn open_questions(&self) -> Vec<&Question> {
        let mut out: Vec<&Question> = self.questions.iter().filter(|q| q.answer.is_none()).collect();
        out.sort_by_key(|q| q.weight);
        out
    }

    pub fn excludes(&self, path: &str) -> bool {
        self.exclusions.iter().any(|e| matches_pattern(&e.pattern, path))
    }

    /// The declarations that a decision of the user keeps outstanding.
    pub fn wanted_changes(&self) -> BTreeSet<&str> {
        self.decisions.iter().filter(|d| d.kind == DecisionKind::Change).flat_map(|d| d.declarations.iter().map(String::as_str)).collect()
    }

    pub fn count(&self, state: AreaState) -> usize {
        self.areas.iter().filter(|a| a.state == state).count()
    }

    /// The count of areas in this import, without the ones that wait for a
    /// later one or that the user left out.
    pub fn scope(&self) -> usize {
        self.areas.iter().filter(|a| !matches!(a.state, AreaState::Later | AreaState::Excluded)).count()
    }

    /// One line for the status line and the notes.
    pub fn line(&self) -> String {
        let mut out = format!("{} of {} areas adopted", self.count(AreaState::Adopted), self.scope());
        for (state, label) in [(AreaState::Stale, "changed"), (AreaState::Failed, "failed"), (AreaState::Later, "for later")] {
            let count = self.count(state);
            if count > 0 {
                out.push_str(&format!(", {count} {label}"));
            }
        }
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        if !self.loose.is_empty() {
            out.push_str(&format!(", {} declaration{} without an adoption", self.loose.len(), plural(self.loose.len())));
        }
        let open = self.open_questions();
        if !open.is_empty() {
            let risks = open.iter().filter(|q| q.weight == Weight::Risk).count();
            let risks = if risks > 0 { format!(" ({risks} risk{})", plural(risks)) } else { String::new() };
            out.push_str(&format!(", {} open question{}{risks}", open.len(), plural(open.len())));
        }
        out
    }
}

/// True when a path matches a file, a directory or a glob with `*`.
pub fn matches_pattern(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim().trim_start_matches("./").trim_end_matches('/');
    if !pattern.contains('*') {
        return path == pattern || path.strip_prefix(pattern).is_some_and(|r| r.starts_with('/'));
    }
    let expression = pattern.split("**").map(|p| p.split('*').map(regex::escape).collect::<Vec<_>>().join("[^/]*")).collect::<Vec<_>>().join(".*");
    regex::Regex::new(&format!("^{expression}(/.*)?$")).is_ok_and(|r| r.is_match(path))
}

pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(temporary, path)
    };
    run().map_err(|e| format!("{}: {e}", path.display()))
}
