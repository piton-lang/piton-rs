//! Structural differences between two snapshots.
//!
//! The diff compares declarations by key. It never compares generated
//! Markdown. A declaration is:
//!
//! - `added` or `removed` when only one side has its key;
//! - `modified` when the text that it writes itself changed (its declared
//!   fingerprint);
//! - `affected` when its own text is the same but its resolved value
//!   changed. A base or an embedded anchor caused the change.
//!
//! The diff does not infer that a removed and an added declaration are one
//! renamed declaration. When their declared content is identical, it says
//! that a rename is possible, and keeps them as two changes.

use serde::Serialize;
use serde_json::{Map, Value as Json};

use crate::snapshot::{DeclSnapshot, SpecSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Added,
    Removed,
    Modified,
    Affected,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Added => "added",
            Status::Removed => "removed",
            Status::Modified => "modified",
            Status::Affected => "affected",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Removed,
    Changed,
}

/// One changed property.
#[derive(Debug, Clone, Serialize)]
pub struct PropertyChange {
    pub name: String,
    pub kind: Kind,
    /// What changed: `prose`, `list`, `expression`, `constraint`,
    /// `structure` or `value`.
    pub aspect: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Json>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Json>,
    /// For a resolved change, the key of the anchor that writes the new
    /// value. It is empty when the declaration writes the value itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// One change of the header line.
#[derive(Debug, Clone, Serialize)]
pub struct HeaderChange {
    /// `keyword`, `abstract`, `exported`, `alias` or `extends`.
    pub field: String,
    pub before: Json,
    pub after: Json,
}

/// One changed declaration.
#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub key: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub header: Vec<HeaderChange>,
    /// Changes of the properties that the declaration writes itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declared: Vec<PropertyChange>,
    /// Changes of the final, resolved properties.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resolved: Vec<PropertyChange>,
    /// Dependencies that the change added or removed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relations_added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relations_removed: Vec<String>,
    /// A declaration on the other side with identical declared content.
    /// The diff does not assume that the two are one declaration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub possible_rename: Option<String>,
    /// The fingerprints after the change, or before it for a removal.
    pub fingerprint: String,
}

impl Change {
    pub fn name(&self) -> &str {
        self.key.rsplit_once('#').map_or(self.key.as_str(), |(_, name)| name)
    }
}

/// The differences between two snapshots.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SpecDiff {
    pub changes: Vec<Change>,
    /// The number of declarations that did not change.
    pub unchanged: usize,
}

impl SpecDiff {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn count(&self, status: Status) -> usize {
        self.changes.iter().filter(|change| change.status == status).count()
    }

    pub fn get(&self, key: &str) -> Option<&Change> {
        self.changes.iter().find(|change| change.key == key)
    }
}

/// Compares two snapshots. The result is in key order.
pub fn diff(before: &SpecSnapshot, after: &SpecSnapshot) -> SpecDiff {
    let mut out = SpecDiff::default();
    let mut keys: Vec<&String> = before.declarations.keys().chain(after.declarations.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        match (before.declarations.get(key), after.declarations.get(key)) {
            (None, Some(new)) => out.changes.push(added(new)),
            (Some(old), None) => out.changes.push(removed(old)),
            (Some(old), Some(new)) => match compare(old, new) {
                Some(change) => out.changes.push(change),
                None => out.unchanged += 1,
            },
            (None, None) => {}
        }
    }
    // A removed and an added declaration with the same content and kind
    // can be a rename. The diff tells this, and decides nothing.
    let removed: Vec<(String, String, String)> = out
        .changes
        .iter()
        .filter(|change| change.status == Status::Removed)
        .filter_map(|change| before.declarations.get(&change.key))
        .map(|old| (old.key.clone(), old.keyword.clone(), old.fingerprints.declared.clone()))
        .collect();
    let added: Vec<(String, String, String)> = out
        .changes
        .iter()
        .filter(|change| change.status == Status::Added)
        .filter_map(|change| after.declarations.get(&change.key))
        .map(|new| (new.key.clone(), new.keyword.clone(), new.fingerprints.declared.clone()))
        .collect();
    for (old_key, old_keyword, old_print) in &removed {
        let matches: Vec<&(String, String, String)> = added
            .iter()
            .filter(|(_, keyword, print)| keyword == old_keyword && print == old_print)
            .collect();
        if let [(new_key, _, _)] = matches.as_slice() {
            for change in out.changes.iter_mut() {
                if change.key == *old_key {
                    change.possible_rename = Some(new_key.clone());
                } else if change.key == *new_key {
                    change.possible_rename = Some(old_key.clone());
                }
            }
        }
    }
    out
}

fn added(new: &DeclSnapshot) -> Change {
    Change {
        key: new.key.clone(),
        status: Status::Added,
        header: Vec::new(),
        declared: Vec::new(),
        resolved: Vec::new(),
        relations_added: Vec::new(),
        relations_removed: Vec::new(),
        possible_rename: None,
        fingerprint: new.fingerprints.resolved.clone(),
    }
}

fn removed(old: &DeclSnapshot) -> Change {
    Change {
        status: Status::Removed,
        fingerprint: old.fingerprints.resolved.clone(),
        ..added(old)
    }
}

/// The change of one declaration, or `None` when it did not change.
pub fn compare(old: &DeclSnapshot, new: &DeclSnapshot) -> Option<Change> {
    let declared_changed = old.fingerprints.declared != new.fingerprints.declared;
    let resolved_changed = old.fingerprints.resolved != new.fingerprints.resolved;
    if !declared_changed && !resolved_changed {
        return None;
    }
    let mut change = Change {
        status: if declared_changed { Status::Modified } else { Status::Affected },
        ..added(new)
    };
    if declared_changed {
        change.header = header_changes(&old.declared, &new.declared);
        change.declared = declared_changes(&old.declared, &new.declared);
    }
    change.resolved = resolved_changes(old, new);
    change.relations_added = new.relations.iter().filter(|r| !old.relations.contains(r)).cloned().collect();
    change.relations_removed = old.relations.iter().filter(|r| !new.relations.contains(r)).cloned().collect();
    Some(change)
}

