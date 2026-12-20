//! Implementation associations.
//!
//! A declaration names the artifacts that relate to it with ordinary
//! properties. The language needs no new syntax:
//!
//! ```text
//! anchor GlassMaterial:
//!     description: A reusable optical glass material.
//!     implementation:
//!         - src/rendering/glass.rs
//!         - shaders/glass.wgsl
//!     verification: tests/glass.rs
//! ```
//!
//! The properties are `implementation`, `verification` (tests) and
//! `documentation`. Each entry is a path relative to the project root. A
//! path can name a directory, or a symbol with `path#Symbol`. An entry is
//! a relation, not a binding. Many declarations can name one file. A
//! declaration does not need an entry. Inheritance applies as for each
//! other property, and the provenance tells which anchor wrote it.

use std::path::Path;

use piton_core::{AnchorId, MixedItem, Value};
use piton_query::{Decl, Location, Model, Origin};
use serde::Serialize;

/// The property names that hold associations, with the kind of each.
pub const PROPERTIES: &[(&str, &str)] =
    &[("implementation", "implementation"), ("verification", "verification"), ("documentation", "documentation")];

/// One association of a declaration.
#[derive(Debug, Clone, Serialize)]
pub struct Association {
    /// `implementation`, `verification` or `documentation`.
    pub kind: String,
    /// The entry as written.
    pub target: String,
    /// The path part, relative to the project root.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// The key of the anchor that writes the entry.
    pub declared_by: String,
    /// True when a base writes the entry, not the declaration itself.
    pub inherited: bool,
    pub exists: bool,
    pub is_directory: bool,
    /// For `path#Symbol`: whether the source index found the symbol. `None`
    /// when nobody looked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_found: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol_lines: Option<(usize, usize)>,
}

/// A problem with an association.
#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    pub key: String,
    #[serde(skip)]
    pub anchor: AnchorId,
    pub property: String,
    pub location: Option<Location>,
    pub message: String,
}

/// The strings of a value, each split at white space. A block of lines
/// joins into one string; each word of it is one entry.
fn entries(model: &Model<'_>, value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Str(text) => {
            out.extend(text.render_plain(model.compilation).split_whitespace().map(str::to_string));
        }
        Value::List(items) => items.iter().for_each(|item| entries(model, item, out)),
        Value::Mixed(mixed) => {
            for item in &mixed.items {
                match item {
                    MixedItem::Text(text) => entries(model, &Value::Str(text.clone()), out),
                    MixedItem::List(items) => items.iter().for_each(|item| entries(model, item, out)),
                    MixedItem::Entry(_, item) | MixedItem::Value(item) => entries(model, item, out),
                }
            }
        }
        Value::Dict(map) => map.values().for_each(|item| entries(model, item, out)),
        _ => {}
    }
}

/// True when an entry looks like a path. It has a `/` or a `.`. It has no
/// character that a path of a source tree seldom has.
pub fn looks_like_path(entry: &str) -> bool {
    let path = entry.split('#').next().unwrap_or(entry);
    !path.is_empty()
        && (path.contains('/') || path.contains('.'))
        && !path.ends_with(',')
        && path.chars().all(|c| !c.is_control() && c != '`' && c != '"' && c != '\'')
}

/// The associations of an anchor, after inheritance. With an index, a
/// `path#Symbol` entry is checked against the source.
pub fn of_anchor(
    model: &Model<'_>,
    anchor: AnchorId,
    root: &Path,
    index: Option<&piton_source::index::Index>,
) -> Vec<Association> {
    let mut out = Vec::new();
    let def = model.compilation.store().anchor(anchor);
    for (property, kind) in PROPERTIES {
        let Some(value) = def.properties.get(*property) else { continue };
        let info = model.property(anchor, property);
        let (declared_by, inherited) = match &info {
            Some(info) => (info.owner.clone(), matches!(info.origin, Origin::Inherited { .. })),
            None => (model.key(Decl::Anchor(anchor)), false),
        };
        let mut written = Vec::new();
        entries(model, value, &mut written);
        for target in written {
            if !looks_like_path(&target) {
                continue;
            }
            let (path, symbol) = match target.split_once('#') {
                Some((path, symbol)) => (path.to_string(), Some(symbol.to_string())),
                None => (target.clone(), None),
            };
            let path = path.trim_start_matches("./").to_string();
            let absolute = root.join(&path);
            let exists = absolute.exists();
            let mut association = Association {
                kind: kind.to_string(),
                target: target.clone(),
                path,
                symbol: symbol.clone(),
                declared_by: declared_by.clone(),
                inherited,
                exists,
                is_directory: absolute.is_dir(),
                symbol_found: None,
                symbol_lines: None,
            };
            if let (Some(index), Some(symbol), true) = (index, &symbol, exists && absolute.is_file()) {
                if let Ok(outline) = index.outline(&absolute) {
                    let found = outline.find(symbol);
                    association.symbol_found = Some(!found.is_empty());
                    association.symbol_lines = found.first().map(|s| (s.line, s.end_line));
                }
            }
            out.push(association);
        }
    }
    out
}

