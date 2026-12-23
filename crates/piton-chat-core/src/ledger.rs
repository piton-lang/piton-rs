//! The implementation state of a project.
//!
//! piton: ImplementationLifecycle.state
//!
//! The state says which declarations someone recorded as implemented. It is
//! .piton/baseline.json, which git tracks, so it goes with its branch. The
//! attempt log .piton/chat/attempts.json keeps the end of the last attempts
//! of each declaration. It is about the work on this computer, so git
//! ignores it. Outstanding work is the difference between the state and the
//! current specification, so it survives cancels, failures, renewals and
//! restarts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use piton_dev::baseline::{fault, read_state, Baseline, Entry, Fault, Health, Scope};
use piton_query::diff;
use piton_query::snapshot::SpecSnapshot;
use serde::{Deserialize, Serialize};

/// How an attempt ended, from the facts of the harness. The aliases read
/// the states of earlier versions conservatively: none of them makes a
/// declaration implemented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[serde(alias = "verified")]
    Implemented,
    #[serde(alias = "integrated")]
    Partial,
    Failed,
    #[serde(alias = "outstanding", alias = "in_progress")]
    Interrupted,
    #[serde(alias = "blocked")]
    Returned,
    #[serde(alias = "superseded")]
    Dropped,
    /// An import found the behaviour in the code. No test confirmed it.
    // piton: ImportAdoption.adoption
    Adopted,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Implemented => "implemented",
            Outcome::Partial => "partially implemented",
            Outcome::Failed => "failed",
            Outcome::Interrupted => "interrupted",
            Outcome::Returned => "returned",
            Outcome::Dropped => "dropped",
            Outcome::Adopted => "adopted",
        }
    }
}

/// The end of one attempt at a declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub at: String,
    #[serde(rename = "state")]
    pub outcome: Outcome,
    pub reason: String,
}

/// The attempts at one declaration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Record {
    pub attempts: Vec<Attempt>,
}

/// A declaration that is outstanding now.
#[derive(Debug, Clone, PartialEq)]
pub struct Obligation {
    pub key: String,
    /// added, modified, affected or removed.
    pub change: &'static str,
    /// The end of the last attempt, if there was one.
    pub last: Option<Attempt>,
    pub attempts: usize,
}

/// The version of the ledger file of earlier versions of Piton Chat.
/// Version 1 took the specification of a project with code as implemented.
const VERSION: u32 = 2;

/// The file .piton/chat/ledger.json of earlier versions. Only a migration
/// reads it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    /// The declarations of a project with code at its first message, whose
    /// implementation nobody confirmed. Unused with a baseline.
    #[serde(default)]
    unconfirmed: SpecSnapshot,
    /// The acknowledged declarations that the entry point reached then.
    #[serde(default)]
    reached: std::collections::BTreeSet<String>,
    /// The implemented form of each declaration. Unused with a baseline.
    #[serde(default)]
    implemented: SpecSnapshot,
    #[serde(default)]
    records: BTreeMap<String, Record>,
    /// Where the state started: baseline, specification or empty.
    #[serde(default)]
    origin: String,
}

impl File {
    /// A version 1 ledger that took the whole specification as implemented
    /// keeps only what an attempt or the user acknowledged.
    fn migrate(&mut self) {
        if self.version < VERSION && self.origin == "specification" {
            let stated = |r: &Record| r.attempts.iter().any(|a| matches!(a.outcome, Outcome::Implemented | Outcome::Partial | Outcome::Dropped));
            let assumed: Vec<String> = self.implemented.declarations.keys().filter(|k| !self.records.get(*k).is_some_and(stated)).cloned().collect();
            for key in assumed {
                if let Some(then) = self.implemented.declarations.remove(&key) {
                    self.unconfirmed.declarations.insert(key, then);
                }
            }
            self.origin = "unconfirmed".into();
        }
        self.version = VERSION;
    }

