//! The provenance of resolved properties.
//!
//! A resolved anchor has the properties of all its bases and its own
//! properties. For each property, this module tells the source of the
//! value. The source is the anchor itself, a base, or an override of a base. It also tells
//! which declarations the value embeds, reads and refers to. Thus an agent
//! knows why a requirement applies without a walk of the chain itself.

use piton_compile::slice::Relation;
use piton_core::{AnchorId, Value};
use serde::Serialize;

use crate::{Decl, Location, Model};

/// Where the value of one property comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Origin {
    /// The anchor writes the property, and no base declares it.
    Declared,
    /// The anchor writes the property, and a base also declares it. The
    /// list names those bases, nearest first.
    Override { overrides: Vec<String> },
    /// The anchor writes a value for a property that an abstract base
    /// requires.
    Implements { requirement: String },
    /// A base gives the value. `from` is the key of that base.
    Inherited { from: String },
    /// An abstract slot with no value. The anchor itself is abstract.
    Required { from: String },
}

/// One resolved property with its provenance.
#[derive(Debug, Clone, Serialize)]
pub struct PropertyInfo {
    pub name: String,
    /// The resolved value, as readable text.
    pub value: String,
    /// The resolved value in canonical JSON.
    pub canonical: serde_json::Value,
    pub origin: Origin,
    /// The key of the anchor whose body writes the value.
    pub owner: String,
    pub constraints: Vec<String>,
    pub location: Option<Location>,
    /// The declarations that the value embeds, reads or refers to, as
    /// `relation key` pairs.
    pub uses: Vec<(String, String)>,
}

impl<'c> Model<'c> {
    /// Each resolved property of an anchor with its provenance, in output
    /// order. Abstract slots without a value come last.
    pub fn properties(&self, anchor: AnchorId) -> Vec<PropertyInfo> {
        let def = self.compilation.store().anchor(anchor);
        let mut out: Vec<PropertyInfo> = Vec::new();
        for name in def.slots.keys() {
            if let Some(info) = self.property(anchor, name) {
                out.push(info);
            }
        }
        // The resolved order is the output order. The slots keep it too,
        // but a value that the evaluator dropped has no output.
        let order: Vec<&String> = def.properties.keys().collect();
        out.sort_by_key(|info| order.iter().position(|name| **name == info.name).unwrap_or(usize::MAX));
        out
    }

    /// One resolved property with its provenance.
    pub fn property(&self, anchor: AnchorId, name: &str) -> Option<PropertyInfo> {
        let store = self.compilation.store();
        let def = store.anchor(anchor);
        let slot = def.slots.get(name)?;
        let owner = slot.owner;
        // The bases that write the property themselves, nearest first.
        let declaring: Vec<AnchorId> = store
            .base_chain(anchor)
            .into_iter()
            .rev()
            .filter(|base| *base != anchor)
            .filter(|base| store.anchor(*base).slots.get(name).is_some_and(|slot| slot.owner == *base))
            .collect();
        let origin = if owner == anchor {
            if !slot.has_value {
                Origin::Required { from: self.key(Decl::Anchor(anchor)) }
            } else if declaring.is_empty() {
                Origin::Declared
            } else if declaring
                .iter()
                .all(|base| store.anchor(*base).slots.get(name).is_some_and(|slot| !slot.has_value))
            {
                Origin::Implements { requirement: self.key(Decl::Anchor(declaring[0])) }
            } else {
                Origin::Override {
                    overrides: declaring.iter().map(|base| self.key(Decl::Anchor(*base))).collect(),
                }
            }
        } else if !slot.has_value {
            Origin::Required { from: self.key(Decl::Anchor(owner)) }
        } else {
            Origin::Inherited { from: self.key(Decl::Anchor(owner)) }
        };
        let value = def.properties.get(name).cloned().unwrap_or(Value::Null);
        let uses = self
            .graph()
            .dependencies_of(Decl::Anchor(anchor))
            .iter()
            .filter(|edge| edge.via.as_deref() == Some(name) && edge.relation != Relation::Inherits)
            .map(|edge| {
                let mut key = self.key(edge.to);
                if let Some(target) = &edge.target {
                    key = format!("{key}.{target}");
                }
                (crate::graph::verb(edge.relation).to_string(), key)
            })
            .collect();
        Some(PropertyInfo {
            name: name.to_string(),
            value: if slot.has_value { self.display_value(&value) } else { String::new() },
            canonical: crate::canon::value(self, &value),
            origin,
            owner: self.key(Decl::Anchor(owner)),
            constraints: slot.constraints.iter().map(piton_compile::eval::constraint_label).collect(),
            location: self.property_location(owner, name),
            uses,
        })
    }

