//! The imports that a file uses. `piton format`, Piton Chat and the language
//! server remove the unused imports with this module. Thus each of them
//! removes the same set.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use piton_compile::{Compilation, ModuleId, Symbol};
use piton_core::Span;
use piton_syntax::ast::{self, FromKind, Item};
use piton_syntax::format::{INDENT, WRAP_COLUMN};
use piton_syntax::language;

use crate::index::{Index, Role, Target};

/// The compilation that tells which imports each file uses.
pub struct Imports {
    compilation: Compilation,
    index: Index,
    modules: HashMap<PathBuf, ModuleId>,
}

impl Imports {
    /// Compiles every source under the source root, and also `sources`.
    /// Thus a file that no module imports still has its imports checked.
    pub fn new(project: piton_compile::Project, sources: &[PathBuf]) -> Imports {
        let compilation = Compilation::build_workspace(project, HashMap::new(), sources);
        let index = Index::build(&compilation);
        let modules = compilation
            .graph()
            .iter()
            .filter(|module| !module.is_package())
            .map(|module| (canonical(&module.path), module.id))
            .collect();
        Imports {
            compilation,
            index,
            modules,
        }
    }

    /// `text` without its unused and duplicate imports.
    ///
    /// A file with an error keeps all of its imports. An import that does not
    /// resolve looks unused, but a missing package or an incorrect path can
    /// cause it. The removal of that import loses the intent of the author.
    /// The configuration file also keeps its imports.
    // piton: Lsp.features.importOrganization
    pub fn organize(&self, source: &Path, text: &str) -> String {
        if source.file_name().is_some_and(|name| name == language::CONFIG_FILE) {
            return text.to_string();
        }
        let path = canonical(source);
        let Some(module) = self.modules.get(&path).copied() else {
            return text.to_string();
        };
        let module_path = &self.compilation.graph().get(module).path;
        if self.compilation.graph().get(module).source != text {
            return text.to_string();
        }
        let broken = self
            .compilation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.is_error() && diagnostic.file == *module_path);
        if broken {
            return text.to_string();
        }
        let Some(mut edits) =
            organize_imports(&self.compilation, &self.index, module, text)
        else {
            return text.to_string();
        };
        edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
        let mut out = text.to_string();
        for (span, replacement) in edits {
            out.replace_range(span.start..span.end, &replacement);
        }
        out
    }
}

fn canonical(path: &Path) -> PathBuf {
    piton_core::paths::canonicalize(&path).unwrap_or_else(|_| path.to_path_buf())
}

/// Rewrites the imports of a file. Only the names that the file references
/// stay, in canonical order. `None` when the file has that shape.
///
/// This does not change star re-exports. `from ./Child export *` is how a
/// directory publishes its surface. If the rewrite limits it to the names that
/// some other file imports, a public module becomes a private module.
pub fn organize_imports(
    compilation: &Compilation,
    index: &Index,
    module: ModuleId,
    text: &str,
) -> Option<Vec<(Span, String)>> {
    let ast = compilation.graph().get(module).ast();
    let mut edits = Vec::new();
    let mut seen_use: HashSet<String> = HashSet::new();

    for item in &ast.items {
        match item {
            Item::Use(decl) => {
                let duplicate = !seen_use.insert(decl.path.text.clone());
                let unused = !use_is_referenced(compilation, index, module, &decl.path.text);
                if duplicate || unused {
                    edits.push((line_span(text, decl.span), String::new()));
                }
            }
            Item::From(decl) if decl.kind == FromKind::Import && !decl.star => {
                let kept = kept_import_names(compilation, index, module, decl);
                let current = decl
                    .items
                    .iter()
                    .map(|entry| render_import_entry(entry))
                    .collect::<Vec<_>>();
                // When a path still has `.pi`, the rewrite removes it. This is
                // the same as `piton format`.
                if kept == current && !decl.path.text.ends_with(".pi") {
                    continue;
                }
                if kept.is_empty() {
                    edits.push((line_span(text, decl.span), String::new()));
                } else {
                    let rewritten = render_from(&decl.path.text, "import", &kept, false);
                    let span = line_span(text, decl.span);
                    let newline = text.as_bytes().get(span.end.saturating_sub(1)) == Some(&b'\n');
                    let replacement = if newline {
                        format!("{rewritten}\n")
                    } else {
                        rewritten
                    };
                    edits.push((span, replacement));
                }
            }
            _ => {}
        }
    }

    let changed = edits.iter().any(|(span, replacement)| {
        text.get(span.start..span.end)
            .is_some_and(|original| original != replacement)
    });
    changed.then_some(edits)
}

