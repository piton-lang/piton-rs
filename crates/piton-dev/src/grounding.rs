//! What an agent harness needs from the specification: its snapshot, its
//! errors and its health. It makes no model call.

use std::collections::BTreeSet;
use std::path::Path;

use piton_compile::Compilation;
use piton_query::snapshot::SpecSnapshot;
use piton_query::Model;

use crate::baseline::Baseline;
use crate::tools::Tools;

impl Tools {
    /// The current state of the specification.
    pub fn snapshot(&self) -> SpecSnapshot {
        let compilation = self.workspace.compile();
        Model::new(&compilation).project_snapshot()
    }

    /// The acknowledged state of the implementation baseline. A project
    /// without a baseline has an empty one.
    pub fn baseline_snapshot(&self) -> Result<SpecSnapshot, String> {
        Ok(Baseline::load(&self.workspace.root)?.map(|b| b.origin()).unwrap_or_default())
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

    /// The current specification with its errors and what its entry point
    /// reaches.
    pub fn health(&self) -> (SpecSnapshot, crate::baseline::Health) {
        let compilation = self.workspace.compile();
        let model = Model::new(&compilation);
        (model.project_snapshot(), crate::baseline::Health::of(&model, &self.workspace.root))
    }
}

/// The error diagnostics of a compilation in some files.
pub fn errors(compilation: &Compilation, root: &Path, files: &BTreeSet<String>) -> Vec<String> {
    let wanted: Vec<std::path::PathBuf> = files.iter().map(|f| piton_core::paths::canonicalize(&root.join(f)).unwrap_or_else(|_| root.join(f))).collect();
    select_errors(compilation, root, |file| wanted.iter().any(|w| w == file))
}

/// The errors of the whole specification, as `piton check` reports them.
pub fn all_errors(compilation: &Compilation, root: &Path) -> Vec<String> {
    select_errors(compilation, root, |_| true)
}

fn select_errors(compilation: &Compilation, root: &Path, wanted: impl Fn(&Path) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    // piton: AuthoringWorkflow.validity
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
        let file = piton_core::paths::canonicalize(&diagnostic.file).unwrap_or_else(|_| diagnostic.file.clone());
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
