//! The Piton tools: one definition and one implementation for each, used by
//! the MCP server and by Piton Chat. Each tool takes JSON arguments and
//! gives Markdown, or JSON when the arguments ask for it.
//!
//! Each tool reads the files as they are at the call. All tools but
//! `piton_acknowledge` are read-only. `piton_acknowledge` writes only
//! `.piton/baseline.json`.

use std::path::{Path, PathBuf};

use piton_compile::slice::Entity;
use piton_query::diff;
use piton_query::impact;
use piton_query::{Decl, Filter, Lookup, Model};
use piton_source::index::Index;
use serde_json::{json, Value};

use crate::baseline::Baseline;
use crate::context::{self, Detail};
use crate::doc::{Doc, Format};
use crate::revision::{self, Source};
use crate::{associations, render, Workspace};

/// The definition of one tool.
#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub read_only: bool,
}

/// The Piton tools of one project.
pub struct Tools {
    pub workspace: Workspace,
    pub index: Index,
}

fn string(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string).filter(|s| !s.is_empty())
}

fn flag(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn number(args: &Value, key: &str, default: usize) -> usize {
    args.get(key).and_then(Value::as_u64).map(|n| n as usize).unwrap_or(default)
}

fn strings(args: &Value, key: &str) -> Vec<String> {
    match args.get(key) {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        Some(Value::String(text)) => vec![text.clone()],
        _ => Vec::new(),
    }
}

fn format(args: &Value) -> Format {
    string(args, "format").and_then(|f| Format::parse(&f)).unwrap_or(Format::Markdown)
}

/// The tool definitions, in a stable order.
pub fn definitions() -> Vec<ToolDef> {
    let target = json!({"type": "string", "description": "A declaration: a bare name (GlassMaterial), a name with a property (GlassMaterial.appearance), or a key (spec/materials.pi#GlassMaterial)."});
    let format = json!({"type": "string", "enum": ["markdown", "json"], "description": "Output form. Default markdown."});
    vec![
        ToolDef {
            name: "piton_search",
            description: "Search the Piton specifications by words: names first, then prose. Use it to find the declarations that a task concerns.",
            schema: json!({"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer", "default": 20}, "format": format}, "required": ["query"]}),
            read_only: true,
        },
        ToolDef {
            name: "piton_list",
            description: "List declarations of the project, optionally of one kind (a keyword such as skill, or an anchor whose descendants to list) or below a path.",
            schema: json!({"type": "object", "properties": {"kind": {"type": "string"}, "path": {"type": "string", "description": "A key prefix such as spec/ui/"}, "abstract": {"type": "boolean", "default": true}, "packages": {"type": "boolean", "default": false}, "limit": {"type": "integer", "default": 100}, "format": format}}),
            read_only: true,
        },
        ToolDef {
            name: "piton_query",
            description: "Read one declaration or property. By default it shows the resolved properties, each with where it comes from (declared here, inherited from a base, an override). `explain` adds why; `resolved: false` shows only what the declaration writes itself.",
            schema: json!({"type": "object", "properties": {"target": target, "resolved": {"type": "boolean", "default": true}, "explain": {"type": "boolean", "default": false}, "compiled": {"type": "boolean", "default": false, "description": "Also show the compiled Markdown"}, "format": format}, "required": ["target"]}),
            read_only: true,
        },
        ToolDef {
            name: "piton_relations",
            description: "What a declaration depends on (inheritance, type constraints, reads, references, embeds), or what depends on it, with the path of each relation.",
            schema: json!({"type": "object", "properties": {"target": target, "direction": {"type": "string", "enum": ["dependencies", "dependents"], "default": "dependents"}, "depth": {"type": "integer", "default": 1}, "relations": {"type": "array", "items": {"type": "string", "enum": ["inherits", "constrains", "reads", "references", "composes"]}}, "format": format}, "required": ["target"]}),
            read_only: true,
        },
        ToolDef {
            name: "piton_context",
            description: "Compile focused context for a task: the target declarations with their resolved properties, related declarations, dependents, outstanding changes and associated implementation. Without targets it gives a project overview. Use `known` for keys you already have.",
            schema: json!({"type": "object", "properties": {
                "targets": {"type": "array", "items": {"type": "string"}},
                "detail": {"type": "string", "enum": ["overview", "declaration", "resolved", "full"], "default": "resolved"},
                "depth": {"type": "integer", "default": 1},
                "dependents": {"type": "boolean", "default": true},
                "implementation": {"type": "boolean", "default": true},
                "source": {"type": "boolean", "default": false, "description": "Include outlines of associated files and the source of associated symbols"},
                "changes": {"type": "string", "description": "Show changes since: `baseline` or a git revision. Default: the baseline when there is one"},
                "known": {"type": "array", "items": {"type": "string"}},
                "max_bytes": {"type": "integer", "default": 24000}}}),
            read_only: true,
        },
        ToolDef {
            name: "piton_diff",
            description: "Structural specification changes between two states (git revisions, directories, `baseline`, or `working`), with the impact on dependent declarations. A changed declaration is `modified`; one whose resolved value changed only through a base or an embed is `affected`.",
            schema: json!({"type": "object", "properties": {"from": {"type": "string", "default": "HEAD"}, "to": {"type": "string", "default": "working"}, "impact": {"type": "boolean", "default": true}, "detail": {"type": "boolean", "default": false, "description": "Show before and after values"}, "format": format}}),
            read_only: true,
        },
        // piton: AuthoringWorkflow.validity
        ToolDef {
            name: "piton_check",
            description: "Check whether the specification builds: every error that `piton check` reports for the project, also from its configuration and its plugins, each with its file and line.",
            schema: json!({"type": "object", "properties": {}}),
            read_only: true,
        },
        ToolDef {
            name: "piton_associations",
            description: "Implementation associations. With `target`: the files, symbols and tests that the declaration names (`implementation`, `verification`, `documentation` properties). With `file`: the declarations that name that file or a directory that holds it. Without either: all associations and their problems (missing files). With `landmarks`: the count of `piton:` comments of the code in each directory, and each one that names no declaration or more than one.",
            schema: json!({"type": "object", "properties": {"target": target, "file": {"type": "string"}, "landmarks": {"type": "boolean"}, "format": format}}),
            read_only: true,
        },
        ToolDef {
            name: "piton_outstanding",
            description: "Outstanding specification work: declarations whose current content differs from the implementation baseline (new, modified, affected through inheritance, removed), each with the fingerprint to acknowledge. Give `targets` for the detailed changes of some declarations.",
            schema: json!({"type": "object", "properties": {"targets": {"type": "array", "items": {"type": "string"}}, "format": format}}),
            read_only: true,
        },
        ToolDef {
            name: "piton_acknowledge",
            description: "Record that declarations are implemented in their current form. Give each target with the fingerprint you saw from piton_outstanding; a declaration that changed since then is refused. Only acknowledge work that is actually done. This writes .piton/baseline.json.",
            schema: json!({"type": "object", "properties": {"items": {"type": "array", "items": {"type": "object", "properties": {"target": {"type": "string"}, "fingerprint": {"type": "string"}}, "required": ["target", "fingerprint"]}}}, "required": ["items"]}),
            read_only: false,
        },
    ]
}