/// The declarations whose associations name `file`, or a directory that
/// holds it. Explicit associations only; this is never a guess.
pub fn of_file(model: &Model<'_>, root: &Path, file: &str) -> Vec<(String, Association)> {
    let file = file.trim_start_matches("./").trim_end_matches('/');
    let mut out = Vec::new();
    for anchor in model.project_anchors() {
        for association in of_anchor(model, anchor, root, None) {
            let path = association.path.trim_end_matches('/');
            let matches = path == file
                || (association.is_directory || association.path.ends_with('/'))
                    && file.starts_with(&format!("{path}/"))
                || file.is_empty();
            if matches {
                out.push((model.key(Decl::Anchor(anchor)), association));
            }
        }
    }
    out
}

/// The problems with the associations of the project. These are entries
/// that do not look like paths, and paths that do not exist. They are also
/// symbols that the index does not find. A problem shows only on the anchor that writes the entry.
pub fn problems(model: &Model<'_>, root: &Path, index: Option<&piton_source::index::Index>) -> Vec<Problem> {
    let mut out = Vec::new();
    for anchor in model.project_anchors() {
        let key = model.key(Decl::Anchor(anchor));
        let def = model.compilation.store().anchor(anchor);
        for (property, _) in PROPERTIES {
            let Some(slot) = def.slots.get(*property) else { continue };
            if slot.owner != anchor || !slot.has_value {
                continue;
            }
            let Some(value) = def.properties.get(*property) else { continue };
            let mut written = Vec::new();
            entries(model, value, &mut written);
            for entry in written.iter().filter(|entry| !looks_like_path(entry)) {
                out.push(Problem {
                    key: key.clone(),
                    anchor,
                    property: property.to_string(),
                    location: model.property_location(anchor, property),
                    message: format!("`{property}` entry `{entry}` is not a path; associations are paths relative to the project root"),
                });
            }
        }
        for association in of_anchor(model, anchor, root, index) {
            if association.inherited {
                continue;
            }
            let property = kind_property(&association.kind).to_string();
            let location = model.property_location(anchor, &property);
            if !association.exists {
                out.push(Problem {
                    key: key.clone(),
                    anchor,
                    property,
                    location,
                    message: format!("{} `{}` does not exist", association.kind, association.path),
                });
            } else if association.symbol_found == Some(false) {
                out.push(Problem {
                    key: key.clone(),
                    anchor,
                    property,
                    location,
                    message: format!(
                        "{} `{}` has no symbol `{}`",
                        association.kind,
                        association.path,
                        association.symbol.clone().unwrap_or_default()
                    ),
                });
            }
        }
    }
    out
}

fn kind_property(kind: &str) -> &'static str {
    PROPERTIES.iter().find(|(_, k)| *k == kind).map(|(p, _)| *p).unwrap_or("implementation")
}

/// The problems as compiler diagnostics, at the property that holds each
/// entry. The language server and `piton check` can show them.
pub fn diagnostics(model: &Model<'_>, root: &Path) -> Vec<piton_core::Diagnostic> {
    let index = piton_source::index::Index::new(root);
    problems(model, root, Some(&index))
        .into_iter()
        .map(|problem| {
            let def = model.compilation.store().anchor(problem.anchor);
            let file = model.compilation.graph().get(def.module).path.clone();
            let span = model.compilation.property_span(problem.anchor, &problem.property).unwrap_or(def.name_span);
            piton_core::Diagnostic::warning("invalid-association", problem.message, file, span)
        })
        .collect()
}
