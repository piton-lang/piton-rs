//! The base of an implementation in the specification. An agent harness
//! uses it at a handoff from the specification to the implementation.
//!
//! [`Tools::ground`] finds what changed since an earlier snapshot and what
//! the change affects. The caller does not choose these declarations. It
//! checks that their specification compiles, records the resolved
//! fingerprints, and renders the diff and the resolved declarations. It
//! uses the query machinery and makes no model call.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use piton_compile::Compilation;
use piton_query::diff::{self, Status};
use piton_query::impact;
use piton_query::snapshot::SpecSnapshot;
use piton_compile::slice::Entity;
use piton_query::{Decl, DeclSource, Model};

use crate::baseline::Baseline;
use crate::context::{self, Options};
use crate::doc::Format;
use crate::render;
use crate::tools::Tools;

/// The result of a handoff.
#[derive(Debug, Clone)]
pub struct Grounding {
    /// The keys that the caller named. A repair names them.
    pub governing: Vec<String>,
    /// The keys that changed since the snapshot, with their status.
    pub changed: Vec<(String, Status)>,
    /// The keys that the change affects through relations.
    pub affected: Vec<String>,
    /// The resolved fingerprint of each key above. A removed key has
    /// `None`.
    pub fingerprints: BTreeMap<String, Option<String>>,
    /// One line for the user and the transcript.
    pub summary: String,
    /// The specification part of the task: the diff and the resolved
    /// declarations.
    pub context: String,
    /// The current state.
    pub snapshot: SpecSnapshot,
    /// The keys whose resolved text the context holds, and the keys that
    /// its index names only.
    pub shown: Vec<String>,
    pub omitted: Vec<String>,
}

/// What the context of a handoff shows before the rest of the work.
#[derive(Debug, Clone, Default)]
pub struct Focus {
    /// The declarations that hold the durable constraints of the project.
    pub constraints: Vec<String>,
    /// The declarations of the current objective. Empty when nobody knows it.
    pub objective: Vec<String>,
}

/// How much of the specification the configured entry point reaches.
#[derive(Debug, Clone)]
pub struct Reach {
    /// The entry file, relative to the project.
    pub entry: String,
    pub reached: Vec<String>,
    pub unreached: Vec<String>,
}

impl Tools {
    /// The current state of the specification.
    pub fn snapshot(&self) -> SpecSnapshot {
        let compilation = self.workspace.compile();
        Model::new(&compilation).project_snapshot()
    }

    /// The acknowledged state of the implementation baseline. A project
    /// without a baseline has an empty one.
    pub fn baseline_snapshot(&self) -> Result<SpecSnapshot, String> {
        Ok(Baseline::load(&self.workspace.root)?.map(|b| b.snapshot()).unwrap_or_default())
    }

    /// The error diagnostics of some files, relative to the root, as
    /// `file:line: message (code)`.
    pub fn errors(&self, files: &BTreeSet<String>) -> Vec<String> {
        errors(&self.workspace.compile(), &self.workspace.root, files)
    }

    /// The errors of the whole specification.
    pub fn all_errors(&self) -> Vec<String> {
        all_errors(&self.workspace.compile(), &self.workspace.root)
    }

