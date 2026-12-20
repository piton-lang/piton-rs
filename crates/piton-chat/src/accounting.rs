//! The accounting of an implementation: which declarations of its scope the
//! implementer claims, and on what grounds.
//!
//! piton: ImplementationLifecycle.accounting
//!
//! The implementer gives one structured result. The harness checks the
//! names, the references and the connection of each declaration with them (see
//! [`crate::connection`]). It does not check that the code realizes each
//! sentence, and no display says so.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::checks::{Outcome, Purpose, Settlement};
use crate::connection::{self, holds_value, Profiles, Region};
use crate::ledger::short;
use crate::workflow::Handoff;

/// The tool of the implementer.
pub const TOOL: &str = "report_implementation";

/// What the implementer says about a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// This handoff changed the files that deliver it.
    Implemented,
    /// The current implementation already has it.
    Satisfied,
    /// Deferred, disputed or blocked.
    Open,
}

/// One place in the current implementation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub path: String,
    /// A symbol of the file, such as a function.
    pub symbol: Option<String>,
    /// A text that the file holds.
    pub contains: Option<String>,
    /// A property of the declaration whose resolved value the file holds.
    pub property: Option<String>,
    /// For a removed declaration: a text that the file no longer holds.
    pub lacks: Option<String>,
}

impl Place {
    fn describe(&self) -> String {
        if let Some(symbol) = &self.symbol {
            return format!("{} (`{symbol}`)", self.path);
        }
        match (&self.contains, &self.property, &self.lacks) {
            (Some(text), ..) => format!("{} (`{}`)", self.path, text.trim()),
            (_, Some(name), _) => format!("{} (the value of {name})", self.path),
            (.., Some(text)) => format!("{} (without `{}`)", self.path, text.trim()),
            _ => self.path.clone(),
        }
    }
}

/// The claim about one declaration. A group gives each of its declarations
/// the same claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub state: State,
    pub explanation: String,
    pub files: Vec<String>,
    pub evidence: Vec<Place>,
    pub check: Option<String>,
}

/// The claims of one handoff, by declaration key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accounting {
    pub claims: BTreeMap<String, Claim>,
}

/// The facts that the claims are checked against.
pub struct Facts<'a> {
    pub root: &'a Path,
    pub handoff: &'a Handoff,
    /// The implementation files whose content differs from the start, also
    /// the ones that are gone.
    pub changed: &'a [String],
    /// The text of a file before its first change, where the harness has it.
    pub originals: &'a BTreeMap<String, Option<String>>,
    pub settlement: &'a Settlement,
    /// True for a path that is no implementation, such as the specification.
    pub guarded: &'a dyn Fn(&str) -> bool,
}

fn clean(path: &str, root: &Path) -> String {
    let path = path.trim();
    let path = path.strip_prefix(&*root.to_string_lossy()).map(|p| p.trim_start_matches('/')).unwrap_or(path);
    path.trim_start_matches("./").to_string()
}

pub(crate) fn is_lock(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.ends_with(".lock") || matches!(name, "package-lock.json" | "pnpm-lock.yaml" | "npm-shrinkwrap.json" | "go.sum")
}

/// True for a document for people, which is no code and no configuration.
pub(crate) fn is_document(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    ["md", "markdown", "txt", "rst", "adoc", "log", "org"].iter().any(|e| name.ends_with(&format!(".{e}"))) || matches!(name.as_str(), "readme" | "changelog" | "notes" | "license")
}

/// The scalar values of a resolved property as text.
fn scalars(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) if !connection::bare(s).is_empty() => out.push(connection::bare(s).to_string()),
        Value::Number(n) => out.push(n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e15).map(|f| format!("{}", f as i64)).unwrap_or_else(|| n.to_string())),
        Value::Bool(b) => out.push(b.to_string()),
        Value::Array(items) => items.iter().for_each(|i| scalars(i, out)),
        Value::Object(map) => map.values().for_each(|i| scalars(i, out)),
        _ => {}
    }
}

