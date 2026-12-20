//! The implementation state of a project.
//!
//! piton: ImplementationLifecycle.state
//!
//! The state says which declarations someone recorded as implemented. With
//! .piton/baseline.json, the baseline of the developer is the state. Without
//! it, .piton/chat/ledger.json is the state. The ledger file also keeps the
//! end of the last attempts of each declaration in both cases. Outstanding
//! work is the difference between the state and the current specification,
//! so it survives cancels, failures, renewals and restarts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use piton_dev::baseline::{fault, read_state, Baseline, Fault, Health, Scope};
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

/// The version of the ledger file. Version 1 took the specification of a
/// project with code as implemented.
const VERSION: u32 = 2;

/// The file .piton/chat/ledger.json.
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
}

/// True for a source file of software, not a document, a manifest or a
/// configuration.
pub fn is_code(path: &Path) -> bool {
    piton_source::index::is_source(path) || path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e, "html" | "css" | "sql" | "dart"))
}

/// The path of the ledger in a project.
pub fn path(root: &Path) -> PathBuf {
    root.join(".piton").join("chat").join("ledger.json")
}

/// The implementation state of a project and the attempts at it.
#[derive(Debug, Clone)]
pub struct Ledger {
    root: PathBuf,
    file: File,
    /// The baseline of the developer, when the project has one.
    baseline: Option<Baseline>,
}

impl Ledger {
    /// The state of a project, or `None` when it has neither a baseline nor
    /// a ledger. It creates nothing. A file that exists and cannot be used
    /// is an error, and the other file never takes its place.
    // piton: ImplementationLifecycle.state
    pub fn load(root: &Path) -> Result<Option<Ledger>, String> {
        let baseline = Baseline::load(root)?;
        let path = path(root);
        let file = match read_state(&path, VERSION)? {
            None => None,
            Some(value) => {
                if !value.pointer("/implemented/declarations").is_some_and(|d| d.is_object()) {
                    return Err(fault(&path, Fault::Malformed, "it has no implemented declarations"));
                }
                let mut file: File = serde_json::from_value(value).map_err(|e| fault(&path, Fault::Malformed, &e.to_string()))?;
                file.migrate();
                Some(file)
            }
        };
        if baseline.is_none() && file.is_none() {
            return Ok(None);
        }
        Ok(Some(Ledger { root: root.to_path_buf(), file: file.unwrap_or_default(), baseline }))
    }

    /// The state of a project; without a baseline and a ledger, a new
    /// ledger. It records nothing as implemented: the specification of a
    /// project with source code is unconfirmed, and of one without is
    /// outstanding.
    pub fn open(root: &Path, current: &SpecSnapshot, has_code: bool) -> Result<Ledger, String> {
        if let Some(ledger) = Ledger::load(root)? {
            return Ok(ledger);
        }
        let (unconfirmed, origin) = if has_code { (current.clone(), "unconfirmed") } else { (SpecSnapshot::default(), "empty") };
        let ledger = Ledger { root: root.to_path_buf(), file: File { version: VERSION, unconfirmed, origin: origin.into(), ..File::default() }, baseline: None };
        ledger.save()?;
        Ok(ledger)
    }

    /// True when the baseline of the developer is the state.
    pub fn uses_baseline(&self) -> bool {
        self.baseline.is_some()
    }

    fn scope(&self) -> Scope {
        self.baseline.as_ref().map(|b| b.scope.clone()).unwrap_or_default()
    }

    /// The implemented state.
    pub fn implemented(&self) -> SpecSnapshot {
        match &self.baseline {
            Some(baseline) => baseline.snapshot(),
            None => self.file.implemented.clone(),
        }
    }

    /// The declarations that nobody confirmed and that did not change since
    /// the ledger started.
    pub fn unconfirmed(&self, current: &SpecSnapshot) -> Vec<String> {
        if self.baseline.is_some() {
            return Vec::new();
        }
        let same = |key: &String, then: &piton_query::snapshot::DeclSnapshot| current.declarations.get(key).is_some_and(|now| now.fingerprints.resolved == then.fingerprints.resolved);
        self.file.unconfirmed.declarations.iter().filter(|(key, then)| !self.file.implemented.declarations.contains_key(*key) && same(key, then)).map(|(key, _)| key.clone()).collect()
    }

