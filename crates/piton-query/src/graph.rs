//! The dependency graph between declarations.
//!
//! The edges are the edges of `piton slice`: inheritance, constraint types,
//! reads, references and embeds. The graph puts the edges of properties on
//! their anchors, and keeps the property that made each edge. The reverse
//! edges give the dependents of a declaration.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use piton_compile::slice::{self, Entity, Relation};
use serde::Serialize;

use crate::{Decl, Model};

/// One edge between two declarations.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeclEdge {
    pub from: Decl,
    pub to: Decl,
    pub relation: Relation,
    /// The property of `from` that made the edge, if a property made it.
    pub via: Option<String>,
    /// The property of `to` that the edge names, if it names one.
    pub target: Option<String>,
}

/// The direct and reverse edges of all declarations.
pub struct DepGraph {
    forward: BTreeMap<Decl, Vec<DeclEdge>>,
    reverse: BTreeMap<Decl, Vec<DeclEdge>>,
}

/// One declaration that a walk reached.
#[derive(Debug, Clone, Serialize)]
pub struct Reached {
    pub key: String,
    pub name: String,
    pub depth: usize,
    /// How the walk reached it, one step for each edge, from the start.
    pub path: Vec<String>,
}

impl DepGraph {
    /// Builds the graph of a compilation. A caller that keeps the
    /// compilation can keep the graph too, and give it to each new model.
    pub fn build(compilation: &piton_compile::Compilation) -> DepGraph {
        let store = compilation.store();
        let mut forward: BTreeMap<Decl, Vec<DeclEdge>> = BTreeMap::new();
        let mut reverse: BTreeMap<Decl, Vec<DeclEdge>> = BTreeMap::new();
        let mut entities: Vec<Entity> = Vec::new();
        for def in &store.anchors {
            entities.push(Entity::Anchor(def.id));
            for name in def.slots.keys() {
                entities.push(Entity::Property(def.id, name.clone()));
            }
        }
        for def in &store.variables {
            entities.push(Entity::Variable(def.id));
        }
        let mut seen: BTreeSet<DeclEdge> = BTreeSet::new();
        for entity in &entities {
            let from = Decl::of(entity);
            let via = match entity {
                Entity::Property(_, name) => Some(name.clone()),
                _ => None,
            };
            for (target, relation) in slice::direct_dependencies(compilation, entity) {
                let Some(relation) = relation else { continue };
                let to = Decl::of(&target);
                // A property that inherits its own declaration from a base
                // is part of the inheritance edge of the anchor.
                if to == from {
                    continue;
                }
                let target_property = match &target {
                    Entity::Property(_, name) => Some(name.clone()),
                    _ => None,
                };
                let via = if relation == Relation::Inherits && via.is_some() { None } else { via.clone() };
                let target_property = if relation == Relation::Inherits { None } else { target_property };
                let edge = DeclEdge { from, to, relation, via, target: target_property };
                if seen.insert(edge.clone()) {
                    forward.entry(from).or_default().push(edge.clone());
                    reverse.entry(to).or_default().push(edge);
                }
            }
        }
        DepGraph { forward, reverse }
    }

    /// The direct dependencies of a declaration.
    pub fn dependencies_of(&self, decl: Decl) -> &[DeclEdge] {
        self.forward.get(&decl).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The declarations that depend directly on `decl`.
    pub fn dependents_of(&self, decl: Decl) -> &[DeclEdge] {
        self.reverse.get(&decl).map(Vec::as_slice).unwrap_or(&[])
    }

    /// A breadth-first walk from `start`, up to `depth` edges, through the
    /// given relations. `reverse` walks to dependents.
    pub fn walk(
        &self,
        model: &Model<'_>,
        start: Decl,
        depth: usize,
        relations: Option<&[Relation]>,
        reverse: bool,
    ) -> Vec<Reached> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<Decl> = BTreeSet::from([start]);
        let mut queue: VecDeque<(Decl, usize, Vec<String>)> = VecDeque::from([(start, 0, Vec::new())]);
        while let Some((decl, level, path)) = queue.pop_front() {
            if level >= depth {
                continue;
            }
            let edges = if reverse { self.dependents_of(decl) } else { self.dependencies_of(decl) };
            for edge in edges {
                if relations.is_some_and(|allowed| !allowed.contains(&edge.relation)) {
                    continue;
                }
                let next = if reverse { edge.from } else { edge.to };
                if !seen.insert(next) {
                    continue;
                }
                let mut step = path.clone();
                step.push(describe(model, edge, reverse));
                out.push(Reached {
                    key: model.key(next),
                    name: model.name(next).to_string(),
                    depth: level + 1,
                    path: step.clone(),
                });
                queue.push_back((next, level + 1, step));
            }
        }
        out
    }
}

/// One edge in words. Forward: `Button inherits Control`. Reverse:
/// `Panel embeds Button (in children)`.
pub fn describe(model: &Model<'_>, edge: &DeclEdge, _reverse: bool) -> String {
    let from = model.name(edge.from);
    let mut to = model.name(edge.to).to_string();
    if let Some(target) = &edge.target {
        to = format!("{to}.{target}");
    }
    let verb = verb(edge.relation);
    match &edge.via {
        Some(property) => format!("{from}.{property} {verb} {to}"),
        None => format!("{from} {verb} {to}"),
    }
}

/// The verb of a relation, for a sentence.
pub fn verb(relation: Relation) -> &'static str {
    match relation {
        Relation::Inherits => "inherits",
        Relation::Constrains => "is constrained by",
        Relation::Reads => "reads",
        Relation::References => "references",
        Relation::Composes => "embeds",
    }
}

/// The relation that a word names, for a filter on the command line.
pub fn relation_named(word: &str) -> Option<Relation> {
    Some(match word.trim().to_lowercase().as_str() {
        "inherits" | "inheritance" | "extends" => Relation::Inherits,
        "constrains" | "constraint" | "constraints" | "types" => Relation::Constrains,
        "reads" | "read" => Relation::Reads,
        "references" | "reference" | "refs" => Relation::References,
        "composes" | "composition" | "embeds" | "embed" => Relation::Composes,
        _ => return None,
    })
}
