//! The evidence of an adoption: which places of the code have the behaviour
//! of which declarations.
//!
//! piton: ImplementationLifecycle.grounding
//!
//! The author of an import names declarations and places. The harness checks
//! the names, the places and the connection of each declaration with them
//! (see [`crate::connection`]). It does not check that the code realizes
//! each sentence, and no display says so.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use piton_query::snapshot::SpecSnapshot;
use serde_json::Value;

use crate::connection::{self, holds_value, Profiles, Region};
use crate::ledger::short;

/// One cited place of the code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    /// A symbol of the file, such as a function.
    pub symbol: Option<String>,
    /// A text that the file holds.
    pub contains: Option<String>,
    /// A property of the declaration whose resolved value the file holds.
    pub property: Option<String>,
}

/// The claims of one adoption: the places of each declaration, by key.
#[derive(Debug, Clone, Default)]
pub struct Claims {
    pub places: BTreeMap<String, Vec<Place>>,
}

/// What the claims come to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settled {
    pub closed: Vec<String>,
    /// The other declarations of the claims, each with its reason.
    pub open: Vec<(String, String)>,
    /// The connection that the harness found for each closed declaration.
    pub grounds: BTreeMap<String, String>,
}

fn clean(path: &str, root: &Path) -> String {
    let path = path.trim();
    let path = path.strip_prefix(&*root.to_string_lossy()).map(|p| p.trim_start_matches('/')).unwrap_or(path);
    path.trim_start_matches("./").to_string()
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

impl Claims {
    /// Reads the groups of a call. A name that the specification does not
    /// have, or one with two claims, refuses the whole call.
    pub fn read(input: &Value, snapshot: &SpecSnapshot, root: &Path) -> Result<Claims, String> {
        let groups = input.get("groups").and_then(Value::as_array).filter(|g| !g.is_empty()).ok_or("`groups` is missing or empty. Give groups of declarations, each with an explanation and evidence.")?;
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let mut places: BTreeMap<String, Vec<Place>> = BTreeMap::new();
        let mut problems: Vec<String> = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            let number = index + 1;
            if text(group, "explanation").is_none() {
                problems.push(format!("group {number} has no explanation"));
                continue;
            }
            let names: Vec<&str> = group.get("declarations").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            if names.is_empty() {
                problems.push(format!("group {number} names no declaration"));
            }
            let evidence: Vec<Place> = group
                .get("evidence")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|place| Place { path: clean(&text(place, "path").unwrap_or_default(), root), symbol: text(place, "symbol"), contains: text(place, "contains"), property: text(place, "property") })
                .collect();
            for name in names {
                let matches: Vec<&String> = snapshot.declarations.keys().filter(|k| *k == name || short(k) == name).collect();
                match matches.as_slice() {
                    [key] => match places.get(*key) {
                        Some(earlier) if *earlier != evidence => problems.push(format!("{} is in two groups with different evidence", short(key))),
                        _ => {
                            places.insert((*key).clone(), evidence.clone());
                        }
                    },
                    [] => problems.push(format!("{name} is no declaration of the specification")),
                    many => problems.push(format!("{name} names more than one declaration; use one of {}", many.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", "))),
                }
            }
        }
        if problems.is_empty() {
            Ok(Claims { places })
        } else {
            Err(format!("{}. Nothing was recorded", problems.join("; ")))
        }
    }

    /// The declarations whose places have a connection with them, and the
    /// reason of each other one. `guarded` is true for a path that is no
    /// implementation.
    pub fn settle(&self, snapshot: &SpecSnapshot, root: &Path, guarded: &dyn Fn(&str) -> bool) -> Settled {
        let keys: Vec<String> = snapshot.declarations.keys().cloned().collect();
        let profiles = Profiles::of(&keys, snapshot);
        // The declarations of one group share the cited places.
        let mut groups: Vec<(&Vec<Place>, Vec<String>)> = Vec::new();
        for (key, places) in &self.places {
            match groups.iter_mut().find(|(p, _)| *p == places) {
                Some((_, members)) => members.push(key.clone()),
                None => groups.push((places, vec![key.clone()])),
            }
        }
        let mut out = Settled::default();
        for (places, members) in groups {
            for (key, result) in ground(places, &members, snapshot, &profiles, root, guarded) {
                match result {
                    Ok(by) => {
                        out.grounds.insert(key.clone(), by);
                        out.closed.push(key);
                    }
                    Err(why) => out.open.push((key, why)),
                }
            }
        }
        out.closed.sort();
        out.open.sort();
        out
    }
}