    /// The anchors whose bodies write at least one resolved property of
    /// `anchor`, with the properties each writes. The anchor itself is
    /// first when it writes any.
    pub fn contributions(&self, anchor: AnchorId) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for info in self.properties(anchor) {
            match out.iter_mut().find(|(owner, _)| *owner == info.owner) {
                Some((_, names)) => names.push(info.name),
                None => out.push((info.owner, vec![info.name])),
            }
        }
        let own = self.key(Decl::Anchor(anchor));
        out.sort_by_key(|(owner, _)| *owner != own);
        out
    }

    /// An explanation of a resolved anchor, or of one property, in plain
    /// sentences. Each sentence names a declaration and a location.
    pub fn explain(&self, anchor: AnchorId, property: Option<&str>) -> String {
        let store = self.compilation.store();
        let def = store.anchor(anchor);
        let mut out = String::new();
        if property.is_none() {
            let kind = if def.is_abstract { "abstract " } else { "" };
            out.push_str(&format!("{} is a {kind}`{}`", def.name, def.keyword));
            if let Some(location) = self.location(Decl::Anchor(anchor)) {
                out.push_str(&format!(" declared at {location}"));
            }
            out.push_str(".\n");
            let chain: Vec<String> = store
                .base_chain(anchor)
                .into_iter()
                .filter(|base| *base != anchor)
                .rev()
                .map(|base| store.anchor(base).name.clone())
                .collect();
            if chain.is_empty() {
                out.push_str("It inherits from nothing.\n");
            } else {
                out.push_str(&format!(
                    "It inherits, nearest first: {}. The nearest writer of a property wins; the anchor's own body wins over all bases.\n",
                    chain.join(", ")
                ));
            }
        }
        let infos: Vec<PropertyInfo> = match property {
            Some(name) => self.property(anchor, name).into_iter().collect(),
            None => self.properties(anchor),
        };
        if property.is_some() && infos.is_empty() {
            out.push_str(&format!("{} has no property `{}`.\n", def.name, property.unwrap_or_default()));
        }
        for info in infos {
            let at = info.location.as_ref().map(|l| format!(" ({l})")).unwrap_or_default();
            let sentence = match &info.origin {
                Origin::Declared => format!("`{}` is declared here{at}.", info.name),
                Origin::Override { overrides } => {
                    format!("`{}` is written here{at} and overrides {}.", info.name, names(overrides))
                }
                Origin::Implements { requirement } => format!(
                    "`{}` is written here{at} and implements the requirement of {}.",
                    info.name,
                    short(requirement)
                ),
                Origin::Inherited { from } => format!("`{}` is inherited from {}{at}.", info.name, short(from)),
                Origin::Required { from } => {
                    format!("`{}` is required by {} and has no value yet.", info.name, short(from))
                }
            };
            out.push_str(&sentence);
            if !info.constraints.is_empty() {
                out.push_str(&format!(" Type: {}.", info.constraints.join(" or ")));
            }
            if !info.uses.is_empty() {
                let uses: Vec<String> = info.uses.iter().map(|(verb, key)| format!("{verb} {}", short(key))).collect();
                out.push_str(&format!(" The value {}.", uses.join(", ")));
            }
            out.push('\n');
        }
        out
    }
}

fn names(keys: &[String]) -> String {
    keys.iter().map(|key| short(key)).collect::<Vec<_>>().join(", ")
}

/// The name part of a key, with its file in parentheses.
pub fn short(key: &str) -> String {
    match key.rsplit_once('#') {
        Some((file, name)) => format!("{name} ({file})"),
        None => key.to_string(),
    }
}