    /// The baseline that holds the state of this ledger.
    fn baseline(&self) -> Baseline {
        let mut baseline = Baseline::new(Scope::default());
        for (key, snapshot) in &self.implemented.declarations {
            baseline.declarations.insert(key.clone(), Entry { revision: None, reached: self.reached.contains(key), snapshot: snapshot.clone() });
        }
        for (key, snapshot) in self.unconfirmed.declarations.iter().filter(|(k, _)| !self.implemented.declarations.contains_key(*k)) {
            baseline.unconfirmed.insert(key.clone(), snapshot.clone());
        }
        baseline
    }
}

/// The version of the attempt log.
const ATTEMPTS_VERSION: u32 = 1;

/// The file .piton/chat/attempts.json.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Attempts {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    records: BTreeMap<String, Record>,
}

/// True for a source file of software, not a document, a manifest or a
/// configuration.
pub fn is_code(path: &Path) -> bool {
    piton_source::index::is_source(path) || path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e, "html" | "css" | "sql" | "dart"))
}

/// The path of the ledger of earlier versions in a project.
pub fn path(root: &Path) -> PathBuf {
    root.join(".piton").join("chat").join("ledger.json")
}

/// The path of the attempt log in a project.
pub fn attempts_path(root: &Path) -> PathBuf {
    root.join(".piton").join("chat").join("attempts.json")
}

/// The directory .piton/chat of a project, which git ignores. It holds the
/// files of the work on this computer.
// piton: ImplementationLifecycle.state
pub fn chat_dir(root: &Path) -> std::io::Result<PathBuf> {
    let dir = root.join(".piton").join("chat");
    std::fs::create_dir_all(&dir)?;
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "# The files of Piton Chat on this computer. Git ignores them.\n*\n")?;
    }
    Ok(dir)
}

/// The message of a write of the state outside a git repository.
pub const NO_REPOSITORY: &str = "Piton Chat needs a git repository to keep the implementation state. Until one exists, it answers questions and writes nothing; git init starts one";

/// The implementation state of a project and the attempts at it.
#[derive(Debug, Clone)]
pub struct Ledger {
    root: PathBuf,
    baseline: Baseline,
    attempts: Attempts,
    /// True while a ledger of an earlier version waits for its removal.
    legacy: bool,
    /// True when the state is not on disk yet.
    unsaved: bool,
}

impl Ledger {
    /// True when the state is not on disk yet.
    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    /// The state of a project, or `None` when it has none. It reads only: a
    /// ledger of an earlier version becomes the state in memory. A file
    /// that exists and cannot be used is an error, and no other file takes
    /// its place.
    // piton: ImplementationLifecycle.state
    pub fn load(root: &Path) -> Result<Option<Ledger>, String> {
        let baseline = Baseline::load(root)?;
        let attempts = match read_state(&attempts_path(root), ATTEMPTS_VERSION)? {
            None => None,
            Some(value) => Some(serde_json::from_value::<Attempts>(value).map_err(|e| fault(&attempts_path(root), Fault::Malformed, &e.to_string()))?),
        };
        let legacy = match read_state(&path(root), VERSION)? {
            None => None,
            Some(value) => {
                if !value.pointer("/implemented/declarations").is_some_and(|d| d.is_object()) {
                    return Err(fault(&path(root), Fault::Malformed, "it has no implemented declarations"));
                }
                let mut file: File = serde_json::from_value(value).map_err(|e| fault(&path(root), Fault::Malformed, &e.to_string()))?;
                file.migrate();
                Some(file)
            }
        };
        let had_legacy = legacy.is_some();
        // The baseline wins over a ledger of an earlier version. Its
        // attempts go to the log.
        let (baseline, records) = match (baseline, legacy) {
            (None, None) => return Ok(None),
            (Some(baseline), legacy) => (baseline, legacy.map(|f| f.records).unwrap_or_default()),
            (None, Some(file)) => (file.baseline(), file.records),
        };
        let mut attempts = attempts.unwrap_or_default();
        for (key, record) in records {
            attempts.records.entry(key).or_insert(record);
        }
        let unsaved = !Baseline::path(root).exists();
        Ok(Some(Ledger { root: root.to_path_buf(), baseline, attempts, legacy: had_legacy, unsaved }))
    }