/// The connection of each member of a group with the places, or why it has
/// none.
fn ground(evidence: &[Place], members: &[String], snapshot: &SpecSnapshot, profiles: &Profiles, root: &Path, guarded: &dyn Fn(&str) -> bool) -> Vec<(String, Result<String, String>)> {
    let all = |why: String| -> Vec<(String, Result<String, String>)> { members.iter().map(|k| (k.clone(), Err(why.clone()))).collect() };
    if evidence.is_empty() {
        return all("`evidence` names no place in the current implementation".into());
    }
    let mut read: BTreeMap<&str, String> = BTreeMap::new();
    for place in evidence {
        if place.path.is_empty() || guarded(&place.path) || Path::new(&place.path).is_absolute() || place.path.split('/').any(|p| p == "..") {
            return all(format!("`{}` is no implementation file of the project", place.path));
        }
        match std::fs::read(root.join(&place.path)) {
            Ok(bytes) => read.insert(&place.path, String::from_utf8_lossy(&bytes).into_owned()),
            Err(_) => return all(format!("{} does not exist", place.path)),
        };
    }
    let mut regions: Vec<Region> = Vec::new();
    for place in evidence {
        let text = &read[place.path.as_str()];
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
        } else if place.property.is_none() {
            return all(format!("the evidence in {} names no symbol, no text and no property", place.path));
        }
    }
    // A test shows what it checks, not where the behaviour is.
    if !regions.is_empty() && regions.iter().all(|r| r.is_test) && evidence.iter().all(|p| p.property.is_none()) {
        return all(format!("{} is a test. Name the code", regions[0].describe()));
    }
    regions.retain(|r| !r.is_test);
    let found = connection::connect(profiles, members, &regions);
    members
        .iter()
        .map(|key| {
            // A property belongs to one declaration.
            let mut own: Option<Result<String, String>> = None;
            for place in evidence.iter().filter(|p| p.symbol.is_none() && p.contains.is_none()) {
                let result = property(key, place, &read[place.path.as_str()], snapshot, profiles);
                if result.is_err() || !matches!(own, Some(Err(_))) {
                    own = Some(result);
                }
            }
            let result = match (own, found.get(key)) {
                (Some(Ok(by)), _) => Ok(by),
                (_, Some(found)) => Ok(format!("{} by {}", found.place, found.by)),
                (Some(Err(why)), None) => Err(why),
                (None, None) => {
                    let files: Vec<String> = evidence.iter().map(|p| p.path.clone()).collect::<BTreeSet<_>>().into_iter().collect();
                    Err(connection::missing(key, &regions, &files))
                }
            };
            (key.clone(), result)
        })
        .collect()
}

