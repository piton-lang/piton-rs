//! A project that the services compile on request.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use piton_compile::module::ParseCache;
use piton_compile::{config, Compilation, Project};

/// One Piton project. Each call to [`Workspace::compile`] reads the files
/// as they are now. A parse cache keeps the parses of files that did not
/// change, so a second compilation is fast.
pub struct Workspace {
    /// The directory of `piton.config.pi`, or the start directory when
    /// there is no configuration.
    pub root: PathBuf,
    pub config: Option<PathBuf>,
    cache: Arc<ParseCache>,
}

impl Workspace {
    /// Opens the project that holds `start`: the nearest `piton.config.pi`
    /// in `start` or a directory above it.
    pub fn open(start: &Path) -> Workspace {
        let start = piton_core::paths::canonicalize(&start).unwrap_or_else(|_| start.to_path_buf());
        let config = start.ancestors().find_map(config::find_config);
        let root = config
            .as_ref()
            .and_then(|config| config.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| start.clone());
        Workspace { root, config, cache: Arc::new(ParseCache::default()) }
    }

    /// The project at `root` itself, also when a directory above it has a
    /// configuration. The project can get its configuration later.
    pub fn at(root: &Path) -> Workspace {
        let root = piton_core::paths::canonicalize(&root).unwrap_or_else(|_| root.to_path_buf());
        Workspace { config: config::find_config(&root), root, cache: Arc::new(ParseCache::default()) }
    }

    /// True when the project has a configuration or `.pi` files.
    pub fn has_specifications(&self) -> bool {
        self.config.is_some() || !piton_compile::module::sources_up_to(&self.root, 1).is_empty()
    }

    /// The configured project.
    pub fn project(&self) -> (Project, piton_core::DiagnosticSink) {
        config::load(&self.root, self.config.as_deref())
    }

    /// Compiles all sources below the source root, not only what the entry
    /// reaches. A query must find a declaration that nothing imports yet.
    pub fn compile(&self) -> Compilation {
        let (mut project, _) = self.project();
        // piton: Build.entry
        // Loose files without a configuration start at the first one. With a
        // configuration a missing entry is an error, and no file replaces it.
        if !project.entry.is_file() && project.config_path.is_none() {
            if let Some(first) = piton_compile::module::sources(&project.source_root).first() {
                project = project.with_entry(first);
            }
        }
        self.cache.forget_paths();
        // The installed packages compile too, so that a query finds their
        // declarations when nothing imports them yet.
        // piton: GuidancePackages.discovery
        let mut also = Vec::new();
        for name in piton_compile::packages::installed_names(&project.root) {
            also.extend(piton_compile::module::sources(&piton_compile::packages::package_directory(&project.root, &name)));
        }
        Compilation::build_workspace_cached(project, Default::default(), &also, &self.cache, None)
    }

    /// A path relative to the project root, with forward slashes.
    pub fn relative(&self, path: &Path) -> String {
        piton_source::relative(&self.root, path)
    }
}

/// Compiles the project in another directory, such as an extracted git
/// revision. The keys of its declarations are relative to `root`.
pub fn compile_at(root: &Path) -> Result<Compilation, String> {
    let config = config::find_config(root);
    let (mut project, diagnostics) = config::load(root, config.as_deref());
    if diagnostics.has_errors() {
        let first = diagnostics.iter().find(|d| d.is_error()).map(|d| d.message.clone()).unwrap_or_default();
        return Err(format!("the configuration at {} has errors: {first}", root.display()));
    }
    if !project.entry.is_file() {
        match piton_compile::module::sources(&project.source_root).first() {
            Some(first) => project = project.with_entry(first),
            None => return Ok(Compilation::build_workspace(project, Default::default(), &[])),
        }
    }
    Ok(Compilation::build_workspace(project, Default::default(), &[]))
}