    /// The state of a project, or a new one when it has none. A new state
    /// records nothing as implemented: `start`, the specification before the
    /// work, is unconfirmed in a project with source code and outstanding in
    /// one without. It writes nothing: the first [`Ledger::save`], in a
    /// round that writes, starts the state and migrates a ledger of an
    /// earlier version.
    // piton: ImplementationLifecycle.state
    pub fn open(root: &Path, start: &SpecSnapshot, has_code: bool) -> Result<Ledger, String> {
        if let Some(ledger) = Ledger::load(root)? {
            return Ok(ledger);
        }
        let mut baseline = Baseline::new(Scope::default());
        if has_code {
            baseline.unconfirmed = baseline.tracked(start).declarations;
        }
        Ok(Ledger { root: root.to_path_buf(), baseline, attempts: Attempts::default(), legacy: false, unsaved: true })
    }

    /// True while a ledger of an earlier version waits to become the state.
    pub fn needs_migration(&self) -> bool {
        self.legacy
    }

    /// The implemented state.
    pub fn implemented(&self) -> SpecSnapshot {
        self.baseline.snapshot()
    }

    /// The declarations that nobody confirmed and that did not change since
    /// the state started.
    pub fn unconfirmed(&self, current: &SpecSnapshot) -> Vec<String> {
        self.baseline.unconfirmed(current)
    }

    /// The form of a declaration that its work starts from: the recorded
    /// one, or for a change of an unconfirmed one its first form.
    pub fn origin(&self, key: &str, current: &SpecSnapshot) -> Option<piton_query::snapshot::DeclSnapshot> {
        let now = current.declarations.get(key).map(|d| &d.fingerprints.resolved);
        let first = || self.baseline.unconfirmed.get(key).filter(|d| Some(&d.fingerprints.resolved) != now).cloned();
        self.baseline.declarations.get(key).map(|e| e.snapshot.clone()).or_else(first)
    }

    /// The acknowledged declarations that the entry point reached then and
    /// does not reach now.
    // piton: Baseline.reachability
    pub fn unreached(&self, current: &SpecSnapshot, health: &Health) -> Vec<String> {
        self.baseline.declarations.iter().filter(|(key, entry)| entry.reached && current.declarations.contains_key(*key) && !health.reached.contains(*key)).map(|(key, _)| key.clone()).collect()
    }

    /// The outstanding declarations: each tracked declaration whose current
    /// form differs from its implemented form.
    pub fn obligations(&self, current: &SpecSnapshot) -> Vec<Obligation> {
        let tracked = self.baseline.tracked(current);
        // What nobody confirmed is the origin of a later change of it.
        diff::diff(&self.baseline.origin(), &tracked)
            .changes
            .iter()
            .map(|c| {
                let record = self.attempts.records.get(&c.key);
                Obligation {
                    key: c.key.clone(),
                    change: c.status.as_str(),
                    last: record.and_then(|r| r.attempts.last().cloned()),
                    attempts: record.map(|r| r.attempts.len()).unwrap_or(0),
                }
            })
            .collect()
    }

    /// The last attempt at a declaration.
    pub fn last(&self, key: &str) -> Option<&Attempt> {
        self.attempts.records.get(key).and_then(|r| r.attempts.last())
    }

    /// Records an attempt at some declarations.
    pub fn attempt(&mut self, keys: &[String], outcome: Outcome, reason: &str) {
        for key in keys {
            let record = self.attempts.records.entry(key.clone()).or_default();
            record.attempts.push(Attempt { at: crate::session::now(), outcome, reason: reason.to_string() });
            // The recent attempts are enough.
            if record.attempts.len() > 20 {
                record.attempts.remove(0);
            }
        }
    }