    /// Grounds a handoff in the specification. The diff from `origin`
    /// gives the changed and the affected declarations. With
    /// `require_change`, a handoff without a change is an error. `governing`
    /// names more declarations, such as the subject of a repair. An error
    /// tells what is missing.
    pub fn ground(&self, origin: &SpecSnapshot, origin_label: &str, require_change: bool, governing_names: &[String], focus: &Focus, max_bytes: usize) -> Result<Grounding, String> {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let mut problems = Vec::new();
        let mut entities = Vec::new();
        let mut governing = Vec::new();
        for target in governing_names {
            match Tools::find(&model, target) {
                Ok(entity) => {
                    let key = model.entity_key(&entity);
                    if !governing.contains(&key) {
                        governing.push(key);
                        entities.push(entity);
                    }
                }
                Err(error) => problems.push(error),
            }
        }
        let now = model.project_snapshot();
        let changes = diff::diff(origin, &now);
        if require_change && changes.is_empty() {
            return Err(format!(
                "the specification has no change since {origin_label}, so there is nothing to implement. Express the requested behaviour in the specification first. \
                 The name of an existing declaration, or a change of only formatting or comments, is not a change."
            ));
        }
        if !require_change && governing_names.is_empty() {
            problems.push("name the declarations that govern the work.".to_string());
        }
        let effect = impact::analyse(&model, origin, &changes, 8);
        let changed: Vec<(String, Status)> = changes.changes.iter().map(|c| (c.key.clone(), c.status)).collect();
        // piton: ImplementationLifecycle.scope
        // A declaration whose resolved value stays, such as an override, is
        // context: the impact below names it. piton baseline status says the same.
        let affected: Vec<String> =
            effect.affected.iter().filter(|a| a.resolved_changed).map(|a| a.key.clone()).filter(|key| !changed.iter().any(|(k, _)| k == key)).collect();

        let keys: Vec<String> = governing.iter().chain(changed.iter().map(|(k, _)| k)).chain(affected.iter()).cloned().collect();
        let files: BTreeSet<String> = keys.iter().filter_map(|key| key.split_once('#').map(|(file, _)| file.to_string())).collect();
        // A change is acknowledged only when the whole specification
        // compiles. A repair changes no specification.
        let errors = if require_change { all_errors(&compilation, &self.workspace.root) } else { errors(&compilation, &self.workspace.root, &files) };
        if !errors.is_empty() {
            problems.push(format!("the specification has {} errors:\n{}", errors.len(), errors.join("\n")));
        }
        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }

        let fingerprints: BTreeMap<String, Option<String>> =
            keys.iter().map(|key| (key.clone(), now.declarations.get(key).map(|d| d.fingerprints.resolved.clone()))).collect();
        let summary = summary(&governing, &changed, &affected, origin_label);

