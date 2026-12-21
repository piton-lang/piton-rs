//! The semantic query interface of Piton.
//!
//! A [`Model`] wraps one [`Compilation`]. It gives declarations, resolved
//! properties with their provenance, dependencies, dependents, search,
//! fingerprints and the compiled Markdown of an anchor. The CLI, the
//! language server, the MCP server and Piton Chat all use this model. Thus
//! each answer has one implementation.
//!
//! Each query is deterministic. No query uses inference.
//!
//! A declaration has a stable key. The key is the path of its module
//! relative to the project root, a `#`, and its name. An example is `spec/ui.pi#Button`. A
//! bundled module keeps its package path: `@piton/belay#Skill`. A key does
//! not change when another file changes. Thus a baseline and a diff can
//! store it.

pub mod canon;
pub mod diff;
pub mod graph;
pub mod impact;
pub mod imports;
pub mod index;
pub mod provenance;
pub mod snapshot;

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use piton_compile::slice::Entity;
use piton_compile::store::VariableId;
use piton_compile::Compilation;
use piton_core::diagnostics::LineIndex;
use piton_core::{AnchorId, Span, Value};
use serde::Serialize;

pub use graph::{DeclEdge, DepGraph};
pub use provenance::{Origin, PropertyInfo};
pub use snapshot::{DeclSnapshot, SpecSnapshot};

/// One declaration: an anchor or a top-level variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Decl {
    Anchor(AnchorId),
    Variable(VariableId),
}

impl Decl {
    pub fn entity(self) -> Entity {
        match self {
            Decl::Anchor(anchor) => Entity::Anchor(anchor),
            Decl::Variable(variable) => Entity::Variable(variable),
        }
    }

    /// The declaration that holds an entity.
    pub fn of(entity: &Entity) -> Decl {
        match entity {
            Entity::Anchor(anchor) | Entity::Property(anchor, _) => Decl::Anchor(*anchor),
            Entity::Variable(variable) => Decl::Variable(*variable),
        }
    }
}

/// A place in a source file. The line and the column start at 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Location {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

impl std::fmt::Display for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// Where a declaration comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeclSource {
    /// A source of the project itself.
    Project,
    /// An installed package below `tethers/`.
    Package,
    /// A package that the compiler bundles, such as `@piton/belay`.
    Bundled,
}

/// A short description of one declaration.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub key: String,
    pub name: String,
    /// `anchor`, a user keyword such as `skill`, or `variable`.
    pub keyword: String,
    #[serde(rename = "abstract")]
    pub is_abstract: bool,
    pub exported: bool,
    pub source: DeclSource,
    pub location: Option<Location>,
    /// The names of the bases, in inheritance order.
    pub bases: Vec<String>,
    /// The first line of the `description` property, when it has one.
    pub description: Option<String>,
}

/// The answer to a lookup by name.
#[derive(Debug, Clone)]
pub enum Lookup {
    Found(Entity),
    /// More than one declaration matches. The caller must ask with a key.
    Ambiguous(Vec<Entity>),
    /// Nothing matches. The list holds near names, best first.
    NotFound(Vec<String>),
}

/// A search hit.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub key: String,
    pub name: String,
    pub score: u32,
    /// The line of prose that matched best, shortened.
    pub snippet: Option<String>,
    pub location: Option<Location>,
}

/// Filters for [`Model::declarations`].
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Also list declarations from installed and bundled packages.
    pub packages: bool,
    /// Only anchors with this keyword, or with this anchor in their chain.
    pub kind: Option<String>,
    /// Only declarations whose key starts with this path.
    pub path: Option<String>,
    pub exported_only: bool,
    pub include_variables: bool,
    pub include_abstract: bool,
}

/// A compiled project with the semantic queries over it.
pub struct Model<'c> {
    pub compilation: &'c Compilation,
    /// The project root. Keys are relative to it.
    pub root: PathBuf,
    graph: OnceCell<std::sync::Arc<DepGraph>>,
    keys: OnceCell<std::collections::HashMap<String, Decl>>,
    fingerprints: std::cell::RefCell<BTreeMap<AnchorId, String>>,
}