/// What the claims of a piece of work come to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub closed: Vec<String>,
    /// The other declarations of the scope, each with its reason.
    pub open: Vec<(String, String)>,
    /// The connection that the harness found for each closed declaration.
    pub grounds: BTreeMap<String, String>,
    /// The files that each closed declaration rests on.
    pub rests: BTreeMap<String, Vec<String>>,
    /// The claims whose references hold and whose connection is missing.
    pub unconnected: Vec<String>,
}

impl Accounting {
    /// Reads a call and adds its claims. A name that is not in the scope, or
    /// one with two claims, refuses the whole call. Returns the keys.
    pub fn add(&mut self, input: &Value, handoff: &Handoff, root: &Path) -> Result<Vec<String>, String> {
        let scope = handoff.keys();
        let groups = input.get("groups").and_then(Value::as_array).filter(|g| !g.is_empty()).ok_or("`groups` is missing or empty. Give groups of declarations, each with a state and an explanation.")?;
        let mut found: BTreeMap<String, Claim> = BTreeMap::new();
        let mut problems: Vec<String> = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
            let list = |key: &str| -> Vec<String> { group.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() };
            let number = index + 1;
            let state = match text(group, "state").as_deref() {
                Some("implemented") => State::Implemented,
                Some("satisfied") => State::Satisfied,
                Some("open") => State::Open,
                other => {
                    problems.push(format!("group {number}: the state `{}` is not implemented, satisfied or open", other.unwrap_or("")));
                    continue;
                }
            };
            let Some(explanation) = text(group, "explanation") else {
                problems.push(format!("group {number} has no explanation"));
                continue;
            };
            let names = list("declarations");
            if names.is_empty() {
                problems.push(format!("group {number} names no declaration"));
            }
            let claim = Claim {
                state,
                explanation,
                files: list("files").iter().map(|f| clean(f, root)).collect(),
                evidence: group
                    .get("evidence")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|place| Place { path: clean(&text(place, "path").unwrap_or_default(), root), symbol: text(place, "symbol"), contains: text(place, "contains"), property: text(place, "property"), lacks: text(place, "lacks") })
                    .collect(),
                check: text(group, "check"),
            };
            for name in names {
                let matches: Vec<&String> = scope.iter().filter(|k| **k == name || short(k) == name).collect();
                match matches.as_slice() {
                    [key] => match found.get(*key) {
                        Some(earlier) if *earlier != claim => problems.push(format!("{} is in two groups with different claims", short(key))),
                        _ => {
                            found.insert((*key).clone(), claim.clone());
                        }
                    },
                    [] => problems.push(format!("{name} is no declaration of this work")),
                    many => problems.push(format!("{name} names more than one declaration; use one of {}", many.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", "))),
                }
            }
        }
        if !problems.is_empty() {
            return Err(format!("{}. Nothing was recorded. The declarations of this work: {}", problems.join("; "), scope.join(", ")));
        }
        let keys = found.keys().cloned().collect();
        self.claims.extend(found);
        Ok(keys)
    }

    /// The declarations of the scope without a claim.
    pub fn missing(&self, handoff: &Handoff) -> Vec<String> {
        handoff.keys().into_iter().filter(|k| !self.claims.contains_key(k)).collect()
    }

    /// The declarations whose claim closes them, and the reason of each
    /// other declaration of the scope.
    // piton: ImplementationLifecycle.acknowledgement
    pub fn settle(&self, facts: &Facts<'_>) -> Settled {
        let keys = facts.handoff.keys();
        let profiles = Profiles::of(&keys, &facts.handoff.snapshot);
        let mut out = Settled::default();
        // The declarations of one group share the cited places.
        let mut groups: Vec<(&Claim, Vec<String>)> = Vec::new();
        for key in &keys {
            match self.claims.get(key) {
                None => {}
                Some(claim) => match groups.iter_mut().find(|(c, _)| *c == claim) {
                    Some((_, members)) => members.push(key.clone()),
                    None => groups.push((claim, vec![key.clone()])),
                },
            }
        }
        let mut reasons: BTreeMap<String, String> = BTreeMap::new();
        for (claim, members) in groups {
            for (key, result) in claim.ground(&members, facts, &profiles) {
                match result {
                    Ok(Ground { by, files }) => {
                        out.grounds.insert(key.clone(), by);
                        out.rests.insert(key, files);
                    }
                    Err(Refusal { why, unconnected }) => {
                        if unconnected {
                            out.unconnected.push(key.clone());
                        }
                        reasons.insert(key, why);
                    }
                }
            }
        }
        for key in keys {
            if out.grounds.contains_key(&key) {
                out.closed.push(key);
            } else {
                let why = reasons.remove(&key).unwrap_or_else(|| "the implementer did not account for it".to_string());
                out.open.push((key, why));
            }
        }
        out
    }

    /// The claims that close, for the report: one line for each group.
    pub fn lines(&self, closed: &[String], grounds: &BTreeMap<String, String>) -> Vec<String> {
        let mut groups: Vec<(&Claim, Vec<&str>)> = Vec::new();
        for key in closed {
            let Some(claim) = self.claims.get(key) else { continue };
            match groups.iter_mut().find(|(c, _)| *c == claim) {
                Some((_, names)) => names.push(short(key)),
                None => groups.push((claim, vec![short(key)])),
            }
        }
        groups
            .into_iter()
            .map(|(claim, names)| {
                let (verb, places) = match claim.state {
                    State::Implemented => ("implemented", claim.files.clone()),
                    _ => ("already satisfied", claim.evidence.iter().map(Place::describe).collect()),
                };
                let check = claim.check.as_ref().map(|c| format!("; check `{c}`")).unwrap_or_default();
                let mut found: Vec<&str> = closed.iter().filter(|k| names.contains(&short(k))).filter_map(|k| grounds.get(k)).map(String::as_str).collect();
                found.sort_unstable();
                found.dedup();
                let more = found.len().saturating_sub(3);
                found.truncate(3);
                let more = if more > 0 { format!("; and {more} more") } else { String::new() };
                let found = if found.is_empty() { String::new() } else { format!("; connection: {}{more}", found.join("; ")) };
                format!("{}: {verb}, {} [{}{check}{found}]", names.join(", "), claim.explanation, places.join(", "))
            })
            .collect()
    }
}