impl Tools {
    pub fn new(root: &Path) -> Tools {
        Tools::of(Workspace::open(root))
    }

    /// The tools of a workspace that is open already.
    pub fn of(workspace: Workspace) -> Tools {
        let index = Index::new(&workspace.root);
        Tools { workspace, index }
    }

    pub fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            "piton_search" => self.search(args),
            "piton_list" => self.list(args),
            "piton_query" => self.query(args),
            "piton_relations" => self.relations(args),
            "piton_context" => self.context(args),
            "piton_diff" => self.diff(args),
            "piton_check" => Ok(self.check()),
            "piton_associations" => self.associations(args),
            "piton_outstanding" => self.outstanding(args),
            "piton_acknowledge" => self.acknowledge(args),
            other => Err(format!("unknown tool `{other}`")),
        }
    }

    fn check(&self) -> String {
        let errors = self.all_errors();
        if errors.is_empty() {
            return "The specification builds: it has no errors.\n".to_string();
        }
        format!("The specification does not build. It has {} error{}:\n{}\n", errors.len(), if errors.len() == 1 { "" } else { "s" }, errors.join("\n"))
    }

    fn search(&self, args: &Value) -> Result<String, String> {
        let query = string(args, "query").ok_or("`query` is required")?;
        let limit = number(args, "limit", 20);
        if limit == 0 {
            return Err("`limit` must be 1 or more; a limit of 0 shows no declaration".to_string());
        }
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let hits = model.search(&query, limit);
        if format(args) == Format::Json {
            return Ok(render::pretty(&json!({"hits": hits})));
        }
        let mut doc = Doc::new(format(args));
        if hits.is_empty() {
            doc.line(&format!("No declaration matches {}.", doc.code(&query)));
        }
        for hit in hits {
            let mut line = doc.code(&hit.key);
            if let Some(location) = &hit.location {
                line.push_str(&format!(" line {}", location.line));
            }
            if let Some(snippet) = &hit.snippet {
                line.push_str(&format!(": {snippet}"));
            }
            doc.item(&line);
        }
        Ok(doc.finish())
    }

    fn list(&self, args: &Value) -> Result<String, String> {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let filter = Filter {
            packages: flag(args, "packages", false),
            kind: string(args, "kind"),
            path: string(args, "path"),
            exported_only: false,
            include_variables: false,
            include_abstract: flag(args, "abstract", true),
        };
        let found = model.declarations(&filter);
        let limit = number(args, "limit", 100);
        let summaries: Vec<_> = found.iter().take(limit).map(|decl| model.summary(*decl)).collect();
        Ok(render::summaries(&summaries, format(args), found.len()))
    }

    /// Finds a target, or explains why it cannot.
    pub fn find(model: &Model<'_>, target: &str) -> Result<Entity, String> {
        match model.lookup(target) {
            Lookup::Found(entity) => Ok(entity),
            Lookup::Ambiguous(found) => Err(format!(
                "`{target}` names more than one declaration; use one of these keys: {}",
                found.iter().map(|entity| model.entity_key(entity)).collect::<Vec<_>>().join(", ")
            )),
            Lookup::NotFound(near) if near.is_empty() => Err(format!("no declaration `{target}`; try piton_search")),
            Lookup::NotFound(near) => Err(format!("no declaration `{target}`; did you mean: {}", near.join(", "))),
        }
    }

    fn query(&self, args: &Value) -> Result<String, String> {
        let target = string(args, "target").ok_or("`target` is required")?;
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let entity = Self::find(&model, &target)?;
        let show = render::Show {
            resolved: flag(args, "resolved", true),
            explain: flag(args, "explain", false),
            compiled: flag(args, "compiled", false),
        };
        let associations = match Decl::of(&entity) {
            Decl::Anchor(anchor) => associations::of_anchor(&model, anchor, &self.workspace.root, Some(&self.index)),
            _ => Vec::new(),
        };
        Ok(render::declaration(&model, &entity, show, &associations, format(args)))
    }

    fn relations(&self, args: &Value) -> Result<String, String> {
        let target = string(args, "target").ok_or("`target` is required")?;
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let entity = Self::find(&model, &target)?;
        let reverse = string(args, "direction").as_deref() != Some("dependencies");
        let relations = strings(args, "relations")
            .iter()
            .map(|name| {
                piton_query::graph::relation_named(name).ok_or_else(|| {
                    format!("unknown relation `{name}`; use inherits, constrains, reads, references or composes")
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let relations = if relations.is_empty() { None } else { Some(relations) };
        let found = model.graph().walk(&model, Decl::of(&entity), number(args, "depth", 1).max(1), relations.as_deref(), reverse);
        let title = format!("{} of {}", if reverse { "Dependents" } else { "Dependencies" }, model.entity_key(&entity));
        Ok(render::reached(&title, &found, format(args), 200))
    }

    fn context(&self, args: &Value) -> Result<String, String> {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let mut targets = Vec::new();
        for target in strings(args, "targets") {
            targets.push(Self::find(&model, &target)?);
        }
        let options = context::Options {
            detail: match string(args, "detail") {
                None => Detail::Resolved,
                Some(text) => Detail::parse(&text)
                    .ok_or_else(|| format!("unknown detail `{text}`; use overview, declaration, resolved or full"))?,
            },
            depth: number(args, "depth", 1),
            dependents: flag(args, "dependents", true),
            implementation: flag(args, "implementation", true),
            source: flag(args, "source", false),
            known: strings(args, "known"),
            max_bytes: number(args, "max_bytes", 24_000),
            ..Default::default()
        };
        let changes_from = string(args, "changes");
        let changes = self.changes_since(&model, changes_from.as_deref())?;
        Ok(context::compile(
            &model,
            &self.workspace.root,
            &targets,
            &options,
            changes.as_ref().map(|(label, diff)| (label.as_str(), diff)),
            Some(&self.index),
        ))
    }

    /// The diff from a source to the current model: the baseline when
    /// there is one and the caller names none.
    fn changes_since(&self, model: &Model<'_>, from: Option<&str>) -> Result<Option<(String, diff::SpecDiff)>, String> {
        let source = match from {
            Some("none") => return Ok(None),
            Some(text) => Source::parse(text),
            None => {
                if Baseline::path(&self.workspace.root).is_file() {
                    Source::Baseline
                } else {
                    return Ok(None);
                }
            }
        };
        let old = revision::snapshot(&self.workspace, &source)?;
        let mut new = model.project_snapshot();
        if source == Source::Baseline {
            if let Some(baseline) = Baseline::load(&self.workspace.root)? {
                new = baseline.tracked(&new);
            }
        }
        Ok(Some((source.label(), diff::diff(&old, &new))))
    }

    fn diff(&self, args: &Value) -> Result<String, String> {
        // piton: Diff.start
        // HEAD is the default of the tool, so it also works without git.
        let from = match string(args, "from") {
            Some(from) if from != "HEAD" => Source::parse(&from),
            _ => Source::start(&self.workspace),
        };
        let to = Source::parse(&string(args, "to").unwrap_or_else(|| "working".into()));
        Ok(diff_report(&self.workspace, &from, &to, flag(args, "impact", true), flag(args, "detail", false), format(args))?.0)
    }

    fn associations(&self, args: &Value) -> Result<String, String> {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let root = &self.workspace.root;
        let format = format(args);
        if flag(args, "landmarks", false) {
            return Ok(self.landmarks(&model, &compilation, format));
        }
        if let Some(target) = string(args, "target") {
            let entity = Self::find(&model, &target)?;
            let Decl::Anchor(anchor) = Decl::of(&entity) else {
                return Err(format!("`{target}` is a variable; only anchors have associations"));
            };
            let found = associations::of_anchor(&model, anchor, root, Some(&self.index));
            if format == Format::Json {
                return Ok(render::pretty(&json!({"target": model.entity_key(&entity), "associations": found})));
            }
            let mut doc = Doc::new(format);
            if found.is_empty() {
                doc.line(&format!(
                    "{} names no implementation. Associations are explicit: add `implementation:`, `verification:` or `documentation:` with paths. A source search can still find related code, but that is a guess.",
                    model.entity_key(&entity)
                ));
            }
            render::association_items(&found, &mut doc);
            return Ok(doc.finish());
        }
        let file = string(args, "file").map(|file| {
            let path = PathBuf::from(&file);
            let absolute = if path.is_absolute() { path } else { std::env::current_dir().unwrap_or_default().join(path) };
            match absolute.strip_prefix(root) {
                Ok(relative) => relative.to_string_lossy().replace('\\', "/"),
                Err(_) => file.clone(),
            }
        });
        let found = associations::of_file(&model, root, file.as_deref().unwrap_or(""));
        let problems = if file.is_none() { associations::problems(&model, root, Some(&self.index)) } else { Vec::new() };
        if format == Format::Json {
            let found: Vec<Value> = found.iter().map(|(key, a)| json!({"declaration": key, "association": a})).collect();
            return Ok(render::pretty(&json!({"file": file, "associations": found, "problems": problems})));
        }
        let mut doc = Doc::new(format);
        match &file {
            Some(file) if found.is_empty() => doc.line(&format!("No declaration names `{file}` (explicit associations only).")),
            Some(file) => doc.heading(1, &format!("Declarations associated with {file}")),
            None => doc.heading(1, "Implementation associations"),
        }
        for (key, association) in &found {
            let inherited = if association.inherited { " (inherited)" } else { "" };
            doc.item(&format!("`{key}`: {} `{}`{inherited}", association.kind, association.target));
        }
        if !problems.is_empty() {
            doc.heading(2, "Problems");
            for problem in problems {
                let at = problem.location.map(|l| format!("{l}: ")).unwrap_or_default();
                doc.item(&format!("{at}{}", problem.message));
            }
        }
        Ok(doc.finish())
    }

    // piton: Associations.namedArguments.landmarks
    fn landmarks(&self, model: &Model<'_>, compilation: &piton_compile::Compilation, format: Format) -> String {
        let found = crate::landmarks::find(&self.workspace.root, &compilation.project.source_root);
        let problems = crate::landmarks::problems(model, &found);
        let directories = crate::landmarks::directories(&found, &problems);
        if format == Format::Json {
            return render::pretty(&json!({"landmarks": found.len(), "directories": directories, "problems": problems}));
        }
        let mut doc = Doc::new(format);
        doc.heading(1, "Landmarks");
        let files: usize = directories.iter().map(|d| d.files).sum();
        doc.line(&format!("{} landmarks in {files} files.", found.len()));
        for directory in &directories {
            let problems = if directory.problems > 0 { format!(", {} invalid", directory.problems) } else { String::new() };
            doc.item(&format!("`{}`: {} in {} files{problems}", directory.directory, directory.landmarks, directory.files));
        }
        if !problems.is_empty() {
            doc.heading(2, "Problems");
            for problem in &problems {
                let near = if problem.near.is_empty() { String::new() } else { format!(" (nearest: {})", problem.near.join(", ")) };
                doc.item(&format!("{}:{}: {}{near}", problem.file, problem.line, problem.message));
            }
        }
        doc.finish()
    }

    fn outstanding(&self, args: &Value) -> Result<String, String> {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let Some(baseline) = Baseline::load(&self.workspace.root)? else {
            return Ok("This project has no implementation baseline, so nothing is tracked as outstanding. A developer can start one with `piton baseline init`. Use piton_diff to compare with a git revision instead.\n".into());
        };
        let report = baseline.report(&model.project_snapshot(), &crate::baseline::Health::of(&model, &self.workspace.root));
        let targets = strings(args, "targets");
        let keys = if targets.is_empty() { Vec::new() } else { crate::baseline::resolve_targets(&model, &baseline, &targets)? };
        Ok(status_report(&report, &keys, format(args), true))
    }

    fn acknowledge(&self, args: &Value) -> Result<String, String> {
        let items = args.get("items").and_then(Value::as_array).ok_or("`items` is required")?;
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        let mut baseline = Baseline::load(&self.workspace.root)?
            .ok_or("this project has no implementation baseline; a developer starts one with `piton baseline init`")?;
        let mut requests = Vec::new();
        for item in items {
            let target = string(item, "target").ok_or("each item needs a `target`")?;
            let fingerprint = string(item, "fingerprint").ok_or("each item needs the `fingerprint` from piton_outstanding")?;
            let keys = crate::baseline::resolve_targets(&model, &baseline, &[target])?;
            for key in keys {
                requests.push((key, Some(fingerprint.clone())));
            }
        }
        let done = baseline.acknowledge(&model.project_snapshot(), &requests, crate::baseline::revision_label(&self.workspace), &crate::baseline::Health::of(&model, &self.workspace.root))?;
        baseline.save(&self.workspace.root)?;
        Ok(format!("Acknowledged as implemented: {}.\n", done.join(", ")))
    }
}

/// A diff between two sources, rendered, and whether it found changes.
pub fn diff_report(
    workspace: &Workspace,
    from: &Source,
    to: &Source,
    with_impact: bool,
    detail: bool,
    format: Format,
) -> Result<(String, bool), String> {
    let mut old = revision::snapshot(workspace, from)?;
    let compilation;
    let (new, model) = match to {
        Source::Working => {
            compilation = workspace.compile();
            let model = Model::new(&compilation);
            (model.project_snapshot(), Some(model))
        }
        other => (revision::snapshot(workspace, other)?, None),
    };
    // The baseline tracks a scope. The comparison uses the same scope.
    let new = if *from == Source::Baseline {
        match Baseline::load(&workspace.root)? {
            Some(baseline) => {
                old = baseline.origin();
                baseline.tracked(&new)
            }
            None => new,
        }
    } else {
        new
    };
    let result = diff::diff(&old, &new);
    let impact = match (&model, with_impact && !result.is_empty()) {
        (Some(model), true) => Some(impact::analyse(model, &old, &result, 8)),
        _ => None,
    };
    let changed = !result.is_empty();
    Ok((render::diff(&result, impact.as_ref(), &from.label(), &to.label(), format, detail), changed))
}

/// The outstanding work of a baseline report. With keys, only those, with
/// their detailed changes.
pub fn status_report(report: &crate::baseline::Report, keys: &[String], format: Format, fingerprints: bool) -> String {
    if format == Format::Json {
        let items: Vec<_> = report.outstanding.iter().filter(|o| keys.is_empty() || keys.contains(&o.key)).collect();
        let changes: Vec<_> = report.diff.changes.iter().filter(|c| keys.is_empty() || keys.contains(&c.key)).collect();
        return render::pretty(&json!({"tracked": report.tracked, "implemented": report.implemented, "outstanding": items, "unconfirmed": report.unconfirmed, "unreached": report.unreached, "errors": report.errors, "changes": changes}));
    }
    let mut doc = Doc::new(format);
    doc.heading(1, "Outstanding specification work");
    // piton: Baseline.status
    let unconfirmed = if report.unconfirmed.is_empty() { String::new() } else { format!(", {} unconfirmed", report.unconfirmed.len()) };
    doc.line(&format!(
        "{} tracked declarations: {} implemented as specified, {} outstanding{unconfirmed}.",
        report.tracked,
        report.implemented,
        report.outstanding.len()
    ));
    // piton: Baseline.status
    if !report.errors.is_empty() {
        doc.heading(2, &format!("The specification has {} error{}", report.errors.len(), if report.errors.len() == 1 { "" } else { "s" }));
        doc.line("The state below is not certain, and nothing can be acknowledged until piton check passes.");
        for error in report.errors.iter().take(20) {
            doc.item(error);
        }
    }
    // piton: Baseline.reachability
    if !report.unreached.is_empty() {
        doc.heading(2, "No longer reached by the entry point");
        doc.line("These declarations were acknowledged as a part of the deliverable. The compiled output lacks them now.");
        for key in &report.unreached {
            let code = doc.code(key);
            doc.item(&code);
        }
    }
    if !report.unconfirmed.is_empty() && keys.is_empty() {
        doc.heading(2, "Unconfirmed");
        doc.line("Nobody recorded whether the code implements these declarations. They are not outstanding until they change. An acknowledgement makes them implemented.");
        for key in &report.unconfirmed {
            let code = doc.code(key);
            doc.item(&code);
        }
    }
    if report.outstanding.is_empty() {
        if report.errors.is_empty() && report.unreached.is_empty() && report.unconfirmed.is_empty() {
            doc.line("The implementation baseline matches the specification.");
        }
        return doc.finish();
    }
    for status in [diff::Status::Added, diff::Status::Modified, diff::Status::Affected, diff::Status::Removed] {
        let items: Vec<_> = report
            .outstanding
            .iter()
            .filter(|o| o.status == status && (keys.is_empty() || keys.contains(&o.key)))
            .collect();
        if items.is_empty() {
            continue;
        }
        let title = match status {
            diff::Status::Added => "New (not yet implemented)",
            diff::Status::Modified => "Modified",
            diff::Status::Affected => "Affected through inheritance or composition",
            diff::Status::Removed => "Removed from the specification",
        };
        doc.heading(2, title);
        for item in items {
            let mut line = doc.code(&item.key);
            if fingerprints {
                line.push_str(&format!(" fingerprint {}", item.fingerprint));
            }
            if let Some(at) = &item.acknowledged_at {
                line.push_str(&format!(" (last acknowledged at {at})"));
            }
            doc.item(&line);
        }
    }
    if !keys.is_empty() {
        let changes: Vec<_> = report.diff.changes.iter().filter(|c| keys.contains(&c.key)).cloned().collect();
        let detail = diff::SpecDiff { changes, unchanged: 0 };
        let text = render::diff(&detail, None, "baseline", "now", Format::Markdown, true);
        doc.heading(2, "Details");
        for line in text.lines().skip(3) {
            doc.line(line);
        }
    }
    doc.finish()
}