        // The task shows each changed and affected declaration as it
        // resolves now.
        for key in changed.iter().filter(|(_, s)| *s != Status::Removed).map(|(k, _)| k).chain(affected.iter()) {
            if let Ok(entity) = Tools::find(&model, key) {
                let key = model.entity_key(&entity);
                if !governing.contains(&key) {
                    governing.push(key);
                    entities.push(entity);
                }
            }
        }
        let mut text = String::new();
        if changes.is_empty() {
            text.push_str(&format!("No specification change since {origin_label}.\n\n"));
        } else {
            // piton: ContextRenewal.specification
            // A large change renders briefly: the declarations below hold
            // the resolved text, and piton_diff gives each difference.
            let full = render::diff(&changes, Some(&effect), origin_label, "the current specification", Format::Markdown, true);
            if full.len() > max_bytes / 2 {
                text.push_str(&render::diff(&changes, Some(&effect), origin_label, "the current specification", Format::Markdown, false));
                text.push_str(&format!("\n(The differences of each declaration are not shown here: {} bytes. piton_diff gives them.)\n", full.len()));
            } else {
                text.push_str(&full);
            }
            text.push('\n');
        }
        let (body, shown, omitted) = self.select(&model, &entities, focus, max_bytes);
        text.push_str(&body);
        let governing = governing_names.iter().filter_map(|n| Tools::find(&model, n).ok()).map(|e| model.entity_key(&e)).collect();
        Ok(Grounding { governing, changed, affected, fingerprints, summary, context: text, snapshot: now, shown, omitted })
    }

    /// The resolved declarations of the work within `max_bytes`. When they
    /// do not all fit, whole declarations go in by importance: the
    /// constraints, the current objective, what it depends on, and then the
    /// rest. An index names each declaration that is left out.
    // piton: ContextRenewal.specification
    fn select(&self, model: &Model<'_>, work: &[Entity], focus: &Focus, max_bytes: usize) -> (String, Vec<String>, Vec<String>) {
        let root = &self.workspace.root;
        // The current objective leads, also when everything fits.
        let mut work = work.to_vec();
        work.sort_by_key(|e| !focus.objective.contains(&model.entity_key(e)));
        let work = work.as_slice();
        let keys: Vec<String> = work.iter().map(|e| model.entity_key(e)).collect();
        let whole = context::compile(model, root, work, &Options { max_bytes: usize::MAX, ..Default::default() }, None, Some(&self.index));
        if whole.len() <= max_bytes {
            return (whole, keys, Vec::new());
        }
        // The index of all names has its own share of the space.
        let index_bytes = max_bytes / 5;
        let room = max_bytes - index_bytes;
        let mut order: Vec<(Entity, bool)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut push = |entity: Entity, near: bool, order: &mut Vec<(Entity, bool)>| {
            if seen.insert(model.entity_key(&entity)) {
                order.push((entity, near));
            }
        };
        let find = |names: &[String]| -> Vec<Entity> { names.iter().filter_map(|n| Tools::find(model, n).ok()).collect() };
        let constraints = find(&focus.constraints);
        let objective = find(&focus.objective);
        for entity in &constraints {
            push(entity.clone(), false, &mut order);
        }
        for entity in &objective {
            push(entity.clone(), true, &mut order);
        }
        for entity in &objective {
            for item in model.graph().walk(model, Decl::of(entity), 1, None, false) {
                let Some(other) = model.decl_by_key(&item.key).filter(|d| model.source(*d) == DeclSource::Project) else { continue };
                push(other.entity(), false, &mut order);
            }
        }
        for entity in work {
            push(entity.clone(), false, &mut order);
        }
        let mut text = String::new();
        let mut shown: Vec<String> = Vec::new();
        // No constraint pushes another one out.
        let governing: BTreeSet<String> = constraints.iter().map(|e| model.entity_key(e)).collect();
        let part = room / 2 / governing.len().max(1);
        for (index, (entity, near)) in order.iter().enumerate() {
            let options = Options { max_bytes: usize::MAX, dependents: *near, depth: usize::from(*near), ..Default::default() };
            let one = context::compile(model, root, std::slice::from_ref(entity), &options, None, Some(&self.index));
            let key = model.entity_key(entity);
            let holds = governing.contains(&key);
            let left = if holds { part } else { room.saturating_sub(text.len()) };
            if one.len() <= left {
                text.push_str(one.trim_end());
                text.push_str("\n\n");
                shown.push(key);
            } else if holds || index == 0 || (*near && focus.objective.first() == Some(&key)) {
                // The first declaration of the focus is never left out.
                let mut end = left.min(one.len());
                while !one.is_char_boundary(end) {
                    end -= 1;
                }
                let end = one[..end].rfind('\n').unwrap_or(end);
                text.push_str(&one[..end]);
                text.push_str(&format!("\n(The rest of this declaration is not shown here: piton_query {key}.)\n\n"));
                shown.push(key);
            }
        }
        let omitted: Vec<String> = keys.iter().filter(|k| !shown.contains(k)).cloned().collect();
        text.push_str(&format!("## Declarations of this work that are not shown ({} of {})\n\npiton_query gives the resolved text of one, and piton_context of several. Read the one that your next step needs.\n\n", omitted.len(), keys.len()));
        let mut described = String::new();
        let mut plain: Vec<&str> = Vec::new();
        for key in &omitted {
            let summary = model.decl_by_key(key).and_then(|d| model.summary(d).description);
            let mut line = format!("- {key}");
            if let Some(summary) = summary {
                let short: String = summary.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
                line.push_str(&format!(": {short}"));
            }
            line.push('\n');
            if described.len() + line.len() <= index_bytes * 3 / 4 {
                described.push_str(&line);
            } else {
                plain.push(key.rsplit('#').next().unwrap_or(key));
            }
        }
        text.push_str(&described);
        if !plain.is_empty() {
            text.push_str(&format!("- Also: {}\n", plain.join(", ")));
        }
        (text, shown, omitted)
    }

    /// The current specification with its errors and what its entry point
    /// reaches.
    pub fn health(&self) -> (SpecSnapshot, crate::baseline::Health) {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        (model.project_snapshot(), crate::baseline::Health::of(&model, &self.workspace.root))
    }

    /// What the configured entry point reaches of some declarations.
    // piton: ImplementationLifecycle.readiness
    pub fn reach(&self, keys: &[String]) -> Reach {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let found = piton_compile::reach::from_entry_with_imports(&compilation);
        let (mut reached, mut unreached) = (Vec::new(), Vec::new());
        for key in keys {
            let Ok(entity) = Tools::find(&model, key) else { continue };
            match Decl::of(&entity) {
                Decl::Anchor(anchor) if !found.contains(anchor) => unreached.push(key.clone()),
                _ => reached.push(key.clone()),
            }
        }
        Reach { entry: model.module_key(&compilation.project.entry), reached, unreached }
    }

    /// Finds the declaration or the property that a name means, with its
    /// key and its resolved text.
    // piton: ImplementationLifecycle.readiness
    pub fn resolve(&self, target: &str) -> Result<(String, String), String> {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let entity = Tools::find(&model, target)?;
        let show = render::Show { resolved: true, explain: false, compiled: false };
        Ok((model.entity_key(&entity), render::declaration(&model, &entity, show, &[], Format::Markdown)))
    }
}