    // piton: ImplementationLifecycle.state
    /// Records that the code implements some declarations as `snapshot` has
    /// them. A declaration that `snapshot` lacks is a removal. A
    /// declaration outside the scope of the state stays as it is. Returns
    /// the acknowledged keys. It refuses while the specification has an
    /// error. [`Ledger::save`] writes it.
    pub fn acknowledge(&mut self, keys: &[String], snapshot: &SpecSnapshot, _current: &SpecSnapshot, health: &Health) -> Result<Vec<String>, String> {
        health.permits()?;
        let baseline = &mut self.baseline;
        let mut done = Vec::new();
        for key in keys {
            match snapshot.declarations.get(key) {
                Some(declaration) if !baseline.scope.tracks(declaration) => continue,
                Some(declaration) => {
                    baseline.unconfirmed.remove(key);
                    baseline.declarations.insert(key.clone(), Entry { revision: None, reached: health.reached.contains(key), snapshot: declaration.clone() });
                }
                None => {
                    baseline.unconfirmed.remove(key);
                    baseline.declarations.remove(key);
                }
            }
            done.push(key.clone());
        }
        Ok(done)
    }

    /// Sets declarations aside as unconfirmed: their code exists, and nobody
    /// showed the connection. They are not outstanding until they change.
    // piton: ImportAdoption.adoption
    pub fn suspend(&mut self, keys: &[String], current: &SpecSnapshot) {
        for key in keys {
            if let Some(declaration) = current.declarations.get(key) {
                self.baseline.declarations.remove(key);
                self.baseline.unconfirmed.insert(key.clone(), declaration.clone());
            }
        }
    }

    /// Keeps the adoption of each declaration that changed only in its links to
    /// source files and tests. Returns their keys.
    // piton: ImportAdoption.adoption
    pub fn relink(&mut self, current: &SpecSnapshot, health: &Health) -> Vec<String> {
        let behaviour = |d: &piton_query::snapshot::DeclSnapshot| {
            let mut resolved = d.resolved.clone();
            resolved.retain(|name, _| !matches!(name.as_str(), "implementation" | "verification"));
            (resolved, d.bases.clone(), d.keyword.clone(), d.is_abstract)
        };
        let before = self.implemented();
        let same = |key: &String| before.declarations.get(key).zip(current.declarations.get(key)).is_some_and(|(a, b)| behaviour(a) == behaviour(b));
        let keys: Vec<String> = self.obligations(current).into_iter().filter(|o| o.last.as_ref().is_some_and(|a| a.outcome == Outcome::Adopted) && same(&o.key)).map(|o| o.key).collect();
        if keys.is_empty() {
            return keys;
        }
        self.acknowledge(&keys, current, current, health).unwrap_or_default()
    }

    /// Writes the state and the attempt log, and removes a ledger of an
    /// earlier version. Each write goes to a temporary file first, so a
    /// crash never leaves a part of it. It refuses outside a git
    /// repository.
    pub fn save(&self) -> Result<(), String> {
        if !crate::history::repository(&self.root) {
            return Err(NO_REPOSITORY.into());
        }
        self.baseline.save(&self.root)?;
        let target = attempts_path(&self.root);
        let write = || -> std::io::Result<()> {
            chat_dir(&self.root)?;
            let mut attempts = self.attempts.clone();
            attempts.version = ATTEMPTS_VERSION;
            let text = serde_json::to_string_pretty(&attempts).map_err(std::io::Error::other)?;
            let temporary = target.with_extension("json.tmp");
            std::fs::write(&temporary, text)?;
            std::fs::rename(temporary, &target)
        };
        write().map_err(|e| format!("{}: {e}", target.display()))?;
        if self.legacy {
            let old = path(&self.root);
            std::fs::remove_file(&old).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(|e| format!("{}: {e}", old.display()))?;
        }
        Ok(())
    }
}

/// The short name of a key: the part after `#`.
pub fn short(key: &str) -> &str {
    key.rsplit_once('#').map(|(_, name)| name).unwrap_or(key)
}