fn header_changes(old: &Json, new: &Json) -> Vec<HeaderChange> {
    let mut out = Vec::new();
    for field in ["keyword", "abstract", "exported", "alias", "extends", "constraints"] {
        let before = old.get("header").and_then(|h| h.get(field)).or_else(|| old.get(field));
        let after = new.get("header").and_then(|h| h.get(field)).or_else(|| new.get(field));
        if before != after {
            out.push(HeaderChange {
                field: field.to_string(),
                before: before.cloned().unwrap_or(Json::Null),
                after: after.cloned().unwrap_or(Json::Null),
            });
        }
    }
    out
}

fn declared_changes(old: &Json, new: &Json) -> Vec<PropertyChange> {
    let empty = Map::new();
    let before = old.get("properties").and_then(Json::as_object).unwrap_or(&empty);
    let after = new.get("properties").and_then(Json::as_object).unwrap_or(&empty);
    // A variable has no properties. Its value is the one part.
    if before.is_empty() && after.is_empty() {
        if old.get("value") != new.get("value") {
            return vec![PropertyChange {
                name: "value".into(),
                kind: Kind::Changed,
                aspect: aspect(old.get("value"), new.get("value")),
                before: old.get("value").cloned(),
                after: new.get("value").cloned(),
                from: None,
            }];
        }
        return Vec::new();
    }
    property_changes(before, after, |_, _| None)
}

fn resolved_changes(old: &DeclSnapshot, new: &DeclSnapshot) -> Vec<PropertyChange> {
    let mut changes = property_changes(&old.resolved, &new.resolved, |name, _| {
        new.owners.get(name).filter(|owner| **owner != new.key).cloned()
    });
    for change in &mut changes {
        if change.kind == Kind::Removed {
            change.from = old.owners.get(&change.name).filter(|owner| **owner != old.key).cloned();
        }
    }
    changes
}

fn property_changes(
    before: &Map<String, Json>,
    after: &Map<String, Json>,
    owner: impl Fn(&str, &Json) -> Option<String>,
) -> Vec<PropertyChange> {
    let mut out = Vec::new();
    for (name, old) in before {
        match after.get(name) {
            None => out.push(PropertyChange {
                name: name.clone(),
                kind: Kind::Removed,
                aspect: aspect(Some(old), None),
                before: Some(old.clone()),
                after: None,
                from: None,
            }),
            Some(new) if new != old => out.push(PropertyChange {
                name: name.clone(),
                kind: Kind::Changed,
                aspect: aspect(Some(old), Some(new)),
                before: Some(old.clone()),
                after: Some(new.clone()),
                from: owner(name, new),
            }),
            Some(_) => {}
        }
    }
    for (name, new) in after {
        if !before.contains_key(name) {
            out.push(PropertyChange {
                name: name.clone(),
                kind: Kind::Added,
                aspect: aspect(None, Some(new)),
                before: None,
                after: Some(new.clone()),
                from: owner(name, new),
            });
        }
    }
    out
}

/// What kind of content differs between two canonical values.
fn aspect(old: Option<&Json>, new: Option<&Json>) -> String {
    let constraints = |value: Option<&Json>| value.and_then(|v| v.get("constraints")).cloned();
    if old.is_some() && new.is_some() && constraints(old) != constraints(new) {
        return "constraint".into();
    }
    let inner = |value: Option<&Json>| -> Option<Json> {
        let value = value?;
        Some(value.get("value").cloned().unwrap_or_else(|| value.clone()))
    };
    let (old, new) = (inner(old), inner(new));
    let kinds = |value: &Option<Json>| -> Vec<&'static str> {
        let mut out = Vec::new();
        if let Some(value) = value {
            collect_kinds(value, &mut out);
        }
        out
    };
    let (a, b) = (kinds(&old), kinds(&new));
    if a == b && a.len() == 1 {
        return a[0].to_string();
    }
    if a.iter().chain(&b).all(|kind| *kind == "prose") {
        return "prose".into();
    }
    if a.contains(&"expression") || b.contains(&"expression") {
        return "expression".into();
    }
    if a.iter().chain(&b).any(|kind| *kind == "list") {
        return "list".into();
    }
    "structure".into()
}

fn collect_kinds(value: &Json, out: &mut Vec<&'static str>) {
    let push = |out: &mut Vec<&'static str>, kind: &'static str| {
        if !out.contains(&kind) {
            out.push(kind);
        }
    };
    match value {
        Json::String(text) => {
            if text.contains('{') {
                push(out, "expression");
            } else {
                push(out, "prose");
            }
        }
        Json::Array(_) => push(out, "list"),
        Json::Object(map) => {
            if let Some(Json::Array(parts)) = map.get("parts") {
                for part in parts {
                    collect_kinds(part, out);
                }
            } else if map.contains_key("prose") {
                collect_kinds(&map["prose"], out);
            } else if map.contains_key("item") || map.contains_key("list") {
                push(out, "list");
            } else if map.contains_key("merge") || map.contains_key("$embeds") || map.contains_key("$ref") {
                push(out, "expression");
            } else if map.contains_key("escape") {
                push(out, "prose");
            } else {
                push(out, "structure");
            }
        }
        _ => push(out, "value"),
    }
}