/// One line: what changed, what that affects, and what governs a repair.
fn summary(governing: &[String], changed: &[(String, Status)], affected: &[String], origin: &str) -> String {
    let names = |keys: &mut dyn Iterator<Item = String>| keys.map(|k| short(&k).to_string()).collect::<Vec<_>>().join(", ");
    let mut parts = Vec::new();
    if !governing.is_empty() {
        parts.push(format!("Governing: {}.", names(&mut governing.iter().cloned())));
    }
    if changed.is_empty() {
        parts.push(format!("No specification change since {origin}."));
    } else {
        let list = changed.iter().map(|(k, s)| format!("{} ({})", short(k), s.as_str())).collect::<Vec<_>>().join(", ");
        parts.push(format!("Changed since {origin}: {list}."));
    }
    if !affected.is_empty() {
        parts.push(format!("Affected: {}.", names(&mut affected.iter().cloned())));
    }
    parts.join(" ")
}

/// The name part of a key: `spec/a.pi#Task` gives `Task`.
fn short(key: &str) -> &str {
    key.rsplit_once('#').map(|(_, name)| name).unwrap_or(key)
}

/// The error diagnostics of a compilation in some files.
pub fn errors(compilation: &Compilation, root: &Path, files: &BTreeSet<String>) -> Vec<String> {
    let wanted: Vec<std::path::PathBuf> = files.iter().map(|f| root.join(f).canonicalize().unwrap_or_else(|_| root.join(f))).collect();
    select_errors(compilation, root, |file| wanted.iter().any(|w| w == file))
}

/// The errors of the whole specification, as `piton check` reports them.
pub fn all_errors(compilation: &Compilation, root: &Path) -> Vec<String> {
    select_errors(compilation, root, |_| true)
}

fn select_errors(compilation: &Compilation, root: &Path, wanted: impl Fn(&Path) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    // piton: Chat.specificationFirst.validity
    // `piton check` also reports the configuration and the plugins. A
    // specification that only the compiler accepts does not build.
    let project = &compilation.project;
    let mut more: Vec<piton_core::Diagnostic> = Vec::new();
    if project.config_path.is_some() {
        more.extend(piton_compile::config::load(root, project.config_path.as_deref()).1.iter().cloned());
        more.extend(piton_plugin::quiet::plan(project, &Default::default()).into_iter().flat_map(|plan| plan.diagnostics));
    }
    let all = compilation.diagnostics.iter().chain(compilation.evaluation.iter().map(|(_, d)| d)).chain(&more);
    for diagnostic in all.filter(|d| d.is_error()) {
        let file = diagnostic.file.canonicalize().unwrap_or_else(|_| diagnostic.file.clone());
        if !wanted(&file) {
            continue;
        }
        let relative = file.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| file.display().to_string());
        let line = std::fs::read_to_string(&file).map(|text| text[..diagnostic.span.start.min(text.len())].matches('\n').count() + 1).unwrap_or(0);
        let help = diagnostic.help.as_ref().map(|help| format!("; {help}")).unwrap_or_default();
        let entry = format!("{relative}:{line}: {} ({}){help}", diagnostic.message, diagnostic.code);
        if !found.contains(&entry) {
            found.push(entry);
        }
    }
    found
}