/// The state of a project as each display shows it: the outstanding
/// declarations, and what keeps an empty list from being a clean state.
#[derive(Debug, Clone, Default)]
pub struct Standing {
    pub open: Vec<Obligation>,
    pub unconfirmed: Vec<String>,
    pub unreached: Vec<String>,
    pub errors: Vec<String>,
}

impl Standing {
    pub fn of(ledger: &Ledger, current: &SpecSnapshot, health: &Health) -> Standing {
        Standing { open: ledger.obligations(current), unconfirmed: ledger.unconfirmed(current), unreached: ledger.unreached(current, health), errors: health.errors.clone() }
    }

    /// True when nothing is outstanding or uncertain.
    pub fn is_clean(&self) -> bool {
        self.open.is_empty() && self.unconfirmed.is_empty() && self.unreached.is_empty() && self.errors.is_empty()
    }
}

fn some(keys: &[String]) -> String {
    let more = if keys.len() > 8 { format!(" and {} more", keys.len() - 8) } else { String::new() };
    format!("{}{more}", keys.iter().take(8).map(|k| short(k)).collect::<Vec<_>>().join(", "))
}

/// The state as Markdown, with the end of the last attempts.
pub fn listing(state: &Standing) -> String {
    let mut text = String::new();
    if !state.errors.is_empty() {
        text.push_str(&format!("**The specification has {} error{}.** The state is not certain, and nothing can be acknowledged until piton check passes.\n\n", state.errors.len(), if state.errors.len() == 1 { "" } else { "s" }));
        text.extend(state.errors.iter().take(8).map(|e| format!("- {e}\n")));
        text.push('\n');
    }
    let open = &state.open;
    if state.is_clean() {
        return "Nothing is outstanding: each declaration is recorded as implemented in its current form.".into();
    }
    if open.is_empty() {
        text.push_str("No declaration is outstanding.\n");
    } else {
        text.push_str(&format!("**{} outstanding**\n\n", open.len()));
    }
    for o in open {
        let last = o.last.as_ref().map(|a| format!(" · last: {} ({}) at {}", a.outcome.label(), a.reason, a.at)).unwrap_or_default();
        text.push_str(&format!("- **{}** · {} · {} attempt{}{last}\n", short(&o.key), o.change, o.attempts, if o.attempts == 1 { "" } else { "s" }));
    }
    if !state.unconfirmed.is_empty() {
        text.push_str(&format!("\n{} unconfirmed: {}. Their code can exist, but nobody recorded that it implements them.\n", state.unconfirmed.len(), some(&state.unconfirmed)));
    }
    if !state.unreached.is_empty() {
        text.push_str(&format!("\n{} no longer reached by the entry point: {}. The compiled output lacks them.\n", state.unreached.len(), some(&state.unreached)));
    }
    text
}