    /// The form of a declaration that its work starts from: the recorded
    /// one, or for a change of an unconfirmed one its first form.
    pub fn origin(&self, key: &str, current: &SpecSnapshot) -> Option<piton_query::snapshot::DeclSnapshot> {
        let now = current.declarations.get(key).map(|d| &d.fingerprints.resolved);
        let first = || self.file.unconfirmed.declarations.get(key).filter(|d| self.baseline.is_none() && Some(&d.fingerprints.resolved) != now).cloned();
        self.implemented().declarations.get(key).cloned().or_else(first)
    }

    /// True when the state records no implemented and no unconfirmed
    /// declaration: the project is new.
    pub fn is_new(&self) -> bool {
        self.implemented().declarations.is_empty() && (self.baseline.is_some() || self.file.unconfirmed.declarations.is_empty())
    }

    /// The acknowledged declarations that the entry point reached then and
    /// does not reach now.
    // piton: Baseline.reachability
    pub fn unreached(&self, current: &SpecSnapshot, health: &Health) -> Vec<String> {
        match &self.baseline {
            Some(baseline) => baseline.report(current, health).unreached,
            None => self.file.reached.iter().filter(|k| current.declarations.contains_key(*k) && !health.reached.contains(*k)).cloned().collect(),
        }
    }

