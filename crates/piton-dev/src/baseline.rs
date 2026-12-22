//! The implementation baseline.
//!
//! `.piton/baseline.json` records, for each declaration, the content that a
//! developer or an agent reported as implemented, or that the declaration is
//! unconfirmed: tracked with no claim either way. The current specification
//! compared with it gives the outstanding work. The file is plain JSON,
//! sorted by key, with no time stamps. Thus a project can commit it and
//! review its changes.
//!
//! An acknowledgement is a report, not a proof. Piton never acknowledges
//! by itself, also not after a build or a test passes.
//!
//! Rules:
//! - an acknowledgement names declarations; the others stay outstanding;
//! - a caller can give the fingerprint that it saw; when the declaration
//!   changed since then, the acknowledgement is refused;
//! - a declaration removed from the specification stays outstanding until
//!   someone acknowledges the removal;
//! - a project without the file has no baseline. Nothing is outstanding
//!   and nothing is tracked.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use piton_query::diff::{self, SpecDiff, Status};
use piton_query::{DeclSnapshot, Model, SpecSnapshot};
use serde::{Deserialize, Serialize};

pub const FILE: &str = ".piton/baseline.json";

/// The version of the file that this build writes. It reads the earlier
/// versions too. Version 2 added the unconfirmed declarations.
pub const VERSION: u32 = 2;

// piton: Baseline.damage
/// Why a state file that exists cannot be used. A missing file is no fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// The file system refuses the read.
    Unreadable,
    /// The content is not a whole state.
    Malformed,
    /// A version that this build does not know wrote it.
    Incompatible,
}

/// The message of a fault: the file, the cause and the recovery. Nothing
/// writes over the file.
pub fn fault(path: &Path, fault: Fault, detail: &str) -> String {
    let (what, next) = match fault {
        Fault::Unreadable => ("cannot be read", "Correct its permissions or its disk, then try again"),
        Fault::Malformed if detail == CONFLICT => ("is damaged", "Resolve the conflict in the file: keep the entries of both sides, or take one side with git checkout --ours or --theirs, then add the file"),
        Fault::Malformed => ("is damaged", "Restore it from version control or a backup, or correct it. To start a new state on purpose, move it away first"),
        Fault::Incompatible => ("has a version that this piton does not know", "Use the piton that wrote it, or update this one"),
    };
    format!("the implementation state {} {what}: {detail}. Piton changed nothing and marks nothing as implemented until it is recovered. {next}.", path.display())
}

/// The detail of a file with the conflict markers of a merge.
const CONFLICT: &str = "it holds the conflict markers of a git merge";

/// Reads a JSON state file. `None` when it is missing.
pub fn read_state(path: &Path, version: u32) -> Result<Option<serde_json::Value>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => return Err(fault(path, Fault::Malformed, &error.to_string())),
        Err(error) => return Err(fault(path, Fault::Unreadable, &error.to_string())),
    };
    // piton: ImplementationLifecycle.state
    // A conflict of a merge is damage with a recovery of its own.
    if text.lines().any(|line| line.starts_with("<<<<<<<") || line.starts_with(">>>>>>>")) {
        return Err(fault(path, Fault::Malformed, CONFLICT));
    }
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| fault(path, Fault::Malformed, &e.to_string()))?;
    if !value.is_object() {
        return Err(fault(path, Fault::Malformed, "it holds no JSON object"));
    }
    match value.get("version").map(|v| v.as_u64()) {
        Some(Some(found)) if found > version as u64 => Err(fault(path, Fault::Incompatible, &format!("version {found}, and this piton knows {version}"))),
        Some(None) => Err(fault(path, Fault::Malformed, "its version is not a number")),
        _ => Ok(Some(value)),
    }
}

/// Which declarations the baseline tracks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    /// Key prefixes to track. Empty tracks the whole project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    /// Key prefixes, or keywords with a `keyword:` prefix, not to track.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
}

