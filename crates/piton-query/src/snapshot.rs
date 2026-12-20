//! Snapshots: the semantic content of declarations as plain data.
//!
//! A diff compares two snapshots. A snapshot comes from a live compilation,
//! or from a file, such as the implementation baseline. Thus one diff
//! works for a git revision, a directory and a baseline.

use std::collections::BTreeMap;

use piton_compile::slice::Relation;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::{canon, Decl, Model};

/// The fingerprints of one declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Fingerprints {
    pub declared: String,
    pub resolved: String,
    pub dependencies: String,
}

/// The semantic content of one declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeclSnapshot {
    pub key: String,
    /// `anchor`, a user keyword, or `variable`.
    pub keyword: String,
    #[serde(rename = "abstract", default)]
    pub is_abstract: bool,
    #[serde(default)]
    pub exported: bool,
    /// The keys of the bases, in inheritance order.
    #[serde(default)]
    pub bases: Vec<String>,
    /// The declared form (see [`canon::declared`]).
    pub declared: Json,
    /// Each resolved property in canonical form, in output order.
    #[serde(default)]
    pub resolved: Map<String, Json>,
    /// The key of the anchor that writes each resolved property.
    #[serde(default)]
    pub owners: BTreeMap<String, String>,
    /// The direct dependencies: `relation key[.property]`, sorted.
    #[serde(default)]
    pub relations: Vec<String>,
    pub fingerprints: Fingerprints,
}

/// The snapshots of a set of declarations, by key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpecSnapshot {
    pub declarations: BTreeMap<String, DeclSnapshot>,
}

impl<'c> Model<'c> {
    /// The snapshot of one declaration.
    pub fn snapshot(&self, decl: Decl) -> DeclSnapshot {
        let store = self.compilation.store();
        let (keyword, is_abstract, exported, bases, resolved, owners) = match decl {
            Decl::Anchor(anchor) => {
                let def = store.anchor(anchor);
                let owners = def
                    .slots
                    .iter()
                    .map(|(name, slot)| (name.clone(), self.key(Decl::Anchor(slot.owner))))
                    .collect();
                (
                    def.keyword.clone(),
                    def.is_abstract,
                    def.exported,
                    def.bases.iter().map(|base| self.key(Decl::Anchor(*base))).collect(),
                    canon::resolved_properties(self, anchor),
                    owners,
                )
            }
            Decl::Variable(variable) => {
                let def = store.variable(variable);
                let mut resolved = Map::new();
                resolved.insert(
                    "value".into(),
                    canon::value(self, def.value.as_ref().unwrap_or(&piton_core::Value::Null)),
                );
                ("variable".to_string(), false, def.exported, Vec::new(), resolved, BTreeMap::new())
            }
        };
        let mut relations: Vec<String> = self
            .graph()
            .dependencies_of(decl)
            .iter()
            .map(|edge| {
                let mut target = self.key(edge.to);
                if let Some(property) = &edge.target {
                    target = format!("{target}.{property}");
                }
                format!("{} {target}", relation_word(edge.relation))
            })
            .collect();
        relations.sort();
        relations.dedup();
        DeclSnapshot {
            key: self.key(decl),
            keyword,
            is_abstract,
            exported,
            bases,
            declared: canon::declared(self, decl),
            resolved,
            owners,
            relations,
            fingerprints: Fingerprints {
                declared: self.declared_fingerprint(decl),
                resolved: self.resolved_fingerprint(decl),
                dependencies: self.dependency_fingerprint(decl),
            },
        }
    }

    /// The snapshot of each declaration of the project itself: anchors and
    /// variables, not packages and not guidance.
    pub fn project_snapshot(&self) -> SpecSnapshot {
        let mut out = SpecSnapshot::default();
        for decl in self.all() {
            if self.source(decl) != crate::DeclSource::Project || self.is_guidance(decl) {
                continue;
            }
            let snapshot = self.snapshot(decl);
            out.declarations.insert(snapshot.key.clone(), snapshot);
        }
        out
    }
}

pub fn relation_word(relation: Relation) -> &'static str {
    relation.as_str()
}