/// Why a claim closes a declaration, and the files that it rests on.
struct Ground {
    by: String,
    files: Vec<String>,
}

struct Refusal {
    why: String,
    /// The references hold, and only the connection is missing.
    unconnected: bool,
}

impl From<String> for Refusal {
    fn from(why: String) -> Refusal {
        Refusal { why, unconnected: false }
    }
}

type Grounded = Vec<(String, Result<Ground, Refusal>)>;

impl Claim {
    /// Whether the grounds of the claim hold on the current files, for each
    /// of its declarations.
    fn ground(&self, members: &[String], facts: &Facts<'_>, profiles: &Profiles) -> Grounded {
        match self.state {
            State::Open => members.iter().map(|k| (k.clone(), Err(format!("left open by the implementer: {}", self.explanation).into()))).collect(),
            State::Implemented => self.delivered(members, facts, profiles),
            State::Satisfied => self.satisfied(members, facts, profiles),
        }
    }

    fn delivered(&self, members: &[String], facts: &Facts<'_>, profiles: &Profiles) -> Grounded {
        let all = |why: String| -> Grounded { members.iter().map(|k| (k.clone(), Err(why.clone().into()))).collect() };
        if self.files.is_empty() {
            return all("`files` names no changed file that delivers it".into());
        }
        let unchanged: Vec<&str> = self.files.iter().filter(|f| !facts.changed.contains(f)).map(String::as_str).collect();
        if !unchanged.is_empty() {
            return all(format!("{} did not change in this work. For behaviour that was there before, use the state satisfied with evidence", unchanged.join(", ")));
        }
        // A test shows no delivered behaviour by itself.
        let code: Vec<&String> = self.files.iter().filter(|f| !is_lock(f) && !is_document(f)).collect();
        let regions: Vec<Region> = code
            .iter()
            .flat_map(|path| {
                let text = std::fs::read(facts.root.join(path)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
                connection::changed_regions(path, facts.originals.get(*path), text.as_deref())
            })
            .filter(|r| !r.is_test)
            .collect();
        let found = connection::connect(profiles, members, &regions);
        let about = |key: &String| {
            let declaration = facts.handoff.snapshot.declarations.get(key).map(|d| format!("{} {}", d.keyword, Value::from(d.resolved.clone())).to_lowercase()).unwrap_or_default();
            let documentation = ["documentation", "readme", "changelog", "user guide", "manual", "tutorial"].iter().any(|w| crate::readiness::holds(&declaration, w) || crate::readiness::holds(short(key), w));
            self.files.iter().find(|f| is_document(f) && (documentation || declaration.contains(&f.rsplit('/').next().unwrap_or(f).to_lowercase()))).cloned()
        };
        members
            .iter()
            .map(|key| {
                let result = if let Some(found) = found.get(key) {
                    // Each code file of the claim counts for what it can break.
                    Ok(Ground { by: format!("{} by {}", found.place, found.by), files: code.iter().map(|f| f.to_string()).collect() })
                } else if let Some(document) = about(key) {
                    Ok(Ground { by: format!("{document}, a document that it asks for"), files: vec![document] })
                } else if code.is_empty() {
                    Err(format!("{} delivers nothing of it: the declaration neither names the file nor is about documentation", self.files.join(", ")).into())
                } else {
                    Err(Refusal { why: connection::missing(key, &regions, &self.files), unconnected: true })
                };
                (key.clone(), result)
            })
            .collect()
    }

    fn satisfied(&self, members: &[String], facts: &Facts<'_>, profiles: &Profiles) -> Grounded {
        let all = |why: String| -> Grounded { members.iter().map(|k| (k.clone(), Err(why.clone().into()))).collect() };
        if self.evidence.is_empty() {
            return all(match &self.check {
                Some(_) => "a check alone does not say where the behaviour is. Name a place in `evidence`, such as the test or the code".into(),
                None => "`evidence` names no place in the current implementation".into(),
            });
        }
        if let Some(check) = &self.check {
            let wanted = crate::checks::parts(check).into_iter().map(|p| p.text()).collect::<Vec<_>>();
            let settlement = facts.settlement;
            let passed = settlement.checks.iter().any(|c| c.purpose == Purpose::Test && c.outcome == Outcome::Passed && c.revision == settlement.revision && (c.command == *check || wanted.contains(&c.command)));
            if !passed {
                return all(format!("`{check}` is no test that passed on the current files"));
            }
        }
        let mut read: BTreeMap<&str, Result<String, String>> = BTreeMap::new();
        for place in &self.evidence {
            read.entry(&place.path).or_insert_with(|| {
                if place.path.is_empty() || (facts.guarded)(&place.path) || Path::new(&place.path).is_absolute() || place.path.split('/').any(|p| p == "..") {
                    return Err(format!("`{}` is no implementation file of the project", place.path));
                }
                std::fs::read(facts.root.join(&place.path)).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|_| format!("{} does not exist", place.path))
            });
        }
        if let Some(Err(why)) = read.values().find(|r| r.is_err()) {
            return all(why.clone());
        }
        let mut regions: Vec<Region> = Vec::new();
        for place in &self.evidence {
            let Some(Ok(text)) = read.get(place.path.as_str()) else { continue };
            if let Some(name) = &place.symbol {
                let found = connection::symbol_regions(&place.path, text, name);
                if found.is_empty() {
                    return all(format!("{} has no symbol `{name}`", place.path));
                }
                regions.extend(found);
            } else if let Some(wanted) = &place.contains {
                if wanted.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
                    return all(format!("`{wanted}` is too short to name a place"));
                }
                if !text.contains(wanted.as_str()) {
                    return all(format!("{} does not hold `{wanted}`", place.path));
                }
                regions.extend(connection::cited_regions(&place.path, text, wanted));
            } else if place.property.is_none() && place.lacks.is_none() {
                return all(format!("the evidence in {} names no symbol, no text and no property", place.path));
            }
        }
        let tested = self.check.is_some();
        if !tested && !regions.is_empty() && regions.iter().all(|r| r.is_test) && self.evidence.iter().all(|p| p.property.is_none() && p.lacks.is_none()) {
            return all(format!("{} is a test, and no passed check of it is named. Name the test command in `check`, or the code", regions[0].describe()));
        }
        regions.retain(|r| !r.is_test || tested);
        let found = connection::connect(profiles, members, &regions);
        members
            .iter()
            .map(|key| {
                let files: Vec<String> = self.evidence.iter().map(|p| p.path.clone()).collect::<BTreeSet<_>>().into_iter().collect();
                // A property and a removal belong to one declaration.
                let mut own: Option<Result<String, String>> = None;
                for place in self.evidence.iter().filter(|p| p.symbol.is_none() && p.contains.is_none()) {
                    let text = read[place.path.as_str()].as_deref().unwrap_or("");
                    match (self.own(key, place, text, facts, profiles), &own) {
                        (Err(why), _) => own = Some(Err(why)),
                        (Ok(_), Some(Err(_))) => {}
                        (Ok(by), _) => own = Some(Ok(by)),
                    }
                }
                let result = match (own, found.get(key)) {
                    (Some(Ok(by)), _) => Ok(Ground { by, files }),
                    (_, Some(found)) => Ok(Ground { by: format!("{} by {}", found.place, found.by), files }),
                    (Some(Err(why)), None) => Err(Refusal { why, unconnected: true }),
                    (None, None) => Err(Refusal { why: connection::missing(key, &regions, &files), unconnected: true }),
                };
                (key.clone(), result)
            })
            .collect()
    }

    /// The grounds that a property or a removal gives to one declaration.
    fn own(&self, key: &str, place: &Place, text: &str, facts: &Facts<'_>, profiles: &Profiles) -> Result<String, String> {
        let declaration = facts.handoff.snapshot.declarations.get(key);
        if let Some(name) = &place.property {
            let name = name.rsplit('.').next().unwrap_or(name);
            let value = declaration.and_then(|d| d.resolved.get(name)).ok_or_else(|| format!("{} has no property {name}", short(key)))?;
            let mut values = Vec::new();
            scalars(value, &mut values);
            if values.is_empty() {
                return Err(format!("the property {name} of {} has no value", short(key)));
            }
            if let Some(absent) = values.iter().find(|v| !holds_value(text, v)) {
                return Err(format!("{} does not hold the value `{absent}` of {name}", place.path));
            }
            // A plain value is in many files. It counts where the code
            // names the property or the declaration.
            let regions: Vec<Region> = values.iter().flat_map(|v| connection::cited_regions(&place.path, text, v)).collect();
            return match connection::connect(profiles, &[key.to_string()], &regions).get(key) {
                Some(found) => Ok(format!("{} by {}", found.place, found.by)),
                None => Err(format!("{} holds the value of {name}, but nothing near it names {name} or {}. Cite the symbol that uses it", place.path, short(key))),
            };
        }
        let gone = place.lacks.as_deref().unwrap_or("");
        if declaration.is_some() {
            return Err(format!("`lacks` is only for a removed declaration, and {} is not removed", short(key)));
        }
        if gone.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
            return Err(format!("`{gone}` is too short to show a removal"));
        }
        if text.contains(gone) {
            return Err(format!("{} still holds `{gone}`", place.path));
        }
        if !connection::names(profiles, key, gone) {
            return Err(format!("`{gone}` has no word of the name {}, so its absence shows nothing", short(key)));
        }
        Ok(format!("{} without `{gone}`", place.path))
    }
}