impl Scope {
    pub fn tracks(&self, snapshot: &DeclSnapshot) -> bool {
        if snapshot.keyword == "variable" {
            return false;
        }
        let included = self.include.is_empty() || self.include.iter().any(|prefix| snapshot.key.starts_with(prefix.as_str()));
        let excluded = self.exclude.iter().any(|rule| match rule.strip_prefix("keyword:") {
            Some(keyword) => snapshot.keyword == keyword,
            None => snapshot.key.starts_with(rule.as_str()),
        });
        included && !excluded
    }
}

/// One acknowledged declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// The git commit at the acknowledgement, with `+changes` when the
    /// specification had changes that were not committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    // piton: Baseline.reachability
    /// True when the entry point reached it at the acknowledgement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reached: bool,
    pub snapshot: DeclSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Baseline {
    pub version: u32,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub scope: Scope,
    #[serde(default)]
    pub declarations: BTreeMap<String, Entry>,
    /// The declarations that nobody confirmed, in the form that they had
    /// when the record started. They are neither outstanding nor
    /// implemented until they change.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unconfirmed: BTreeMap<String, DeclSnapshot>,
}

const NOTE: &str = "The Piton implementation baseline. Each entry of declarations is the specification content that a developer or an agent reported as implemented; each entry of unconfirmed is tracked with no claim either way. `piton baseline acknowledge` changes it; `piton baseline status` compares it with the current specification.";

/// One item of outstanding work.
#[derive(Debug, Clone, Serialize)]
pub struct Outstanding {
    pub key: String,
    /// `added` (never implemented), `modified`, `affected` (changed through
    /// a base or an embed) or `removed`.
    pub status: Status,
    /// The fingerprint to give back with an acknowledgement.
    pub fingerprint: String,
    pub acknowledged_at: Option<String>,
}

/// The state of a project with respect to its baseline.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub tracked: usize,
    pub implemented: usize,
    pub outstanding: Vec<Outstanding>,
    /// Declarations that nobody confirmed and that did not change since.
    pub unconfirmed: Vec<String>,
    /// Declarations that the entry point reached when they were
    /// acknowledged, and does not reach now.
    pub unreached: Vec<String>,
    /// The errors of the specification. With one, nothing is current.
    pub errors: Vec<String>,
    #[serde(skip)]
    pub diff: SpecDiff,
}

/// The facts of the whole specification that an acknowledgement and a
/// status need: its errors, and what the entry point reaches.
#[derive(Debug, Clone, Default)]
pub struct Health {
    /// What is wrong with the entry file, when the project has none to read.
    pub missing_entry: Option<String>,
    pub errors: Vec<String>,
    pub reached: std::collections::BTreeSet<String>,
}

impl Health {
    pub fn of(model: &Model<'_>, root: &Path) -> Health {
        let entry = &model.compilation.project.entry;
        let missing_entry = model.compilation.entry().is_none().then(|| {
            let name = entry.strip_prefix(root).unwrap_or(entry).display();
            format!("the entry file `{name}` of the specification does not exist or cannot be read. Restore it, add an index.pi to the root, or set `entry` in piton.config.pi. Nothing else was changed.")
        });
        let found = piton_compile::reach::from_entry_with_imports(model.compilation);
        let reached = model.project_snapshot().declarations.into_keys().filter(|key| match model.decl_by_key(key) {
            Some(piton_query::Decl::Anchor(anchor)) => found.contains(anchor),
            _ => false,
        });
        Health { missing_entry, reached: reached.collect(), errors: crate::grounding::all_errors(model.compilation, root) }
    }

    // piton: Baseline.acknowledge
    /// Refuses an acknowledgement while the specification has an error: a
    /// declaration that does not resolve has no form to acknowledge.
    pub fn permits(&self) -> Result<(), String> {
        if self.errors.is_empty() {
            return Ok(());
        }
        Err(format!("the specification has {} error{}, so nothing can be acknowledged:\n{}", self.errors.len(), if self.errors.len() == 1 { "" } else { "s" }, self.errors.iter().take(8).cloned().collect::<Vec<_>>().join("\n")))
    }
}

impl Baseline {
    pub fn path(root: &Path) -> PathBuf {
        root.join(FILE)
    }