/// The connection that the value of a property gives to one declaration.
fn property(key: &str, place: &Place, text: &str, snapshot: &SpecSnapshot, profiles: &Profiles) -> Result<String, String> {
    let name = place.property.as_deref().unwrap_or("");
    let name = name.rsplit('.').next().unwrap_or(name);
    let value = snapshot.declarations.get(key).and_then(|d| d.resolved.get(name)).ok_or_else(|| format!("{} has no property {name}", short(key)))?;
    let mut values = Vec::new();
    scalars(value, &mut values);
    if values.is_empty() {
        return Err(format!("the property {name} of {} has no value", short(key)));
    }
    if let Some(absent) = values.iter().find(|v| !holds_value(text, v)) {
        return Err(format!("{} does not hold the value `{absent}` of {name}", place.path));
    }
    // A plain value is in many files. It counts where the code names the
    // property or the declaration.
    let regions: Vec<Region> = values.iter().flat_map(|v| connection::cited_regions(&place.path, text, v)).collect();
    match connection::connect(profiles, &[key.to_string()], &regions).get(key) {
        Some(found) => Ok(format!("{} by {}", found.place, found.by)),
        None => Err(format!("{} holds the value of {name}, but nothing near it names {name} or {}. Cite the symbol that uses it", place.path, short(key))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use piton_query::snapshot::{DeclSnapshot, Fingerprints};
    use serde_json::json;

    fn snapshot(names: &[&str]) -> SpecSnapshot {
        let mut snapshot = SpecSnapshot::default();
        for name in names {
            let key = format!("a.pi#{name}");
            let resolved = json!({"size": 12, "text": "Ready to go"}).as_object().unwrap().clone();
            let fingerprints = Fingerprints { declared: "1".into(), resolved: "1".into(), dependencies: String::new() };
            snapshot.declarations.insert(key.clone(), DeclSnapshot { key, keyword: "anchor".into(), is_abstract: false, exported: true, bases: Vec::new(), declared: json!({}), resolved, owners: Default::default(), relations: Vec::new(), fingerprints });
        }
        snapshot
    }

    fn closes(root: &Path, snapshot: &SpecSnapshot, evidence: Value) -> Vec<String> {
        let input = json!({"groups": [{"declarations": ["Size"], "explanation": "the constant has this value", "evidence": evidence}]});
        Claims::read(&input, snapshot, root).unwrap().settle(snapshot, root, &|p| p.ends_with(".pi")).closed
    }

    #[test]
    fn a_claim_needs_a_place_that_exists_and_has_a_connection() {
        let root = std::env::temp_dir().join(format!("piton-adoption-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("tests")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub const SIZE: u32 = 12;\npub fn ready() -> &'static str { \"Ready to go\" }\npub fn wind() -> u8 { 1 }\n").unwrap();
        std::fs::write(root.join("tests/size.rs"), "fn size() { assert_eq!(SIZE, 12); }\n").unwrap();
        let spec = snapshot(&["Size", "Text"]);
        let good = ["a.pi#Size".to_string()];
        assert_eq!(closes(&root, &spec, json!([{"path": "src/lib.rs", "contains": "SIZE: u32 = 12"}])), good);
        assert_eq!(closes(&root, &spec, json!([{"path": "./src/lib.rs", "property": "size"}])), good);
        for evidence in [
            json!([]),
            json!([{"path": "src/lib.rs"}]),
            json!([{"path": "src/lib.rs", "contains": "SIZE: u32 = 13"}]),
            json!([{"path": "src/gone.rs", "contains": "SIZE"}]),
            json!([{"path": "spec/a.pi", "contains": "size"}]),
            json!([{"path": "tests/size.rs", "symbol": "size"}]),
            json!([{"path": "src/lib.rs", "symbol": "wind"}]),
        ] {
            assert!(closes(&root, &spec, evidence.clone()).is_empty(), "{evidence}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_wrong_name_or_two_claims_refuse_the_call() {
        let spec = snapshot(&["Size", "Text"]);
        let group = |names: Value, path: &str| json!({"declarations": names, "explanation": "x", "evidence": [{"path": path, "contains": "abc"}]});
        for (groups, why) in [
            (json!([group(json!(["Size"]), "a"), group(json!(["Nope"]), "a")]), "Nope is no declaration"),
            (json!([group(json!(["Size"]), "a"), group(json!(["a.pi#Size"]), "b")]), "two groups"),
            (json!([]), "missing or empty"),
        ] {
            let error = Claims::read(&json!({"groups": groups}), &spec, Path::new("/p")).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }
}