/// The names of some declarations, for a message.
pub fn names(keys: &[String]) -> String {
    let unique: BTreeSet<&str> = keys.iter().map(|k| short(k)).collect();
    unique.into_iter().collect::<Vec<_>>().join(", ")
}

/// The definition of the tool.
pub fn tool_spec() -> crate::provider::ToolSpec {
    crate::provider::ToolSpec {
        name: TOOL.into(),
        description: "Account for the declarations of this work, once, at the end, before your final message. Give groups; one group can hold many declarations with one explanation, and one file can serve many. Only a declaration that this call closes is recorded as implemented; your final message closes nothing.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "groups": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "declarations": {"type": "array", "items": {"type": "string"}, "description": "Names or keys of declarations of this work."},
                            "state": {"type": "string", "enum": ["implemented", "satisfied", "open"], "description": "implemented: you changed the files that deliver it. satisfied: the current implementation already has it, no edit needed. open: deferred, disputed, blocked or not finished."},
                            "explanation": {"type": "string", "description": "How the files deliver it, how the current implementation satisfies it, or why it is open."},
                            "files": {"type": "array", "items": {"type": "string"}, "description": "For implemented: the files that this work changed, created or deleted and that deliver these declarations: code, configuration, generated values or documentation. Each declaration needs a connection with a changed part: a symbol, a key, a value or terms of it."},
                            "evidence": {"type": "array", "description": "For satisfied: places in the current files.", "items": {"type": "object", "properties": {
                                "path": {"type": "string"},
                                "symbol": {"type": "string", "description": "The function, type or constant that carries the behaviour. Prefer this."},
                                "contains": {"type": "string", "description": "Or an exact text in the file, inside the code or the configuration entry that carries the behaviour. A test counts with its passed command in `check`."},
                                "property": {"type": "string", "description": "Or a property of the declaration whose resolved value the file holds."},
                                "lacks": {"type": "string", "description": "Or, for a removed declaration, a text that the file no longer holds."}},
                                "required": ["path"]}},
                            "check": {"type": "string", "description": "Optional for satisfied: the test command that passed on the current files and covers it. A build does not count."}
                        },
                        "required": ["declarations", "state", "explanation"]
                    }
                }
            },
            "required": ["groups"]
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use piton_query::snapshot::{DeclSnapshot, Fingerprints, SpecSnapshot};

    fn handoff(names: &[&str], removed: &[&str]) -> Handoff {
        let mut snapshot = SpecSnapshot::default();
        for name in names {
            let key = format!("a.pi#{name}");
            let resolved = json!({"size": 12, "text": "Ready to go"}).as_object().unwrap().clone();
            let fingerprints = Fingerprints { declared: "1".into(), resolved: "1".into(), dependencies: String::new() };
            snapshot.declarations.insert(key.clone(), DeclSnapshot { key, keyword: "anchor".into(), is_abstract: false, exported: true, bases: Vec::new(), declared: json!({}), resolved, owners: Default::default(), relations: Vec::new(), fingerprints });
        }
        let changed = names.iter().map(|n| (format!("a.pi#{n}"), "added".to_string())).chain(removed.iter().map(|n| (format!("a.pi#{n}"), "removed".to_string()))).collect();
        Handoff { kind: crate::workflow::Kind::Changes, changed, affected: Vec::new(), governing: Vec::new(), fingerprints: Default::default(), summary: String::new(), task: String::new(), context: String::new(), scope: Vec::new(), state: Default::default(), snapshot }
    }

    fn settle(root: &Path, handoff: &Handoff, changed: &[&str], settlement: &Settlement, groups: Value) -> (Vec<String>, Vec<(String, String)>) {
        let mut accounting = Accounting::default();
        accounting.add(&json!({"groups": groups}), handoff, root).unwrap();
        let changed: Vec<String> = changed.iter().map(|c| c.to_string()).collect();
        let settled = accounting.settle(&Facts { root, handoff, changed: &changed, originals: &Default::default(), settlement, guarded: &|p| p.ends_with(".pi") });
        (settled.closed, settled.open)
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("piton-accounting-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("config")).unwrap();
        std::fs::write(dir.join("config/app.toml"), "size = 12\ntext = \"Ready to go\"\n").unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub const SIZE: u32 = 12;\npub fn ready() -> &'static str { \"Ready to go\" }\n").unwrap();
        dir
    }

    #[test]
    fn a_changed_file_must_be_relevant_and_must_have_changed() {
        let root = dir("changed");
        let work = handoff(&["Size", "Text"], &[]);
        let none = Settlement::default();
        let claim = |file: &str| json!([{"declarations": ["Size", "a.pi#Text"], "state": "implemented", "explanation": "done", "files": [file]}]);
        assert_eq!(settle(&root, &work, &["src/lib.rs"], &none, claim("./src/lib.rs")).0.len(), 2, "one file serves many");
        assert_eq!(settle(&root, &work, &["config/app.toml"], &none, claim("config/app.toml")).0.len(), 2, "configuration counts");
        assert!(settle(&root, &work, &["notes.txt"], &none, claim("src/lib.rs")).0.is_empty(), "it did not change");
        assert!(settle(&root, &work, &["notes.txt"], &none, claim("notes.txt")).0.is_empty(), "a note delivers nothing");
        assert!(settle(&root, &work, &["Cargo.lock"], &none, claim("Cargo.lock")).0.is_empty());
        let documented = handoff(&["Documentation"], &[]);
        assert_eq!(settle(&root, &documented, &["README.md"], &none, json!([{"declarations": ["Documentation"], "state": "implemented", "explanation": "done", "files": ["README.md"]}])).0.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn satisfied_work_needs_a_place_that_exists_now() {
        let root = dir("satisfied");
        let work = handoff(&["Size"], &["Old"]);
        let mut checks = Settlement::default();
        let claim = |extra: Value| {
            let mut group = json!({"declarations": ["Size"], "state": "satisfied", "explanation": "the constant has this value"});
            group.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            json!([group])
        };
        let closes = |checks: &Settlement, extra: Value| settle(&root, &work, &[], checks, claim(extra)).0 == ["a.pi#Size"];
        assert!(closes(&checks, json!({"evidence": [{"path": "src/lib.rs", "contains": "SIZE: u32 = 12"}]})));
        assert!(closes(&checks, json!({"evidence": [{"path": "src/lib.rs", "property": "size"}]})));
        assert!(!closes(&checks, json!({"evidence": [{"path": "src/lib.rs", "contains": "SIZE: u32 = 13"}]})));
        assert!(!closes(&checks, json!({"evidence": [{"path": "src/gone.rs", "contains": "SIZE"}]})));
        assert!(!closes(&checks, json!({"evidence": [{"path": "spec/a.pi", "contains": "size"}]})), "the specification is no evidence");
        assert!(!closes(&checks, json!({"evidence": [{"path": "src/lib.rs"}]})));
        assert!(!closes(&checks, json!({})));
        checks.record(&crate::checks::Finished { command: "cargo build", root: "/p", failed: false, cancelled: false, output: "", statuses: &[], wrote: false, rid: "r1", step: 1 });
        assert!(!closes(&checks, json!({"check": "cargo build"})), "a build alone is no evidence");
        assert!(!closes(&checks, json!({"check": "cargo build", "evidence": [{"path": "src/lib.rs", "property": "size"}]})));
        checks.record(&crate::checks::Finished { command: "cargo test size", root: "/p", failed: false, cancelled: false, output: "", statuses: &[], wrote: false, rid: "r2", step: 2 });
        assert!(closes(&checks, json!({"check": "cargo test size", "evidence": [{"path": "src/lib.rs", "property": "size"}]})));
        checks.revision += 1;
        assert!(!closes(&checks, json!({"check": "cargo test size", "evidence": [{"path": "src/lib.rs", "property": "size"}]})), "the test is older than the files");
        // A removal that was already done.
        let gone = |text: &str| settle(&root, &work, &[], &checks, json!([{"declarations": ["Old"], "state": "satisfied", "explanation": "the old mode is gone", "evidence": [{"path": "src/lib.rs", "lacks": text}]}])).0;
        assert_eq!(gone("old_mode"), ["a.pi#Old"]);
        assert!(gone("ready()").is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_wrong_name_or_two_claims_refuse_the_call() {
        let work = handoff(&["Size", "Text"], &[]);
        let root = Path::new("/p");
        let mut accounting = Accounting::default();
        let group = |names: Value, state: &str| json!({"declarations": names, "state": state, "explanation": "x y z"});
        for (groups, why) in [
            (json!([group(json!(["Size"]), "open"), group(json!(["Nope"]), "open")]), "Nope is no declaration"),
            (json!([group(json!(["Size"]), "open"), group(json!(["a.pi#Size"]), "implemented")]), "two groups"),
            (json!([group(json!(["Size"]), "finished")]), "is not implemented, satisfied or open"),
            (json!([]), "missing or empty"),
        ] {
            let error = accounting.add(&json!({"groups": groups}), &work, root).unwrap_err();
            assert!(error.contains(why), "{error}");
            assert!(accounting.claims.is_empty());
        }
        accounting.add(&json!({"groups": [group(json!(["Size"]), "open")]}), &work, root).unwrap();
        assert_eq!(accounting.missing(&work), ["a.pi#Text"]);
        // A later call replaces only what it names.
        accounting.add(&json!({"groups": [group(json!(["Text"]), "open")]}), &work, root).unwrap();
        assert_eq!(accounting.claims.len(), 2);
    }
}