pub fn use_is_referenced(
    compilation: &Compilation,
    index: &Index,
    module: ModuleId,
    path_text: &str,
) -> bool {
    let Some(resolved) = resolve_written(compilation, module, path_text) else {
        return true;
    };
    let keywords = keywords_of(compilation, resolved);
    if keywords.is_empty() {
        return false;
    }
    let module_index = index.get(module);
    keywords.iter().any(|keyword| {
        module_index.is_some_and(|module_index| {
            module_index.occurrences.iter().any(|occurrence| {
                occurrence.role == Role::Reference
                    && matches!(&occurrence.target, Target::Keyword(name, _) if name == keyword)
            })
        })
    })
}

pub fn keywords_from(compilation: &Compilation, module: ModuleId, path_text: &str) -> Vec<String> {
    resolve_written(compilation, module, path_text)
        .map(|resolved| keywords_of(compilation, resolved))
        .unwrap_or_default()
}

fn keywords_of(compilation: &Compilation, module: ModuleId) -> Vec<String> {
    let mut out = Vec::new();
    for name in compilation.resolution.exported_names(module) {
        let Some(Symbol::Anchor(anchor)) =
            compilation
                .resolution
                .lookup_export(module, &name, &mut HashSet::new())
        else {
            continue;
        };
        if let Some(alias) = &compilation.store().anchor(anchor).alias {
            out.push(alias.clone());
        }
    }
    out
}

pub fn resolve_written(compilation: &Compilation, module: ModuleId, written: &str) -> Option<ModuleId> {
    let from = compilation.graph().get(module);
    let directory = from.directory();
    let context =
        piton_compile::module::ResolutionContext::new(&directory, compilation.project.roots());
    // The graph remembers the answers of the compilation, so the analysis
    // does not look for files on the disk again.
    let path = compilation.graph().resolve_path(written, &context).ok()?;
    compilation.graph().id_for(&path)
}

pub fn name_referenced(index: &Index, module: ModuleId, name: &str, import_span: Span) -> bool {
    index.get(module).is_some_and(|module_index| {
        module_index.occurrences.iter().any(|occurrence| {
            occurrence.role == Role::Reference
                && occurrence.text == name
                && !import_span.contains(occurrence.span.start)
        })
    })
}

fn kept_import_names(
    compilation: &Compilation,
    index: &Index,
    module: ModuleId,
    decl: &ast::FromDecl,
) -> Vec<String> {
    let mut kept = Vec::new();
    let mut seen = HashSet::new();
    for entry in &decl.items {
        let local = entry.local_name();
        if !seen.insert(local.to_string()) {
            continue;
        }
        if compilation.resolution.lookup(module, local).is_none() {
            continue;
        }
        if !name_referenced(index, module, local, decl.span) {
            continue;
        }
        kept.push(render_import_entry(entry));
    }
    kept.sort();
    kept
}

fn render_import_entry(entry: &ast::ImportItem) -> String {
    match &entry.alias {
        Some(alias) => format!("{} {}", entry.name, alias.value),
        None => entry.name.clone(),
    }
}

fn render_from(path: &str, keyword: &str, names: &[String], star: bool) -> String {
    // The extension is optional in an import path. The formatter removes it.
    let path = path.strip_suffix(".pi").unwrap_or(path);
    let head = format!("from {path} {keyword}");
    if star {
        return format!("{head} *");
    }
    if names.is_empty() {
        return head;
    }
    let single = format!("{head} {}", names.join(", "));
    if names.len() > 2 || single.chars().count() > WRAP_COLUMN {
        let mut wrapped = head;
        wrapped.push('\n');
        for (index, entry) in names.iter().enumerate() {
            wrapped.push_str(&" ".repeat(INDENT));
            wrapped.push_str(entry);
            if index + 1 < names.len() {
                wrapped.push(',');
            }
            wrapped.push('\n');
        }
        wrapped.pop();
        wrapped
    } else {
        single
    }
}

fn line_span(text: &str, span: Span) -> Span {
    let start = text[..span.start.min(text.len())]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let end = text[span.end.min(text.len())..]
        .find('\n')
        .map(|index| span.end + index + 1)
        .unwrap_or(text.len());
    Span::new(start, end)
}