    /// The outstanding declarations: each tracked declaration whose current
    /// form differs from its implemented form.
    pub fn obligations(&self, current: &SpecSnapshot) -> Vec<Obligation> {
        let scope = self.scope();
        let tracked = SpecSnapshot {
            declarations: current.declarations.iter().filter(|(_, d)| scope.tracks(d)).map(|(k, d)| (k.clone(), d.clone())).collect(),
        };
        // What nobody confirmed is the origin of a later change of it.
        let mut origin = self.implemented();
        if self.baseline.is_none() {
            for (key, then) in &self.file.unconfirmed.declarations {
                origin.declarations.entry(key.clone()).or_insert_with(|| then.clone());
            }
        }
        diff::diff(&origin, &tracked)
            .changes
            .iter()
            .map(|c| {
                let record = self.file.records.get(&c.key);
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
        self.file.records.get(key).and_then(|r| r.attempts.last())
    }

    /// Records an attempt at some declarations.
    pub fn attempt(&mut self, keys: &[String], outcome: Outcome, reason: &str) {
        for key in keys {
            let record = self.file.records.entry(key.clone()).or_default();
            record.attempts.push(Attempt { at: crate::session::now(), outcome, reason: reason.to_string() });
            // The recent attempts are enough.
            if record.attempts.len() > 20 {
                record.attempts.remove(0);
            }
        }
    }

    // piton: ImplementationLifecycle.acknowledgement
    /// Records that the code implements some declarations as `snapshot` has
    /// them. A declaration that `snapshot` lacks is a removal. With a
    /// baseline, only its tracked declarations change, and only when they
    /// still have the form of `snapshot`. Returns the acknowledged keys.
    /// It refuses while the specification has an error.
    pub fn acknowledge(&mut self, keys: &[String], snapshot: &SpecSnapshot, current: &SpecSnapshot, health: &Health) -> Result<Vec<String>, String> {
        health.permits()?;
        match &mut self.baseline {
            Some(baseline) => {
                let requests: Vec<(String, Option<String>)> = keys
                    .iter()
                    .filter_map(|key| match (snapshot.declarations.get(key), current.declarations.get(key)) {
                        (Some(then), Some(now)) if baseline.scope.tracks(now) && then.fingerprints.resolved == now.fingerprints.resolved => Some((key.clone(), Some(now.fingerprints.resolved.clone()))),
                        (None, None) if baseline.declarations.contains_key(key) => Some((key.clone(), None)),
                        _ => None,
                    })
                    .collect();
                if requests.is_empty() {
                    return Ok(Vec::new());
                }
                let done = baseline.acknowledge(current, &requests, None, health)?;
                baseline.save(&self.root)?;
                Ok(done)
            }
            None => {
                let mut done = Vec::new();
                for key in keys {
                    self.file.unconfirmed.declarations.remove(key);
                    if health.reached.contains(key) {
                        self.file.reached.insert(key.clone());
                    } else {
                        self.file.reached.remove(key);
                    }
                    match snapshot.declarations.get(key) {
                        Some(declaration) => {
                            self.file.implemented.declarations.insert(key.clone(), declaration.clone());
                        }
                        None => {
                            self.file.implemented.declarations.remove(key);
                        }
                    }
                    done.push(key.clone());
                }
                Ok(done)
            }
        }
    }

    /// Sets declarations aside as unconfirmed: their code exists, and nobody
    /// showed the connection. They are not outstanding until they change.
    // piton: ImportAdoption.adoption
    pub fn suspend(&mut self, keys: &[String], current: &SpecSnapshot) {
        if self.baseline.is_some() {
            return;
        }
        for key in keys {
            if let Some(declaration) = current.declarations.get(key) {
                self.file.implemented.declarations.remove(key);
                self.file.unconfirmed.declarations.insert(key.clone(), declaration.clone());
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

    /// Drops an outstanding declaration: its current form counts as
    /// implemented. False when it is not outstanding.
    pub fn drop_obligation(&mut self, key: &str, current: &SpecSnapshot, health: &Health) -> Result<bool, String> {
        if !self.obligations(current).iter().any(|o| o.key == key) && !self.unconfirmed(current).iter().any(|k| k == key) {
            return Ok(false);
        }
        self.acknowledge(&[key.to_string()], current, current, health)?;
        self.attempt(&[key.to_string()], Outcome::Dropped, "dropped by the user");
        Ok(true)
    }

    /// Writes the ledger file. The write goes to a temporary file first, so
    /// a crash never leaves a part of it.
    pub fn save(&self) -> Result<(), String> {
        let target = path(&self.root);
        let write = || -> std::io::Result<()> {
            if let Some(dir) = target.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut file = self.file.clone();
            file.version = VERSION;
            if self.baseline.is_some() {
                // The baseline holds the state; a copy would compete with it.
                file.implemented = SpecSnapshot::default();
                file.unconfirmed = SpecSnapshot::default();
                file.origin = "baseline".into();
            }
            let text = serde_json::to_string_pretty(&file).map_err(std::io::Error::other)?;
            let temporary = target.with_extension("json.tmp");
            std::fs::write(&temporary, text)?;
            std::fs::rename(temporary, &target)
        };
        write().map_err(|e| format!("{}: {e}", target.display()))
    }
}

/// The short name of a key: the part after `#`.
pub fn short(key: &str) -> &str {
    key.rsplit_once('#').map(|(_, name)| name).unwrap_or(key)
}

/// The state of a project as each display shows it: the outstanding
/// declarations, and what keeps an empty list from being a clean state.
// piton: ImplementationLifecycle.reporting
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

// piton: ImplementationLifecycle.reporting
/// The state of a project outside a session. It reads only: it starts no
/// ledger and changes no baseline.
pub fn report(root: &Path) -> Result<String, String> {
    let held = Ledger::load(root)?;
    let (current, health) = piton_dev::tools::Tools::new(root).health();
    // piton: Build.entry
    if let Some(why) = health.missing_entry.as_ref().filter(|_| root.join("piton.config.pi").exists()) {
        return Err(why.clone());
    }
    let Some(ledger) = held else {
        return Err("no implementation state here: this project has no .piton/baseline.json and no .piton/chat/ledger.json. Piton Chat starts a ledger with the first message in a project that has a specification.".into());
    };
    let source = if ledger.uses_baseline() { ".piton/baseline.json" } else { ".piton/chat/ledger.json" };
    Ok(format!("State: {source}\n{}", listing(&Standing::of(&ledger, &current, &health))))
}

// piton: ImplementationLifecycle.reporting
/// One note for the author about the outstanding declarations, or `None`.
pub fn note(state: &Standing) -> Option<String> {
    let obligations = &state.open;
    let mut more = String::new();
    if !state.errors.is_empty() {
        more.push_str(&format!(" The specification does not build. It has {} error{}, so nothing can be handed off. Correct them when the user asks for it or when this request changes the specification; otherwise say so in your answer. piton_check gives them again.\n{}\n", state.errors.len(), if state.errors.len() == 1 { "" } else { "s" }, state.errors.iter().take(20).cloned().collect::<Vec<_>>().join("\n")));
    }
    if !state.unreached.is_empty() {
        more.push_str(&format!(" The entry point no longer reaches {}, so the compiled output lacks them.", some(&state.unreached)));
    }
    if !state.unconfirmed.is_empty() {
        more.push_str(&format!(" {} declarations are unconfirmed: nobody recorded whether the code implements them. Never call them implemented; piton_outstanding lists them.", state.unconfirmed.len()));
    }
    if obligations.is_empty() {
        return (!more.is_empty()).then(|| format!("[Harness:{more}]"));
    }
    let mut parts: Vec<String> = obligations
        .iter()
        .take(12)
        .map(|o| match &o.last {
            Some(last) => format!("{} ({}: {})", short(&o.key), last.outcome.label(), last.reason),
            None => short(&o.key).to_string(),
        })
        .collect();
    if obligations.len() > 12 {
        parts.push(format!("and {} more", obligations.len() - 12));
    }
    Some(format!(
        "[Harness: {} declaration{} of the specification {} outstanding: {}. A handoff takes them only when the request asks for them: name them in begin_implementation `outstanding`, or give `all` when the user asks to build or continue everything. The specification needs no edit for it.{more}]",
        obligations.len(),
        if obligations.len() == 1 { "" } else { "s" },
        if obligations.len() == 1 { "is" } else { "are" },
        parts.join(", ")
    ))
}

/// The rest of the project after a handoff, apart from the handoff: how
/// many declarations stay outstanding.
pub fn remainder(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 other declaration outstanding".into()),
        n => Some(format!("{n} other declarations outstanding")),
    }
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
        dir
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
        assert!(note(&Standing { open: open.clone(), ..Standing::default() }).unwrap().contains("network error"));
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
    fn a_dropped_declaration_closes() {
        let dir = dir("drop");
        let now = snapshot(&[("a.pi#A", "1")]);
        let mut ledger = Ledger::open(&dir, &now, false).unwrap();
        assert!(ledger.drop_obligation("a.pi#A", &now, &Health::default()).unwrap());
        assert!(ledger.obligations(&now).is_empty());
        assert!(!ledger.drop_obligation("a.pi#A", &now, &Health::default()).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_baseline_is_the_state_and_gets_the_acknowledgement() {
        let dir = dir("baseline");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        Baseline::new(Scope::default()).save(&dir).unwrap();
        let mut ledger = Ledger::open(&dir, &now, true).unwrap();
        assert!(ledger.uses_baseline());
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
        Ledger::open(&dir, &now, false).unwrap();
        let file = path(&dir);
        let whole = std::fs::read_to_string(&file).unwrap();
        for (text, why) in [(&whole[..whole.len() / 2], "is damaged"), ("", "is damaged"), ("[]", "is damaged"), ("{}", "is damaged"), ("{\"version\": 99}", "does not know")] {
            std::fs::write(&file, text).unwrap();
            for error in [Ledger::load(&dir).unwrap_err(), Ledger::open(&dir, &now, true).unwrap_err(), report(&dir).unwrap_err()] {
                assert!(error.contains(why) && error.contains("ledger.json") && error.contains("Piton changed nothing"), "{error}");
            }
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "the damaged file stays");
        }
        // A damaged baseline never gives its place to a valid ledger.
        std::fs::write(&file, &whole).unwrap();
        std::fs::write(Baseline::path(&dir), "{").unwrap();
        assert!(Ledger::load(&dir).unwrap_err().contains("baseline.json"));
        std::fs::remove_file(Baseline::path(&dir)).unwrap();
        // A directory in its place cannot be read.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(Ledger::load(&dir).unwrap_err().contains("cannot be read"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_code_confirms_nothing() {
        let dir = dir("unconfirmed");
        let now = snapshot(&[("a.pi#A", "1"), ("a.pi#B", "1")]);
        let mut ledger = Ledger::open(&dir, &now, true).unwrap();
        assert!(ledger.implemented().declarations.is_empty() && !ledger.is_new());
        assert_eq!(ledger.unconfirmed(&now).len(), 2);
        let state = Standing::of(&ledger, &now, &Health::default());
        assert!(!state.is_clean() && listing(&state).contains("2 unconfirmed"), "{}", listing(&state));
        let later = snapshot(&[("a.pi#A", "2"), ("a.pi#B", "1")]);
        assert_eq!(ledger.obligations(&later).iter().map(|o| (o.key.as_str(), o.change)).collect::<Vec<_>>(), [("a.pi#A", "modified")]);
        assert_eq!(ledger.unconfirmed(&later), ["a.pi#B"]);
        assert!(ledger.drop_obligation("a.pi#B", &later, &Health::default()).unwrap());
        assert!(ledger.unconfirmed(&later).is_empty());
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
        assert!(ledger.drop_obligation("a.pi#A", &now, &broken).is_err());
        assert_eq!(ledger.obligations(&now).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
