//! Impact analysis: what a set of changes affects.
//!
//! The analysis starts at the declarations that a diff changed directly. It
//! walks the reverse edges of the current dependency graph: inheritance,
//! constraint types, reads, references and embeds. For each declaration
//! that it reaches, it tells the path from a change, and if the resolved
//! value changed too. A reference to a changed declaration does not change
//! the resolved value of the referrer. The analysis still lists the
//! referrer, and says that its resolved value is the same.
//!
//! The analysis knows only declared relations. A relation that only prose
//! states is not visible to it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::Serialize;

use crate::diff::{SpecDiff, Status};
use crate::graph::describe;
use crate::snapshot::SpecSnapshot;
use crate::{Decl, Model};

/// One declaration that a change can affect.
#[derive(Debug, Clone, Serialize)]
pub struct Affected {
    pub key: String,
    /// True when the diff changed the declaration itself.
    pub direct: bool,
    /// The status in the diff, when the diff lists it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    /// True when the resolved value is different from the old snapshot.
    pub resolved_changed: bool,
    /// The resolved properties that changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed_properties: Vec<String>,
    /// The shortest path from a direct change, one edge for each step. It
    /// is empty for a direct change.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub because: Vec<String>,
    pub depth: usize,
}

/// The result of an impact analysis.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Impact {
    pub affected: Vec<Affected>,
    /// Problems that make the relations uncertain, such as names that do
    /// not resolve. Each is `file:line: message`.
    pub uncertain: Vec<String>,
}

/// Analyses the impact of `diff`, from the old snapshot to the current
/// model. `depth` limits the walk.
pub fn analyse(model: &Model<'_>, old: &SpecSnapshot, diff: &SpecDiff, depth: usize) -> Impact {
    let graph = model.graph();
    let mut found: BTreeMap<String, Affected> = BTreeMap::new();
    let mut queue: VecDeque<(Decl, usize, Vec<String>)> = VecDeque::new();
    let mut seen: BTreeSet<Decl> = BTreeSet::new();

    for change in &diff.changes {
        let direct = matches!(change.status, Status::Added | Status::Modified | Status::Removed);
        if direct {
            found.insert(
                change.key.clone(),
                Affected {
                    key: change.key.clone(),
                    direct: true,
                    status: Some(change.status),
                    resolved_changed: true,
                    changed_properties: change.resolved.iter().map(|p| p.name.clone()).collect(),
                    because: Vec::new(),
                    depth: 0,
                },
            );
            if let Some(decl) = model.decl_by_key(&change.key) {
                if seen.insert(decl) {
                    queue.push_back((decl, 0, Vec::new()));
                }
            }
        }
        // A removed declaration has no node in the current graph. The old
        // snapshot names the declarations that depended on it.
        if change.status == Status::Removed {
            for (key, snapshot) in &old.declarations {
                let depended = snapshot
                    .relations
                    .iter()
                    .any(|relation| relation.split_once(' ').is_some_and(|(_, target)| target == change.key || target.starts_with(&format!("{}.", change.key))));
                if !depended {
                    continue;
                }
                if let Some(decl) = model.decl_by_key(key) {
                    let because = vec![format!("{} depended on removed {}", model.name(decl), change.name())];
                    if seen.insert(decl) {
                        queue.push_back((decl, 1, because.clone()));
                    }
                    record(model, old, diff, &mut found, decl, 1, because);
                }
            }
        }
    }

    while let Some((decl, level, path)) = queue.pop_front() {
        if level >= depth {
            continue;
        }
        for edge in graph.dependents_of(decl) {
            let next = edge.from;
            if !seen.insert(next) {
                continue;
            }
            let mut because = path.clone();
            because.push(describe(model, edge, true));
            record(model, old, diff, &mut found, next, level + 1, because.clone());
            queue.push_back((next, level + 1, because));
        }
    }

    let mut affected: Vec<Affected> = found.into_values().collect();
    affected.sort_by(|a, b| {
        b.direct
            .cmp(&a.direct)
            .then(a.depth.cmp(&b.depth))
            .then(b.resolved_changed.cmp(&a.resolved_changed))
            .then(a.key.cmp(&b.key))
    });

    let uncertain = model
        .compilation
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code.starts_with("unresolved") || diagnostic.code.contains("cycle"))
        .map(|diagnostic| {
            let location = model
                .location_of(&diagnostic.file, diagnostic.span)
                .map(|location| location.to_string())
                .unwrap_or_else(|| diagnostic.file.display().to_string());
            format!("{location}: {}", diagnostic.message)
        })
        .collect();
    Impact { affected, uncertain }
}

fn record(
    model: &Model<'_>,
    old: &SpecSnapshot,
    diff: &SpecDiff,
    found: &mut BTreeMap<String, Affected>,
    decl: Decl,
    depth: usize,
    because: Vec<String>,
) {
    let key = model.key(decl);
    if found.contains_key(&key) {
        return;
    }
    let change = diff.get(&key);
    let resolved_changed = match old.declarations.get(&key) {
        Some(snapshot) => snapshot.fingerprints.resolved != model.resolved_fingerprint(decl),
        None => true,
    };
    found.insert(
        key.clone(),
        Affected {
            key,
            direct: false,
            status: change.map(|change| change.status),
            resolved_changed,
            changed_properties: change
                .map(|change| change.resolved.iter().map(|p| p.name.clone()).collect())
                .unwrap_or_default(),
            because,
            depth,
        },
    );
}