    /// The baseline of a project. `None` when it has none.
    pub fn load(root: &Path) -> Result<Option<Baseline>, String> {
        let path = Baseline::path(root);
        let Some(value) = read_state(&path, VERSION)? else { return Ok(None) };
        if !value.get("declarations").is_some_and(|d| d.is_object()) {
            return Err(fault(&path, Fault::Malformed, "it has no declarations"));
        }
        serde_json::from_value(value).map(Some).map_err(|error| fault(&path, Fault::Malformed, &error.to_string()))
    }

    pub fn new(scope: Scope) -> Baseline {
        Baseline { version: VERSION, note: NOTE.to_string(), scope, declarations: BTreeMap::new(), unconfirmed: BTreeMap::new() }
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf, String> {
        let path = Baseline::path(root);
        let mut written = self.clone();
        written.version = VERSION;
        written.note = NOTE.to_string();
        let text = serde_json::to_string_pretty(&written).map_err(|error| error.to_string())? + "\n";
        piton_source::edit::write(&path, &text)?;
        Ok(path)
    }

    /// The acknowledged content as a snapshot.
    pub fn snapshot(&self) -> SpecSnapshot {
        SpecSnapshot {
            declarations: self
                .declarations
                .iter()
                .map(|(key, entry)| (key.clone(), entry.snapshot.clone()))
                .collect(),
        }
    }

    /// The form that the outstanding work starts from: the acknowledged
    /// content, and the first form of each unconfirmed declaration.
    pub fn origin(&self) -> SpecSnapshot {
        let mut origin = self.snapshot();
        for (key, then) in &self.unconfirmed {
            origin.declarations.entry(key.clone()).or_insert_with(|| then.clone());
        }
        origin
    }

    /// The unconfirmed declarations that did not change since the record
    /// started.
    // piton: Baseline.status
    pub fn unconfirmed(&self, current: &SpecSnapshot) -> Vec<String> {
        let same = |key: &String, then: &DeclSnapshot| current.declarations.get(key).is_some_and(|now| self.scope.tracks(now) && now.fingerprints.resolved == then.fingerprints.resolved);
        self.unconfirmed.iter().filter(|(key, then)| !self.declarations.contains_key(*key) && same(key, then)).map(|(key, _)| key.clone()).collect()
    }

    /// The tracked part of a current snapshot.
    pub fn tracked(&self, current: &SpecSnapshot) -> SpecSnapshot {
        SpecSnapshot {
            declarations: current
                .declarations
                .iter()
                .filter(|(_, snapshot)| self.scope.tracks(snapshot))
                .map(|(key, snapshot)| (key.clone(), snapshot.clone()))
                .collect(),
        }
    }

    /// Compares the baseline with the current specification.
    pub fn report(&self, current: &SpecSnapshot, health: &Health) -> Report {
        let tracked = self.tracked(current);
        let diff = diff::diff(&self.origin(), &tracked);
        let outstanding = diff
            .changes
            .iter()
            .map(|change| Outstanding {
                key: change.key.clone(),
                status: change.status,
                fingerprint: change.fingerprint.clone(),
                acknowledged_at: self.declarations.get(&change.key).and_then(|entry| entry.revision.clone()),
            })
            .collect::<Vec<_>>();
        let unconfirmed = self.unconfirmed(current);
        Report {
            tracked: tracked.declarations.len(),
            implemented: tracked.declarations.len() - outstanding.iter().filter(|o| o.status != Status::Removed).count() - unconfirmed.len(),
            unconfirmed,
            unreached: self.declarations.iter().filter(|(key, entry)| entry.reached && current.declarations.contains_key(*key) && !health.reached.contains(*key)).map(|(key, _)| key.clone()).collect(),
            errors: health.errors.clone(),
            outstanding,
            diff,
        }
    }

    /// Acknowledges declarations. Each request names a key and, when the
    /// caller gives it, the fingerprint that the caller saw. All requests
    /// are checked first; one refusal changes nothing.
    pub fn acknowledge(
        &mut self,
        current: &SpecSnapshot,
        requests: &[(String, Option<String>)],
        revision: Option<String>,
        health: &Health,
    ) -> Result<Vec<String>, String> {
        health.permits()?;
        let mut planned: Vec<(String, Option<DeclSnapshot>)> = Vec::new();
        for (key, expected) in requests {
            match current.declarations.get(key) {
                Some(snapshot) => {
                    if !self.scope.tracks(snapshot) {
                        return Err(format!("{key} is outside the scope of the baseline"));
                    }
                    if let Some(expected) = expected {
                        if *expected != snapshot.fingerprints.resolved {
                            return Err(format!(
                                "{key} changed after you looked at it (you saw {expected}, it is now {}); read the outstanding changes again before acknowledging",
                                snapshot.fingerprints.resolved
                            ));
                        }
                    }
                    planned.push((key.clone(), Some(snapshot.clone())));
                }
                None => match self.declarations.get(key).map(|entry| &entry.snapshot).or_else(|| self.unconfirmed.get(key)) {
                    // A removal: the declaration is gone, and the baseline
                    // still has it.
                    Some(then) => {
                        if let Some(expected) = expected {
                            if *expected != then.fingerprints.resolved {
                                return Err(format!("{key} was removed; its fingerprint is {}, not {expected}", then.fingerprints.resolved));
                            }
                        }
                        planned.push((key.clone(), None));
                    }
                    None => return Err(format!("{key} is not a declaration of this project")),
                },
            }
        }
        let mut done = Vec::new();
        for (key, snapshot) in planned {
            match snapshot {
                Some(snapshot) => {
                    // An unconfirmed declaration becomes implemented.
                    self.unconfirmed.remove(&key);
                    self.declarations.insert(key.clone(), Entry { revision: revision.clone(), reached: health.reached.contains(&key), snapshot });
                    done.push(key);
                }
                None => {
                    self.unconfirmed.remove(&key);
                    self.declarations.remove(&key);
                    done.push(format!("{key} (removal)"));
                }
            }
        }
        Ok(done)
    }
}

/// The revision label for a new acknowledgement.
pub fn revision_label(workspace: &crate::Workspace) -> Option<String> {
    crate::revision::head(workspace).map(|(commit, dirty)| if dirty { format!("{commit}+changes") } else { commit })
}

/// Resolves what a person writes to the keys of a report. The text can be
/// a key, a name, or a key prefix that ends in `/`. Removed declarations resolve through the
/// baseline.
pub fn resolve_targets(model: &Model<'_>, baseline: &Baseline, targets: &[String]) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    for target in targets {
        if target.ends_with('/') {
            let found: Vec<String> = model
                .project_snapshot()
                .declarations
                .into_keys()
                .chain(baseline.declarations.keys().cloned())
                .chain(baseline.unconfirmed.keys().cloned())
                .filter(|key| key.starts_with(target.as_str()))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            if found.is_empty() {
                return Err(format!("no declaration below {target}"));
            }
            keys.extend(found);
            continue;
        }
        if baseline.declarations.contains_key(target) || baseline.unconfirmed.contains_key(target) || model.decl_by_key(target).is_some() {
            keys.push(target.clone());
            continue;
        }
        match model.lookup(target) {
            piton_query::Lookup::Found(entity) => keys.push(model.key(piton_query::Decl::of(&entity))),
            piton_query::Lookup::Ambiguous(found) => {
                let names: Vec<String> = found.iter().map(|e| model.entity_key(e)).collect();
                return Err(format!("`{target}` is ambiguous: {}", names.join(", ")));
            }
            piton_query::Lookup::NotFound(near) => {
                // A removed declaration is only in the baseline.
                let removed: Vec<&String> = baseline
                    .declarations
                    .keys()
                    .chain(baseline.unconfirmed.keys().filter(|key| !baseline.declarations.contains_key(*key)))
                    .filter(|key| key.rsplit_once('#').is_some_and(|(_, name)| name == target))
                    .collect();
                match removed.as_slice() {
                    [one] => keys.push((*one).clone()),
                    _ => {
                        let hint = if near.is_empty() { String::new() } else { format!("; did you mean {}", near.join(", ")) };
                        return Err(format!("no declaration `{target}`{hint}"));
                    }
                }
            }
        }
    }
    keys.sort();
    keys.dedup();
    Ok(keys)
}