/// One note for the author about the faults of the specification, or
/// `None`.
pub fn note(state: &Standing) -> Option<String> {
    let mut text = String::new();
    if !state.errors.is_empty() {
        text.push_str(&format!(" The specification does not build. It has {} error{}. Correct them when the user asks for it or when this request changes the specification; otherwise say so in your answer. piton_check gives them again.\n{}\n", state.errors.len(), if state.errors.len() == 1 { "" } else { "s" }, state.errors.iter().take(20).cloned().collect::<Vec<_>>().join("\n")));
    }
    if !state.unreached.is_empty() {
        text.push_str(&format!(" The entry point no longer reaches {}, so the compiled output lacks them.", some(&state.unreached)));
    }
    (!text.is_empty()).then(|| format!("Harness:{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use piton_query::snapshot::DeclSnapshot;

    fn declaration(key: &str, print: &str) -> DeclSnapshot {
        let mut d: DeclSnapshot = serde_json::from_value(serde_json::json!({
            "key": key, "keyword": "anchor", "declared": {"v": print}, "resolved": {"v": print}, "fingerprints": {"declared": print, "resolved": print, "dependencies": ""}
        }))
        .unwrap();
        d.key = key.to_string();
        d
    }

    fn snapshot(items: &[(&str, &str)]) -> SpecSnapshot {
        SpecSnapshot { declarations: items.iter().map(|(k, p)| (k.to_string(), declaration(k, p))).collect() }
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("piton-ledger-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::history::tests::repository_at(&dir);
        piton_compile::paths::canonicalize(&dir).unwrap()
    }

    #[test]
    fn outstanding_work_survives_a_failed_attempt_and_a_reload() {
        let dir = dir("reload");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        let mut ledger = Ledger::open(&dir, &now, false).unwrap();
        assert_eq!(ledger.obligations(&now).len(), 2, "a project without code implements nothing");
        let keys = vec!["a.pi#A".to_string(), "a.pi#B".to_string()];
        ledger.attempt(&keys, Outcome::Failed, "network error");
        ledger.save().unwrap();
        let ledger = Ledger::load(&dir).unwrap().unwrap();
        let open = ledger.obligations(&now);
        assert_eq!(open.len(), 2);
        assert_eq!(open[0].last.as_ref().unwrap().outcome, Outcome::Failed);
        assert!(listing(&Standing { open: open.clone(), ..Standing::default() }).contains("network error"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_acknowledgement_closes_only_its_declarations() {
        let dir = dir("ack");
        let at_handoff = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        let mut ledger = Ledger::open(&dir, &at_handoff, false).unwrap();
        ledger.acknowledge(&["a.pi#A".to_string()], &at_handoff, &at_handoff, &Health::default()).unwrap();
        let open = ledger.obligations(&at_handoff);
        assert_eq!(open.iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["a.pi#B"]);
        // A later change of A makes it outstanding again.
        let later = snapshot(&[("a.pi#A", "2"), ("a.pi#B", "1")]);
        assert_eq!(ledger.obligations(&later).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_baseline_is_the_state_and_gets_the_acknowledgement() {
        let dir = dir("baseline");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        Baseline::new(Scope::default()).save(&dir).unwrap();
        let mut ledger = Ledger::open(&dir, &now, true).unwrap();
        assert_eq!(ledger.obligations(&now).len(), 2, "the baseline acknowledges nothing yet");
        ledger.acknowledge(&["a.pi#A".to_string()], &now, &now, &Health::default()).unwrap();
        ledger.save().unwrap();
        let baseline = Baseline::load(&dir).unwrap().unwrap();
        assert!(baseline.declarations.contains_key("a.pi#A"), "the acknowledgement is in the baseline");
        assert_eq!(Ledger::load(&dir).unwrap().unwrap().obligations(&now).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn earlier_states_read_conservatively() {
        let file: File = serde_json::from_str(r#"{"implemented":{"declarations":{}},"records":{"a.pi#A":{"attempts":[{"at":"t","state":"integrated","reason":"r"},{"at":"t","state":"blocked","reason":"r"}]}}}"#).unwrap();
        let attempts = &file.records["a.pi#A"].attempts;
        assert_eq!(attempts[0].outcome, Outcome::Partial);
        assert_eq!(attempts[1].outcome, Outcome::Returned);
    }

    // piton: ImplementationLifecycle.state
    #[test]
    fn a_damaged_state_is_an_error_and_stays_as_it_is() {
        let dir = dir("damage");
        let now = snapshot(&[("a.pi#A", "1")]);
        Ledger::open(&dir, &now, false).unwrap().save().unwrap();
        let file = Baseline::path(&dir);
        let whole = std::fs::read_to_string(&file).unwrap();
        let conflict = format!("<<<<<<< HEAD\n{whole}=======\n{whole}>>>>>>> topic\n");
        for (text, why) in [(&whole[..whole.len() / 2], "is damaged"), ("", "is damaged"), ("[]", "is damaged"), ("{}", "is damaged"), ("{\"version\": 99}", "does not know"), (conflict.as_str(), "conflict markers of a git merge")] {
            std::fs::write(&file, text).unwrap();
            for error in [Ledger::load(&dir).unwrap_err(), Ledger::open(&dir, &now, true).unwrap_err()] {
                assert!(error.contains(why) && error.contains("baseline.json") && error.contains("Piton changed nothing"), "{error}");
            }
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "the damaged file stays");
        }
        assert!(Ledger::load(&dir).unwrap_err().contains("Resolve the conflict"), "a conflict has its own recovery");
        // A damaged baseline never gives its place to a valid ledger.
        std::fs::write(path(&dir), "{\"version\":2,\"implemented\":{\"declarations\":{}}}").unwrap();
        std::fs::write(&file, "{").unwrap();
        assert!(Ledger::load(&dir).unwrap_err().contains("baseline.json"));
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_file(path(&dir)).unwrap();
        // A damaged attempt log is an error too.
        std::fs::write(attempts_path(&dir), "{").unwrap();
        assert!(Ledger::load(&dir).unwrap_err().contains("attempts.json"));
        std::fs::remove_file(attempts_path(&dir)).unwrap();
        // A directory in its place cannot be read.
        std::fs::create_dir(&file).unwrap();
        assert!(Ledger::load(&dir).unwrap_err().contains("cannot be read"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // piton: ImplementationLifecycle.state
    #[test]
    fn the_state_is_the_baseline_with_unconfirmed_declarations() {
        let dir = dir("one-store");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        let mut ledger = Ledger::open(&dir, &now, true).unwrap();
        assert!(ledger.is_unsaved() && crate::history::tests::dirty(&dir).is_empty(), "to open the state writes nothing");
        assert_eq!(ledger.unconfirmed(&now).len(), 2, "a new state records nothing as implemented");
        ledger.attempt(&["a.pi#A".to_string()], Outcome::Failed, "r");
        ledger.acknowledge(&["a.pi#B".to_string()], &now, &now, &Health::default()).unwrap();
        ledger.save().unwrap();
        assert!(!path(&dir).exists(), "no ledger of its own");
        let baseline = Baseline::load(&dir).unwrap().unwrap();
        assert!(baseline.declarations.contains_key("a.pi#B") && baseline.unconfirmed.keys().collect::<Vec<_>>() == ["a.pi#A"]);
        assert!(!std::fs::read_to_string(Baseline::path(&dir)).unwrap().contains("attempts"), "the attempts are not in the state");
        assert!(std::fs::read_to_string(attempts_path(&dir)).unwrap().contains("\"r\""));
        // git ignores the attempt log, and tracks the state.
        let dirty = crate::history::tests::dirty(&dir);
        assert_eq!(dirty, [".piton/baseline.json"], "{dirty:?}");
        let report = baseline.report(&now, &Health::default());
        assert_eq!((report.implemented, report.unconfirmed.len(), report.outstanding.len()), (1, 1, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // piton: ImplementationLifecycle.state
    #[test]
    fn outside_a_repository_the_state_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("piton-ledger-norepo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = snapshot(&[("a.pi#A", "1")]);
        let ledger = Ledger::open(&dir, &now, true).unwrap();
        assert_eq!(ledger.unconfirmed(&now).len(), 1);
        assert!(ledger.save().unwrap_err().contains("git repository"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing is written");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // piton: ImplementationLifecycle.state
    #[test]
    fn a_ledger_of_an_earlier_version_becomes_the_state_once() {
        let dir = dir("migration");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1"), ("a.pi#C", "1")]);
        // Version 1 took the whole specification as implemented. Only A had
        // an attempt.
        let mut file = File { version: 1, origin: "specification".into(), implemented: snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]), ..File::default() };
        file.records.insert("a.pi#A".into(), Record { attempts: vec![Attempt { at: "t".into(), outcome: Outcome::Implemented, reason: "built".into() }] });
        std::fs::create_dir_all(path(&dir).parent().unwrap()).unwrap();
        std::fs::write(path(&dir), serde_json::to_string(&file).unwrap()).unwrap();
        // The opening reads only.
        let ledger = Ledger::open(&dir, &now, true).unwrap();
        assert!(ledger.needs_migration() && path(&dir).exists() && !Baseline::path(&dir).exists(), "nothing changes before a write");
        assert_eq!(ledger.obligations(&now).iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["a.pi#C"]);
        // The first write migrates it.
        ledger.save().unwrap();
        assert!(!path(&dir).exists(), "the ledger is removed");
        let baseline = Baseline::load(&dir).unwrap().unwrap();
        assert_eq!(baseline.declarations.keys().collect::<Vec<_>>(), ["a.pi#A"]);
        assert_eq!(baseline.unconfirmed.keys().collect::<Vec<_>>(), ["a.pi#B"]);
        let ledger = Ledger::load(&dir).unwrap().unwrap();
        assert_eq!(ledger.last("a.pi#A").unwrap().reason, "built", "the attempts go to the log");
        // With a baseline, the baseline wins: only the attempts move.
        let mut later = File { version: 2, implemented: snapshot(&[("a.pi#C", "1")]), ..File::default() };
        later.records.insert("a.pi#C".into(), Record { attempts: vec![Attempt { at: "t".into(), outcome: Outcome::Failed, reason: "late".into() }] });
        std::fs::write(path(&dir), serde_json::to_string(&later).unwrap()).unwrap();
        Ledger::open(&dir, &now, true).unwrap().save().unwrap();
        assert!(!path(&dir).exists());
        let ledger = Ledger::load(&dir).unwrap().unwrap();
        assert_eq!(Baseline::load(&dir).unwrap().unwrap().declarations.keys().collect::<Vec<_>>(), ["a.pi#A"], "the baseline wins");
        assert_eq!(ledger.last("a.pi#C").unwrap().reason, "late");
        assert_eq!(ledger.last("a.pi#A").unwrap().reason, "built");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_code_confirms_nothing() {
        let dir = dir("unconfirmed");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        let ledger = Ledger::open(&dir, &now, true).unwrap();
        assert!(ledger.implemented().declarations.is_empty());
        assert_eq!(ledger.unconfirmed(&now).len(), 2);
        let state = Standing::of(&ledger, &now, &Health::default());
        assert!(!state.is_clean() && listing(&state).contains("2 unconfirmed"), "{}", listing(&state));
        let later = snapshot(&[("a.pi#A", "2"), ("a.pi#B", "1")]);
        assert_eq!(ledger.obligations(&later).iter().map(|o| (o.key.as_str(), o.change)).collect::<Vec<_>>(), [("a.pi#A", "modified")]);
        assert_eq!(ledger.unconfirmed(&later), ["a.pi#B"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_assumed_state_of_version_one_becomes_unconfirmed() {
        let mut file = File { origin: "specification".into(), implemented: snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]), ..File::default() };
        file.records.insert("a.pi#A".into(), Record { attempts: vec![Attempt { at: "t".into(), outcome: Outcome::Implemented, reason: "r".into() }] });
        file.migrate();
        assert!(file.implemented.declarations.contains_key("a.pi#A") && file.unconfirmed.declarations.contains_key("a.pi#B"));
        assert_eq!((file.implemented.declarations.len(), file.unconfirmed.declarations.len()), (1, 1));
    }

    #[test]
    fn an_error_of_the_specification_refuses_an_acknowledgement() {
        let dir = dir("errors");
        let now = snapshot(&[("a.pi#A", "1")]);
        let mut ledger = Ledger::open(&dir, &now, false).unwrap();
        let broken = Health { errors: vec!["a.pi:1: unknown name".into()], ..Health::default() };
        assert!(ledger.acknowledge(&["a.pi#A".into()], &now, &now, &broken).unwrap_err().contains("unknown name"));
        assert_eq!(ledger.obligations(&now).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
