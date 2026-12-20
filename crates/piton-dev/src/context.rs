//! Selective context. It gives the part of the specification and the code
//! that one task needs. It also notes all that it leaves out.
//!
//! The levels of detail grow in steps, so an agent can ask for more only
//! when it needs more:
//!
//! 1. `overview`: the project, or a one-line summary of each target;
//! 2. `declaration`: the properties that a target writes itself;
//! 3. `resolved`: all resolved properties, with where each comes from;
//! 4. `full`: also the declared properties of the related declarations.
//!
//! Related declarations, dependents, recent changes, implementation
//! associations and source ranges are options. `known` names declarations
//! that the caller has already; the context does not repeat them.

use std::collections::BTreeSet;
use std::path::Path;

use piton_compile::slice::{Entity, Relation};
use piton_query::diff::SpecDiff;
use piton_query::{Decl, DeclSource, Model};
use piton_source::index::Index;

use crate::associations;
use crate::doc::{Doc, Format};
use crate::render;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    Overview,
    Declaration,
    Resolved,
    Full,
}

impl Detail {
    pub fn parse(text: &str) -> Option<Detail> {
        Some(match text {
            "overview" | "summary" => Detail::Overview,
            "declaration" | "declared" => Detail::Declaration,
            "resolved" => Detail::Resolved,
            "full" => Detail::Full,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub detail: Detail,
    /// How many edges to follow to related declarations. Zero shows none.
    pub depth: usize,
    /// The relations to follow. `None` follows all.
    pub relations: Option<Vec<Relation>>,
    pub dependents: bool,
    pub locations: bool,
    pub implementation: bool,
    /// Outlines of associated files and the source of associated symbols.
    pub source: bool,
    /// The most bytes of output.
    pub max_bytes: usize,
    /// Keys that the caller has already.
    pub known: Vec<String>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            detail: Detail::Resolved,
            depth: 1,
            relations: None,
            dependents: true,
            locations: true,
            implementation: true,
            source: false,
            max_bytes: 24_000,
            known: Vec::new(),
        }
    }
}

/// The context for some targets. `changes` is a diff to report for the
/// targets, such as the outstanding work of the baseline.
pub fn compile(
    model: &Model<'_>,
    root: &Path,
    targets: &[Entity],
    options: &Options,
    changes: Option<(&str, &SpecDiff)>,
    index: Option<&Index>,
) -> String {
    let mut doc = Doc::new(Format::Markdown).with_limit(options.max_bytes);
    if targets.is_empty() {
        overview(model, &mut doc);
        return doc.finish();
    }
    let known: BTreeSet<&str> = options.known.iter().map(String::as_str).collect();
    let mut shown: BTreeSet<String> = BTreeSet::new();
    let mut skipped_known: Vec<String> = Vec::new();
    let mut omitted: Vec<String> = Vec::new();
    for target in targets {
        let decl = Decl::of(target);
        let key = model.key(decl);
        if known.contains(key.as_str()) {
            skipped_known.push(key);
            continue;
        }
        shown.insert(key.clone());
        let summary = model.summary(decl);
        if options.detail == Detail::Overview {
            let mut line = format!("`{}` ({})", summary.key, summary.keyword);
            if let Some(description) = &summary.description {
                line.push_str(&format!(": {description}"));
            }
            doc.item(&line);
            continue;
        }
        let show = render::Show { resolved: options.detail >= Detail::Resolved, explain: false, compiled: false };
        let associations = match decl {
            Decl::Anchor(anchor) if options.implementation => associations::of_anchor(model, anchor, root, index),
            _ => Vec::new(),
        };
        let mut text = render::declaration(model, target, show, &[], Format::Markdown);
        if !options.locations {
            text = text.lines().filter(|line| !line.starts_with("Declared at ")).collect::<Vec<_>>().join("\n");
        }
        // The declaration heading goes one level down, below the context.
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix('#') {
                doc.line(&format!("##{rest}"));
            } else {
                doc.line(line);
            }
        }

        if let Some((label, diff)) = changes {
            if let Some(change) = diff.get(&key) {
                doc.heading(3, &format!("Changes since {label}"));
                let single = SpecDiff { changes: vec![change.clone()], unchanged: 0 };
                let text = render::diff(&single, None, label, "now", Format::Markdown, true);
                for line in text.lines().skip_while(|line| !line.starts_with("## ")).skip(1) {
                    doc.line(line);
                }
            }
        }

        if options.depth > 0 {
            let related = model.graph().walk(model, decl, options.depth, options.relations.as_deref(), false);
            let related: Vec<_> = related.into_iter().filter(|r| !known.contains(r.key.as_str())).collect();
            if !related.is_empty() {
                doc.heading(3, "Related declarations");
                for item in &related {
                    let Some(other) = model.decl_by_key(&item.key) else { continue };
                    if model.source(other) == DeclSource::Bundled {
                        omitted.push(format!("{} (bundled)", item.key));
                        continue;
                    }
                    let summary = model.summary(other);
                    let mut line = format!("`{}` — {}", item.key, item.path.join(" → "));
                    if let Some(description) = &summary.description {
                        line.push_str(&format!(". {description}"));
                    }
                    doc.item(&line);
                    if options.detail == Detail::Full && shown.insert(item.key.clone()) {
                        let show = render::Show { resolved: false, explain: false, compiled: false };
                        let text = render::declaration(model, &other.entity(), show, &[], Format::Markdown);
                        doc.block("", text.lines().skip(2).collect::<Vec<_>>().join("\n").trim());
                    }
                }
            }
            let next = model.graph().walk(model, decl, options.depth + 1, options.relations.as_deref(), false);
            let beyond = next.iter().filter(|r| r.depth > options.depth).count();
            if beyond > 0 {
                omitted.push(format!("{beyond} declaration(s) beyond depth {} from {}", options.depth, summary.name));
            }
        }

        if options.dependents {
            let dependents = model.graph().walk(model, decl, 1, None, true);
            if !dependents.is_empty() {
                doc.heading(3, "Depends on this");
                for item in dependents.iter().take(20) {
                    doc.item(&format!("`{}` — {}", item.key, item.path.join(", ")));
                }
                if dependents.len() > 20 {
                    omitted.push(format!("{} more dependents of {}", dependents.len() - 20, summary.name));
                }
            }
        }

        if !associations.is_empty() {
            doc.heading(3, "Implementation");
            render::association_items(&associations, &mut doc);
            if options.source {
                if let Some(index) = index {
                    source_section(index, root, &associations, &mut doc, &mut omitted);
                }
            }
        }
    }
    if !skipped_known.is_empty() {
        doc.note(&format!("Already provided, not repeated: {}.", skipped_known.join(", ")));
    }
    if !omitted.is_empty() {
        doc.note(&format!("Omitted: {}.", omitted.join("; ")));
    }
    doc.finish()
}