impl<'c> Model<'c> {
    pub fn new(compilation: &'c Compilation) -> Model<'c> {
        Model {
            compilation,
            root: compilation.project.root.clone(),
            graph: OnceCell::new(),
            keys: OnceCell::new(),
            fingerprints: Default::default(),
        }
    }

    /// The declaration-level dependency graph. The model builds it at the
    /// first use.
    pub fn graph(&self) -> &DepGraph {
        self.graph.get_or_init(|| std::sync::Arc::new(DepGraph::build(self.compilation)))
    }

    /// A model that uses a graph built before for the same compilation.
    pub fn with_graph(compilation: &'c Compilation, graph: std::sync::Arc<DepGraph>) -> Model<'c> {
        let model = Model::new(compilation);
        let _ = model.graph.set(graph);
        model
    }

    // -- identity --------------------------------------------------------

    /// The declaration with a key, if the compilation has it.
    pub fn decl_by_key(&self, key: &str) -> Option<Decl> {
        self.keys
            .get_or_init(|| self.all().into_iter().map(|decl| (self.key(decl), decl)).collect())
            .get(key)
            .copied()
    }

    /// The module path of a declaration, as a key prefix.
    pub fn module_key(&self, path: &Path) -> String {
        let text = path.to_string_lossy();
        if text.starts_with('@') {
            return text.replace('\\', "/");
        }
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub fn name(&self, decl: Decl) -> &str {
        let store = self.compilation.store();
        match decl {
            Decl::Anchor(anchor) => &store.anchor(anchor).name,
            Decl::Variable(variable) => &store.variable(variable).name,
        }
    }

    pub fn module_path(&self, decl: Decl) -> &Path {
        let store = self.compilation.store();
        let module = match decl {
            Decl::Anchor(anchor) => store.anchor(anchor).module,
            Decl::Variable(variable) => store.variable(variable).module,
        };
        &self.compilation.graph().get(module).path
    }

    /// The stable key of a declaration.
    pub fn key(&self, decl: Decl) -> String {
        format!("{}#{}", self.module_key(self.module_path(decl)), self.name(decl))
    }

    /// The stable key of an entity. A property adds `.name`.
    pub fn entity_key(&self, entity: &Entity) -> String {
        match entity {
            Entity::Property(anchor, name) => format!("{}.{name}", self.key(Decl::Anchor(*anchor))),
            other => self.key(Decl::of(other)),
        }
    }

    pub fn source(&self, decl: Decl) -> DeclSource {
        let path = self.module_path(decl);
        if path.to_string_lossy().starts_with('@') {
            DeclSource::Bundled
        } else if path.starts_with(self.root.join(piton_compile::packages::TETHERS)) {
            DeclSource::Package
        } else {
            DeclSource::Project
        }
    }

    /// The location of a span in a module.
    pub fn location_of(&self, path: &Path, span: Span) -> Option<Location> {
        let module = self.compilation.graph().id_for(path)?;
        let source = &self.compilation.graph().get(module).source;
        let (line, column) = LineIndex::new(source).line_col(span.start);
        Some(Location {
            file: self.module_key(path),
            line: line + 1,
            column: column + 1,
        })
    }

    pub fn location(&self, decl: Decl) -> Option<Location> {
        let store = self.compilation.store();
        let span = match decl {
            Decl::Anchor(anchor) => store.anchor(anchor).name_span,
            Decl::Variable(variable) => store.variable(variable).name_span,
        };
        self.location_of(self.module_path(decl), span)
    }

    /// The location where `anchor` writes `property` itself.
    pub fn property_location(&self, anchor: AnchorId, property: &str) -> Option<Location> {
        let span = self.compilation.property_span(anchor, property)?;
        self.location_of(self.module_path(Decl::Anchor(anchor)), span)
    }

    /// Each declaration of the compilation, in module order, then source
    /// order.
    pub fn all(&self) -> Vec<Decl> {
        let store = self.compilation.store();
        let mut out: Vec<Decl> = store.anchors.iter().map(|def| Decl::Anchor(def.id)).collect();
        out.extend(store.variables.iter().map(|def| Decl::Variable(def.id)));
        out.sort_by_cached_key(|decl| (self.module_key(self.module_path(*decl)), self.span_start(*decl)));
        out
    }

    fn span_start(&self, decl: Decl) -> usize {
        let store = self.compilation.store();
        match decl {
            Decl::Anchor(anchor) => store.anchor(anchor).span.start,
            Decl::Variable(variable) => store.variable(variable).span.start,
        }
    }

    /// The anchors that the project itself declares, abstract ones too. A
    /// baseline and a diff track these.
    /// True when an anchor is guidance: its chain has an anchor of
    /// `@piton/guidance`. Guidance is advice for agents, never a requirement.
    // piton: ProjectGuidance.separation
    pub fn is_guidance(&self, decl: Decl) -> bool {
        let Decl::Anchor(anchor) = decl else { return false };
        let store = self.compilation.store();
        let mut stack = store.anchor(anchor).bases.clone();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(base) = stack.pop() {
            if !seen.insert(base) {
                continue;
            }
            if self.module_path(Decl::Anchor(base)) == Path::new(piton_compile::prelude::GUIDANCE_PACKAGE) {
                return true;
            }
            stack.extend(store.anchor(base).bases.iter().copied());
        }
        false
    }

    pub fn project_anchors(&self) -> Vec<AnchorId> {
        self.all()
            .into_iter()
            .filter_map(|decl| match decl {
                Decl::Anchor(anchor) if self.source(decl) == DeclSource::Project => Some(anchor),
                _ => None,
            })
            .collect()
    }

    // -- listing ---------------------------------------------------------

    pub fn summary(&self, decl: Decl) -> Summary {
        let store = self.compilation.store();
        let (keyword, is_abstract, exported, bases, description) = match decl {
            Decl::Anchor(anchor) => {
                let def = store.anchor(anchor);
                let description = def
                    .properties
                    .get("description")
                    .and_then(|value| self.plain_text(value))
                    .map(|text| first_line(&text, 160));
                (
                    def.keyword.clone(),
                    def.is_abstract,
                    def.exported,
                    def.bases.iter().map(|base| store.anchor(*base).name.clone()).collect(),
                    description,
                )
            }
            Decl::Variable(variable) => {
                let def = store.variable(variable);
                ("variable".to_string(), false, def.exported, Vec::new(), None)
            }
        };
        Summary {
            key: self.key(decl),
            name: self.name(decl).to_string(),
            keyword,
            is_abstract,
            exported,
            source: self.source(decl),
            location: self.location(decl),
            bases,
            description,
        }
    }

    /// The declarations that pass `filter`, in key order.
    pub fn declarations(&self, filter: &Filter) -> Vec<Decl> {
        let store = self.compilation.store();
        let kind_anchor = filter.kind.as_deref().and_then(|kind| self.anchor_named(kind));
        self.all()
            .into_iter()
            .filter(|decl| filter.packages || self.source(*decl) == DeclSource::Project)
            .filter(|decl| filter.include_variables || matches!(decl, Decl::Anchor(_)))
            .filter(|decl| match decl {
                Decl::Anchor(anchor) => filter.include_abstract || !store.anchor(*anchor).is_abstract,
                Decl::Variable(_) => true,
            })
            .filter(|decl| !filter.exported_only || self.summary_exported(*decl))
            .filter(|decl| match &filter.path {
                Some(prefix) => self.key(*decl).starts_with(prefix.trim_start_matches("./")),
                None => true,
            })
            .filter(|decl| match (&filter.kind, decl) {
                (None, _) => true,
                (Some(kind), Decl::Anchor(anchor)) => {
                    let def = store.anchor(*anchor);
                    def.keyword == *kind
                        || kind_anchor.is_some_and(|base| base != *anchor && store.inherits_from(*anchor, base))
                }
                (Some(kind), Decl::Variable(_)) => kind == "variable",
            })
            .collect()
    }

    fn summary_exported(&self, decl: Decl) -> bool {
        let store = self.compilation.store();
        match decl {
            Decl::Anchor(anchor) => store.anchor(anchor).exported,
            Decl::Variable(variable) => store.variable(variable).exported,
        }
    }

    fn anchor_named(&self, name: &str) -> Option<AnchorId> {
        let store = self.compilation.store();
        let project = store
            .anchors
            .iter()
            .find(|def| def.name == name && self.source(Decl::Anchor(def.id)) == DeclSource::Project);
        project.or_else(|| store.anchors.iter().find(|def| def.name == name)).map(|def| def.id)
    }

    // -- lookup ----------------------------------------------------------

    /// Finds a declaration or a property by what a person writes:
    ///
    /// - a key: `spec/ui.pi#Button`, or a shorter path: `ui#Button`;
    /// - a bare name: `Button`;
    /// - either form with a property: `Button.color`.
    ///
    /// A bare name prefers the project over packages. Two project
    /// declarations with one name are ambiguous. The caller then asks with
    /// a key.
    pub fn lookup(&self, text: &str) -> Lookup {
        let text = text.trim();
        let (path, rest) = match text.rsplit_once('#') {
            Some((path, rest)) => (Some(path.trim_start_matches("./")), rest),
            None => (None, text),
        };
        let (name, property) = match rest.split_once('.') {
            Some((name, property)) => (name, Some(property)),
            None => (rest, None),
        };
        let candidates: Vec<Decl> = self
            .all()
            .into_iter()
            .filter(|decl| self.name(*decl) == name)
            .filter(|decl| match path {
                Some(path) => path_matches(&self.module_key(self.module_path(*decl)), path),
                None => true,
            })
            .collect();
        let preferred: Vec<Decl> = {
            let project: Vec<Decl> = candidates
                .iter()
                .copied()
                .filter(|decl| self.source(*decl) == DeclSource::Project)
                .collect();
            if project.is_empty() {
                candidates
            } else {
                project
            }
        };
        let to_entity = |decl: Decl| -> Option<Entity> {
            match (decl, property) {
                (_, None) => Some(decl.entity()),
                (Decl::Anchor(anchor), Some(property)) => {
                    let first = property.split('.').next().unwrap_or(property);
                    self.compilation
                        .store()
                        .anchor(anchor)
                        .slots
                        .contains_key(first)
                        .then(|| Entity::Property(anchor, first.to_string()))
                }
                (Decl::Variable(_), Some(_)) => None,
            }
        };
        match preferred.as_slice() {
            [] => Lookup::NotFound(self.near_names(name, 5)),
            [one] => match to_entity(*one) {
                Some(entity) => Lookup::Found(entity),
                None => {
                    let mut near = vec![];
                    if let Decl::Anchor(anchor) = one {
                        near = self
                            .compilation
                            .store()
                            .anchor(*anchor)
                            .slots
                            .keys()
                            .map(|slot| format!("{name}.{slot}"))
                            .collect();
                    }
                    Lookup::NotFound(near)
                }
            },
            many => Lookup::Ambiguous(many.iter().filter_map(|decl| to_entity(*decl)).collect()),
        }
    }

    /// Names that look like `name`, for a "did you mean" answer.
    pub fn near_names(&self, name: &str, limit: usize) -> Vec<String> {
        let lower = name.to_lowercase();
        let mut scored: Vec<(usize, String)> = self
            .all()
            .into_iter()
            .filter(|decl| self.source(*decl) == DeclSource::Project)
            .filter_map(|decl| {
                let candidate = self.name(decl);
                let low = candidate.to_lowercase();
                let score = if low == lower {
                    0
                } else if low.contains(&lower) || lower.contains(&low) {
                    1
                } else if edit_distance(&low, &lower) <= 2.max(lower.len() / 4) {
                    2
                } else {
                    return None;
                };
                Some((score, self.key(decl)))
            })
            .collect();
        scored.sort();
        scored.dedup_by(|a, b| a.1 == b.1);
        scored.into_iter().take(limit).map(|(_, key)| key).collect()
    }

    // -- search ----------------------------------------------------------

    /// Ranks project declarations by the words of `query`. A match in the
    /// name counts most. A match in the key counts next, then a match in
    /// the prose of the resolved properties. The result is deterministic and holds at most `limit`
    /// hits.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let terms: Vec<String> = words(query).into_iter().filter(|word| word.len() >= 2).collect();
        if terms.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<Hit> = Vec::new();
        for decl in self.all() {
            // Installed guidance is searchable, as the project's own.
            // piton: GuidancePackages.discovery
            let source = self.source(decl);
            if source != DeclSource::Project && !(source == DeclSource::Package && self.is_guidance(decl)) {
                continue;
            }
            let name = self.name(decl).to_lowercase();
            let name_words = words(self.name(decl));
            let key = self.key(decl).to_lowercase();
            let prose = self.prose_lines(decl);
            let own = serde_json::to_string(&canon::declared(self, decl)).unwrap_or_default().to_lowercase();
            let mut score = 0u32;
            let mut best: Option<(usize, &str)> = None;
            for term in &terms {
                if name == *term {
                    score += 100;
                } else if name_words.contains(term) {
                    score += 40;
                } else if name.contains(term.as_str()) {
                    score += 25;
                } else if key.contains(term.as_str()) {
                    score += 8;
                }
                let mut found = false;
                for line in &prose {
                    if line.to_lowercase().contains(term.as_str()) {
                        found = true;
                    }
                }
                // Prose that the declaration writes itself counts more
                // than prose that it inherits.
                if own.contains(term.as_str()) {
                    score += 6;
                } else if found {
                    score += 2;
                }
            }
            if score == 0 {
                continue;
            }
            for line in &prose {
                let low = line.to_lowercase();
                let count = terms.iter().filter(|term| low.contains(term.as_str())).count();
                if count > 0 && best.map_or(true, |(seen, _)| count > seen) {
                    best = Some((count, line));
                }
            }
            hits.push(Hit {
                key: self.key(decl),
                name: self.name(decl).to_string(),
                score,
                snippet: best.map(|(_, line)| first_line(line, 160)),
                location: self.location(decl),
            });
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
        hits.truncate(limit);
        hits
    }

    /// The prose of a declaration: each string in its resolved value, as
    /// lines.
    pub fn prose_lines(&self, decl: Decl) -> Vec<String> {
        let mut out = Vec::new();
        match decl {
            Decl::Anchor(anchor) => {
                for value in self.compilation.store().anchor(anchor).properties.values() {
                    self.collect_prose(value, &mut out);
                }
            }
            Decl::Variable(variable) => {
                if let Some(value) = &self.compilation.store().variable(variable).value {
                    self.collect_prose(value, &mut out);
                }
            }
        }
        out
    }

    fn collect_prose(&self, value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Str(text) => {
                for line in text.render_plain(self.compilation).lines() {
                    if !line.trim().is_empty() {
                        out.push(line.trim().to_string());
                    }
                }
            }
            Value::List(items) => items.iter().for_each(|item| self.collect_prose(item, out)),
            Value::Dict(map) => map.values().for_each(|item| self.collect_prose(item, out)),
            Value::Mixed(mixed) => {
                for item in &mixed.items {
                    match item {
                        piton_core::MixedItem::Text(text) => {
                            self.collect_prose(&Value::Str(text.clone()), out)
                        }
                        piton_core::MixedItem::List(items) => {
                            items.iter().for_each(|item| self.collect_prose(item, out))
                        }
                        piton_core::MixedItem::Entry(_, value) | piton_core::MixedItem::Value(value) => {
                            self.collect_prose(value, out)
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The text of a string value. References become their names.
    pub fn plain_text(&self, value: &Value) -> Option<String> {
        match value {
            Value::Str(text) => Some(text.render_plain(self.compilation)),
            _ => None,
        }
    }

    /// The value of an anchor property as plain, readable text. Strings
    /// stay as they are. Other values use the canonical form.
    pub fn display_value(&self, value: &Value) -> String {
        match value {
            Value::Str(text) => text.render_plain(self.compilation),
            other => {
                let canonical = canon::value(self, other);
                serde_json::to_string(&canonical).unwrap_or_default()
            }
        }
    }

    // -- compiled forms --------------------------------------------------

    /// The compiled Markdown of one anchor, as the Markdown renderer writes
    /// it. References show as names, not links.
    pub fn compiled_markdown(&self, anchor: AnchorId) -> String {
        let links = piton_emit::markdown::NoLinks;
        let context = piton_emit::markdown::Context { anchors: self.compilation, links: &links };
        piton_emit::markdown::document(anchor, &context)
    }

    /// The compiled JSON of one anchor.
    pub fn compiled_json(&self, anchor: AnchorId) -> String {
        piton_emit::json::value(&Value::Anchor(anchor), self.compilation)
    }

    // -- fingerprints ----------------------------------------------------

    /// The declared fingerprint: the text that the declaration writes
    /// itself, without formatting and comments.
    pub fn declared_fingerprint(&self, decl: Decl) -> String {
        canon::fingerprint(&canon::declared(self, decl))
    }

    /// The resolved fingerprint: the final properties after inheritance
    /// and composition. An embedded anchor counts by its own resolved
    /// fingerprint. A reference counts by its target only.
    pub fn resolved_fingerprint(&self, decl: Decl) -> String {
        match decl {
            Decl::Anchor(anchor) => self.anchor_fingerprint(anchor, &mut Vec::new()),
            Decl::Variable(variable) => {
                let value = self.compilation.store().variable(variable).value.clone().unwrap_or(Value::Null);
                canon::fingerprint(&canon::value(self, &value))
            }
        }
    }

    pub(crate) fn anchor_fingerprint(&self, anchor: AnchorId, stack: &mut Vec<AnchorId>) -> String {
        if let Some(found) = self.fingerprints.borrow().get(&anchor) {
            return found.clone();
        }
        if stack.contains(&anchor) {
            // A cycle of embeds. The marker is stable, and the outer anchor
            // still counts each other part.
            return format!("cycle:{}", self.key(Decl::Anchor(anchor)));
        }
        stack.push(anchor);
        let resolved = canon::resolved_with(self, anchor, stack);
        stack.pop();
        let fingerprint = canon::fingerprint(&resolved);
        self.fingerprints.borrow_mut().insert(anchor, fingerprint.clone());
        fingerprint
    }

    /// The dependency fingerprint: the resolved fingerprints of the direct
    /// dependencies, in key order. It changes when a dependency of the
    /// declaration changes. This is also true when the resolved value stays
    /// the same, for example for the target of a reference.
    pub fn dependency_fingerprint(&self, decl: Decl) -> String {
        let mut parts: Vec<String> = self
            .graph()
            .dependencies_of(decl)
            .iter()
            .map(|edge| format!("{}={}", self.key(edge.to), self.resolved_fingerprint(edge.to)))
            .collect();
        parts.sort();
        parts.dedup();
        canon::fingerprint(&serde_json::Value::from(parts))
    }
}

/// True when a module key matches a path that a person writes. The written
/// path can leave out leading directories and the `.pi` extension.
pub fn path_matches(module_key: &str, written: &str) -> bool {
    let written = written.trim_start_matches("./").trim_end_matches('/');
    let key = module_key.trim_end_matches(".pi");
    let written_key = written.trim_end_matches(".pi");
    if key == written_key || module_key == written {
        return true;
    }
    // A directory names its index.
    if key == format!("{written_key}/index") || key.ends_with(&format!("/{written_key}/index")) {
        return true;
    }
    key.ends_with(&format!("/{written_key}"))
}

/// The words of a text in lowercase. A camel-case word splits at its
/// capitals. `GlassMaterial` gives `glass` and `material`.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if c.is_uppercase() && previous_lower && !current.is_empty() {
                out.push(std::mem::take(&mut current).to_lowercase());
            }
            previous_lower = c.is_lowercase() || c.is_numeric();
            current.push(c);
        } else {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current).to_lowercase());
            }
            previous_lower = false;
        }
    }
    if !current.is_empty() {
        out.push(current.to_lowercase());
    }
    out
}

/// The first line of a text, at most `limit` characters.
pub fn first_line(text: &str, limit: usize) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() <= limit {
        line.to_string()
    } else {
        let cut: String = line.chars().take(limit.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + cost);
        }
        previous = current;
    }
    previous[b.len()]
}

#[cfg(test)]
mod tests;