fn source_section(index: &Index, root: &Path, associations: &[associations::Association], doc: &mut Doc, omitted: &mut Vec<String>) {
    for association in associations.iter().filter(|a| a.exists && !a.is_directory) {
        let path = root.join(&association.path);
        match &association.symbol {
            Some(symbol) => match index.symbol_source(&path, symbol) {
                Ok((found, text)) => {
                    doc.heading(4, &format!("{}#{} (lines {}-{})", association.path, symbol, found.line, found.end_line));
                    let lines: Vec<&str> = text.lines().collect();
                    if lines.len() > 120 {
                        doc.block("", &lines[..120].join("\n"));
                        omitted.push(format!("lines {}-{} of {}", found.line + 120, found.end_line, association.path));
                    } else {
                        doc.block("", &text);
                    }
                }
                Err(error) => doc.line(&format!("{}: {error}", association.path)),
            },
            None => match index.outline(&path) {
                Ok(outline) => {
                    doc.heading(4, &format!("Outline of {} ({} lines)", association.path, outline.lines));
                    let mut text = String::new();
                    for symbol in outline.symbols.iter().take(60) {
                        text.push_str(&format!("{:>5}-{:<5} {} {}\n", symbol.line, symbol.end_line, symbol.kind, symbol.qualified()));
                    }
                    if outline.symbols.len() > 60 {
                        omitted.push(format!("{} more symbols of {}", outline.symbols.len() - 60, association.path));
                    }
                    doc.block("", &text);
                }
                Err(error) => doc.line(&format!("{}: {error}", association.path)),
            },
        }
    }
}

/// The project at a glance: modules and their declarations.
pub fn overview(model: &Model<'_>, doc: &mut Doc) {
    let project = &model.compilation.project;
    doc.heading(1, "Specification overview");
    doc.line(&format!(
        "Root `{}`, source root `{}`, entry `{}`.",
        project.root.display(),
        model.module_key(&project.source_root),
        model.module_key(&project.entry)
    ));
    let mut current = String::new();
    let mut count = 0;
    for decl in model.all() {
        if model.source(decl) != DeclSource::Project {
            continue;
        }
        let summary = model.summary(decl);
        if summary.keyword == "variable" && !summary.exported {
            continue;
        }
        count += 1;
        let file = summary.key.rsplit_once('#').map(|(file, _)| file.to_string()).unwrap_or_default();
        if file != current {
            doc.heading(2, &file);
            current = file;
        }
        let mut line = format!("{} ({}{})", summary.name, if summary.is_abstract { "abstract " } else { "" }, summary.keyword);
        if let Some(description) = &summary.description {
            line.push_str(&format!(": {description}"));
        }
        doc.item(&line);
    }
    if count == 0 {
        doc.line("The project declares nothing yet.");
    }
}
