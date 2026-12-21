//! Workspace state.
//!
//! The server keeps the open buffers and one compiled view of the project.
//! Analysis always runs over the full reachable program. Only then does a
//! question about inheritance or reachability have a true answer.
//!
//! The server does not compile when nothing changed. It records the
//! buffers that a compilation used. A request for a new view does nothing
//! until one of these buffers (or the project on disk) changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use std::sync::Arc;

use piton_compile::module::ParseCache;
use piton_compile::{config, Compilation, Project};
use piton_core::Diagnostic;
use piton_emit::Adapter;
use piton_syntax::language;

use crate::analysis::Analysis;
use piton_query::index::Index;

/// The location where `piton compile` writes, and the format.
///
/// The values come from `output` and `renderer` in the project configuration.
/// The defaults come from the specification: `./dist`, as JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSettings {
    pub directory: PathBuf,
    pub renderer: Adapter,
    /// Tells if the configuration sets `output` or `renderer`.
    pub requested: bool,
    /// Tells if `piton build` writes the renderer output. It does when no
    /// plugin builds output, or when the configuration sets `output` or
    /// `renderer`. When it is false, the server shows no renderer output: no
    /// map to a JSON, YAML or Markdown file and no value in that format.
    pub written: bool,
}

impl OutputSettings {
    /// The compiled file that a module makes. Its path starts with the output
    /// directory. Then comes the path of the module relative to the source
    /// root. The file has the extension of the renderer.
    pub fn output_for(&self, project: &Project, module: &Path) -> PathBuf {
        self.output_with(project, module, self.renderer)
    }

    /// The same, for a renderer that is not the configured renderer.
    pub fn output_with(&self, project: &Project, module: &Path, adapter: Adapter) -> PathBuf {
        let relative = module
            .strip_prefix(&project.source_root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| {
                module
                    .file_name()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("output"))
            });
        self.directory
            .join(relative)
            .with_extension(adapter.extension())
    }
}

/// The output directory and renderer from the project configuration
/// (`output` and `renderer` in `piton.config.pi`). When the configuration
/// does not give them, they are `./dist` and JSON.
pub fn output_settings(project: &Project) -> OutputSettings {
    let builds = project.config_path.is_some() && {
        let (manifests, _) = piton_plugin::discover(project);
        !piton_plugin::builders(project, &manifests).is_empty()
    };
    OutputSettings {
        directory: project.output_dir.clone(),
        renderer: project.renderer.parse::<Adapter>().unwrap_or(Adapter::Json),
        requested: project.renders,
        written: !builds || project.renders,
    }
}

/// Tells if a path is the project configuration file.
pub fn is_config_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == language::CONFIG_FILE)
}

/// The capabilities that the client gave at `initialize`. The server reads
/// them one time. All are off by default, because a client that gives no
/// capabilities supports none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClientCaps {
    /// `textDocument.definition.linkSupport`: the answer is a `LocationLink`.
    pub link_support: bool,
    /// `workspace.workspaceEdit.documentChanges`: versioned edits.
    pub document_changes: bool,
    /// `completionItem.insertReplaceSupport`.
    pub insert_replace: bool,
    /// `workspace.semanticTokens.refreshSupport`.
    pub semantic_refresh: bool,
    /// `workspace.inlayHint.refreshSupport`.
    pub inlay_refresh: bool,
    /// `workspace.codeLens.refreshSupport`.
    pub lens_refresh: bool,
}

pub struct World {
    /// The directory of the project of the server. It is the directory of the
    /// nearest `piton.config.pi` in the workspace folder or above it. Without
    /// such a file, it is the workspace folder. The server uses it to read the
    /// configuration again when the configuration changes.
    pub root: PathBuf,
    pub project: Project,
    pub output: OutputSettings,
    /// The problems that the server found when it read the configuration. Examples are unknown
    /// settings, a bad renderer, and no `piton-config` anchor.
    pub config_diagnostics: Vec<Diagnostic>,
    /// Editor buffers that the user did not save, by path.
    pub documents: HashMap<PathBuf, String>,
    /// The version that the client gave to each open buffer.
    pub versions: HashMap<PathBuf, i32>,
    /// The features that the client supports.
    pub caps: ClientCaps,
    /// The count of compilations. An answer made for one compilation can use
    /// it to know that a question comes after a different compilation.
    pub generation: u64,
    /// Shared, so that the slow checks can run on another thread. See
    /// [`SlowJob`].
    pub compilation: Option<Arc<Compilation>>,
    /// The dependency graph of `compilation`, built at the first request
    /// that needs it and kept until the next compilation.
    pub graph: std::sync::OnceLock<Arc<piton_query::DepGraph>>,
    pub index: Arc<Index>,
    /// The analysis of `compilation`. It examines imports, composition and
    /// conflicts. It also maps the source to the output.
    pub analysis: Analysis,
    /// The diagnostics that the client has for each file, with the version
    /// of the buffer. The server sends a file again only when they change. A
    /// file with diagnostics here gets an empty list when its problems go. A
    /// closed file without diagnostics has no entry.
    pub sent: HashMap<PathBuf, (Vec<tower_lsp::lsp_types::Diagnostic>, Option<i32>)>,
    /// The buffers that `compilation` used, and their versions.
    compiled_documents: HashMap<PathBuf, String>,
    compiled_versions: HashMap<PathBuf, i32>,
    /// The server sets it when a change happens outside the buffers. Examples
    /// are the configuration, a file on disk, and a closed buffer.
    stale: bool,
    /// The plans of each plugin build at the last save.
    pub plugin_plans: Arc<Vec<piton_plugin::plan::PluginPlan>>,
    /// The items that each plugin reached at the last save, by file and name.
    pub plugin_reached: Vec<(PathBuf, String)>,
    /// The findings of the inspect hooks at the last save. Each finding has
    /// edits. The server offers them as code actions.
    pub plugin_findings: Vec<piton_plugin::inspection::Finding>,
    /// The server sets it when a save or the configuration makes new plans
    /// necessary. A keystroke never sets it.
    plans_stale: bool,
    /// The file that the user edited last. It is the project when there is no
    /// configuration.
    focus: Option<PathBuf>,
    /// The parses of the last compilation. A compilation parses only the
    /// files whose text changed.
    parses: Arc<ParseCache>,
    /// The duration of each phase of the last compilation, in order.
    pub timings: Vec<(&'static str, std::time::Duration)>,
}

/// The inputs of one compilation. It owns copies of them. Thus the server can
/// compile on a different thread, and requests do not wait for the lock.
// piton: Lsp.features.incrementalAnalysis
pub struct CompileJob {
    project: Project,
    documents: HashMap<PathBuf, String>,
    versions: HashMap<PathBuf, i32>,
    outside: Vec<PathBuf>,
    output: OutputSettings,
    plans: Arc<Vec<piton_plugin::plan::PluginPlan>>,
    parses: Arc<ParseCache>,
    /// The compilation before, and its index. The evaluation takes each value
    /// from it that the edit cannot change, and the index each module.
    previous: Option<(Arc<Compilation>, Arc<Index>)>,
    /// What the analysis before found in each module.
    findings: Option<crate::analysis::Findings>,
}

/// The checks of [`crate::analysis::slow_diagnostics`] for one compilation.
/// They run on another thread, after the server publishes the other
/// diagnostics.
pub struct SlowJob {
    generation: u64,
    compilation: Arc<Compilation>,
    index: Arc<Index>,
    reached: Vec<(PathBuf, String)>,
}

impl SlowJob {
    pub fn run(self) -> SlowResult {
        let started = std::time::Instant::now();
        let mut diagnostics = crate::analysis::slow_diagnostics(&self.compilation, &self.index, &self.reached);
        // piton: Lsp.features.associations
        // piton: Associations.problems
        // Implementation associations name files. A file that is not there
        // is a warning at the property that names it.
        let model = piton_query::Model::new(&self.compilation);
        diagnostics.extend(piton_dev::associations::diagnostics(&model, &self.compilation.project.root));
        SlowResult {
            generation: self.generation,
            diagnostics,
            duration: started.elapsed(),
        }
    }
}

/// The diagnostics of a [`SlowJob`], for the compilation that it names.
pub struct SlowResult {
    generation: u64,
    diagnostics: Vec<Diagnostic>,
    /// The time that the checks took.
    pub duration: std::time::Duration,
}

/// The result of a [`CompileJob`].
pub struct Compiled {
    /// The duration of each phase, in order.
    pub timings: Vec<(&'static str, std::time::Duration)>,
    compilation: Compilation,
    index: Index,
    analysis: Analysis,
    documents: HashMap<PathBuf, String>,
    versions: HashMap<PathBuf, i32>,
}

impl CompileJob {
    /// Compiles and analyzes the project. This is the slow part of a
    /// compilation. It does not use the world.
    pub fn run(self) -> Compiled {
        let compilation = Compilation::build_workspace_cached(
            self.project,
            self.documents.clone(),
            &self.outside,
            &self.parses,
            self.previous.as_ref().map(|(compilation, _)| compilation.as_ref()),
        );
        let mut timings = compilation.timings.clone();
        let started = std::time::Instant::now();
        // The index of the compilation before goes with it.
        let index = Index::build_after(&compilation, self.previous.as_ref().map(|(_, index)| index.as_ref()));
        timings.push(("index", started.elapsed()));
        let started = std::time::Instant::now();
        // The slow checks run after the server publishes these diagnostics.
        let analysis = crate::analysis::analyze_fast(
            &compilation,
            &index,
            &self.output,
            &self.plans,
            self.findings.as_ref(),
        );
        timings.push(("analysis", started.elapsed()));
        Compiled {
            timings,
            compilation,
            index,
            analysis,
            documents: self.documents,
            versions: self.versions,
        }
    }
}

/// What a plan of the plugin builds needs: the project, and the parses of the
/// editor, which a plugin compilation takes again.
pub struct PlanRequest {
    pub project: Project,
    pub parses: Arc<ParseCache>,
}

/// The plugin data that the server gets when the user saves a file.
pub struct PluginData {
    /// The duration of each part, in order.
    pub timings: Vec<(&'static str, std::time::Duration)>,
    plans: Vec<piton_plugin::plan::PluginPlan>,
    reached: Vec<(PathBuf, String)>,
    findings: Vec<piton_plugin::inspection::Finding>,
}

impl PluginData {
    /// Plans the plugin builds of `project`. It also gets the anchors that the
    /// plugins reach and the findings of their inspect hooks. Plugin code runs
    /// here. It can take seconds.
    pub fn gather(request: &PlanRequest) -> PluginData {
        let PlanRequest { project, parses } = request;
        let started = std::time::Instant::now();
        let plans = crate::plugins::plan(project, parses);
        let planned = started.elapsed();
        let started = std::time::Instant::now();
        let reached = crate::plugins::reached(project, parses);
        let reaching = started.elapsed();
        let started = std::time::Instant::now();
        let findings = crate::plugins::findings(project, parses);
        PluginData {
            timings: vec![("build plans", planned), ("reach hooks", reaching), ("inspect hooks", started.elapsed())],
            plans,
            reached,
            findings,
        }
    }
}

/// The directory of the nearest `piton.config.pi` in `start` or in a
/// directory above it.
fn project_directory(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find_map(config::find_config)
        .and_then(|found| found.parent().map(Path::to_path_buf))
}

impl World {
    pub fn new(folder: &Path) -> World {
        piton_plugin::bundled::register();
        let root = project_directory(folder).unwrap_or_else(|| folder.to_path_buf());
        let root = root.as_path();
        let (project, diagnostics) = config::load(root, None);
        crate::plugins::install_modules(&project);
        let output = output_settings(&project);
        World {
            root: root.to_path_buf(),
            project,
            output,
            config_diagnostics: diagnostics.iter().cloned().collect(),
            documents: HashMap::new(),
            versions: HashMap::new(),
            caps: ClientCaps::default(),
            generation: 0,
            compilation: None,
            graph: std::sync::OnceLock::new(),
            index: Arc::new(Index::default()),
            analysis: Analysis::default(),
            sent: HashMap::new(),
            compiled_documents: HashMap::new(),
            compiled_versions: HashMap::new(),
            stale: true,
            plugin_plans: Arc::new(Vec::new()),
            plugin_reached: Vec::new(),
            plugin_findings: Vec::new(),
            plans_stale: true,
            focus: None,
            parses: Arc::new(ParseCache::default()),
            timings: Vec::new(),
        }
    }

    /// The user saved a file. The next refresh plans the plugin builds again.
    pub fn saved(&mut self) {
        self.plans_stale = true;
        self.stale = true;
        // A save can make a file. Without a file watcher, the server learns
        // of a new file only here.
        self.files_moved();
    }

    /// A file appeared or went. Each import path resolves again, because it
    /// can now name a different file, or none.
    pub fn files_moved(&mut self) {
        self.parses.forget_paths();
        self.stale = true;
    }

    /// Reads `piton.config.pi` again.
    ///
    /// The configuration names the source root and the entry point. Thus a
    /// change to it changes the set of files in the project. A new compile of the
    /// old project does not see this change.
    pub fn reload_project(&mut self) {
        self.parses.forget_paths();
        self.load_project();
    }

    /// Reads the configuration of the project at `root`. The import paths
    /// that the server resolved stay. The directory of a file decides its
    /// project, so an import path names the same file in each project.
    fn load_project(&mut self) {
        self.plans_stale = true;
        let (project, diagnostics) = config::load(&self.root, None);
        crate::plugins::install_modules(&project);
        self.output = output_settings(&project);
        self.config_diagnostics = diagnostics.iter().cloned().collect();
        self.project = project;
        self.stale = true;
    }

    /// Moves the server to the project of `path`. That project is at the
    /// nearest `piton.config.pi` above the file. An example is a workspace
    /// folder that holds many projects and has no configuration. Without the
    /// project of the file, the server has no plugins, no source root and no
    /// packages. Then all imports of `.emul` files, rooted paths and packages
    /// fail. An installed package in `tethers/` stays in the current project.
    // piton: Lsp.features.workspaceIndexing
    fn follow(&mut self, path: &Path) {
        let Some(directory) = path.parent().and_then(project_directory) else {
            return;
        };
        if directory == self.root {
            return;
        }
        let tethers = self.project.root.join(piton_compile::packages::TETHERS);
        if self.project.config_path.is_some() && directory.starts_with(&tethers) {
            return;
        }
        self.root = directory;
        self.load_project();
    }

    /// Tells if an open file belongs to a project that is not the current
    /// project. The server does not compile it with the current project.
    pub fn elsewhere(&self, path: &Path) -> bool {
        let Some(directory) = path.parent().and_then(project_directory) else {
            return false;
        };
        if directory == self.root {
            return false;
        }
        let tethers = self.project.root.join(piton_compile::packages::TETHERS);
        !(self.project.config_path.is_some() && directory.starts_with(&tethers))
    }

    pub fn set_document(&mut self, path: PathBuf, text: String) {
        self.focus = Some(path.clone());
        self.documents.insert(path, text);
    }

    /// An open buffer, at the version number that the client gave it.
    pub fn open_document(&mut self, path: PathBuf, text: String, version: i32) {
        self.follow(&path);
        self.versions.insert(path.clone(), version);
        self.set_document(path, text);
    }

    /// The version of the buffer that the current compilation read, for a file
    /// that was open at that time.
    pub fn compiled_version(&self, path: &Path) -> Option<i32> {
        self.compiled_versions.get(path).copied()
    }

    /// The current version of an open buffer.
    pub fn version(&self, path: &Path) -> Option<i32> {
        self.versions.get(path).copied()
    }

    pub fn close_document(&mut self, path: &Path) {
        self.documents.remove(path);
        self.versions.remove(path);
        if self.focus.as_deref() == Some(path) {
            self.focus = None;
        }
        self.stale = true;
    }

    /// Marks the compilation as old for a reason that the buffers do not show.
    /// An example is a file that changed on disk.
    pub fn invalidate(&mut self) {
        self.stale = true;
        self.parses.forget_paths();
    }

    /// Tells if the compilation describes `path` as it is now: it read the
    /// same buffer of the file, and no change on disk came after it. Without
    /// a path, it tells if there is a compilation and no change on disk.
    pub fn is_current(&self, path: Option<&Path>) -> bool {
        if self.compilation.is_none() || self.stale {
            return false;
        }
        match path {
            Some(path) => self.documents.get(path) == self.compiled_documents.get(path),
            None => true,
        }
    }

    /// Tells if the compilation is different from the buffers or the disk.
    pub fn needs_compile(&self) -> bool {
        self.stale || self.compilation.is_none() || self.compiled_documents != self.documents
    }

    /// The text that the current compilation read for a file. The spans of
    /// the compilation and of the index are offsets into this text. A file
    /// that the compilation did not load gives its current text.
    pub fn source(&self, path: &Path) -> Option<String> {
        if let Some(source) = self.compilation.as_ref().and_then(|compilation| compilation.source_of(path)) {
            return Some(source.to_string());
        }
        self.text(path)
    }

    /// The current text of a file. This is the open buffer if there is one.
    /// If not, it is the text that the compilation loaded. If not, it is the
    /// file on disk.
    pub fn text(&self, path: &Path) -> Option<String> {
        if let Some(text) = self.documents.get(path) {
            return Some(text.clone());
        }
        if let Some(compilation) = &self.compilation {
            if let Some(source) = compilation.source_of(path) {
                return Some(source.to_string());
            }
        }
        std::fs::read_to_string(path).ok()
    }

    /// Compiles again only when a change happened after the last compilation.
    /// Returns true if it compiled.
    pub fn refresh(&mut self, focus: Option<&Path>) -> bool {
        if !self.needs_compile() {
            return false;
        }
        self.recompile(focus);
        true
    }

    /// Compiles the project again with the current buffers.
    ///
    /// It also plans the plugin builds first when a save made them old. The
    /// server does each step on a different thread. See [`World::prepare`],
    /// [`CompileJob::run`] and [`World::install`].
    pub fn recompile(&mut self, focus: Option<&Path>) {
        if let Some(request) = self.take_plan_request() {
            self.set_plugin_data(PluginData::gather(&request));
        }
        if let Some(job) = self.prepare(focus) {
            self.install(job.run());
            if let Some(slow) = self.slow_job() {
                self.install_slow(slow.run());
            }
        }
    }

    /// The project to plan the plugin builds of, when a save or the
    /// configuration made the plans old. The world then counts the plans as
    /// current. Thus only one caller plans them.
    pub fn take_plan_request(&mut self) -> Option<PlanRequest> {
        if !self.plans_stale {
            return None;
        }
        self.plans_stale = false;
        Some(PlanRequest {
            project: self.project.clone(),
            parses: self.parses.clone(),
        })
    }

    /// The request for a plan of the plugin builds, now.
    pub fn plan_request(&self) -> PlanRequest {
        PlanRequest {
            project: self.project.clone(),
            parses: self.parses.clone(),
        }
    }

    /// Records new plugin data. The next compilation analyzes with it.
    pub fn set_plugin_data(&mut self, data: PluginData) {
        self.plugin_plans = Arc::new(data.plans);
        self.plugin_reached = data.reached;
        self.plugin_findings = data.findings;
        self.stale = true;
    }

    /// The inputs of a compilation with the current buffers. `None` when there
    /// is nothing to compile.
    ///
    /// The server loads all sources below the project root, not only the
    /// sources that the entry point reaches. `piton reach` answers questions
    /// about reachability. Reachability does not decide which files exist. A
    /// file that no file imports at this time is a file that a person writes now. It
    /// must have diagnostics, symbols, and jump targets, as all files do.
    pub fn prepare(&mut self, focus: Option<&Path>) -> Option<CompileJob> {
        if let Some(path) = focus {
            self.focus = Some(path.to_path_buf());
        }
        let mut project = self.project.clone();
        if project.config_path.is_none() {
            // When there is no configuration, there is no project. Thus the
            // file that the user edits is the full project. When the user
            // edits no file, there is nothing to compile. A compile of the
            // workspace directory as an entry point has no value. It can
            // also occur at the same time as the first `didOpen`.
            let focus = self
                .focus
                .clone()
                .filter(|path| self.documents.contains_key(path) || path.is_file())
                .or_else(|| {
                    let mut open: Vec<&PathBuf> = self.documents.keys().collect();
                    open.sort();
                    open.first().map(|path| (*path).clone())
                });
            project = Project::for_file(&focus?);
        }

        // The user still edits a buffer that is open from outside the project
        // root. The user also edits the file that the edit came for. A buffer
        // of another project does not compile here, because its imports name
        // the files of its own project.
        // piton: Lsp.features.workspaceIndexing
        let mut outside: Vec<PathBuf> = self.documents.keys().cloned().collect();
        outside.extend(focus.map(Path::to_path_buf));
        outside.retain(|path| !self.elsewhere(path));

        // The job takes the buffers as they are now. A change after this
        // makes the compilation old again.
        self.stale = false;
        Some(CompileJob {
            project,
            documents: self.documents.clone(),
            versions: self.versions.clone(),
            outside,
            output: self.output.clone(),
            plans: self.plugin_plans.clone(),
            parses: self.parses.clone(),
            previous: self.compilation.clone().map(|compilation| (compilation, self.index.clone())),
            findings: self.compilation.is_some().then(|| self.analysis.findings.clone()),
        })
    }

    /// Makes `compiled` the current compilation. It returns the compilation
    /// before it. A large compilation takes time to free. Thus the caller can
    /// free it on a different thread.
    pub fn install(&mut self, compiled: Compiled) -> Option<Arc<Compilation>> {
        self.timings = compiled.timings;
        let compilation = Arc::new(compiled.compilation);
        // The slow checks of this compilation come later. Until then, the
        // warnings of the compilation before stay, where the edit did not
        // move them. Without them, the warnings would go and come back at
        // each keystroke.
        let mut analysis = compiled.analysis;
        analysis.slow = match &self.compilation {
            Some(previous) => carried(&self.analysis.slow, previous, &compilation),
            None => Vec::new(),
        };
        self.analysis = analysis;
        self.index = Arc::new(compiled.index);
        self.compiled_documents = compiled.documents;
        self.compiled_versions = compiled.versions;
        self.generation += 1;
        self.graph = std::sync::OnceLock::new();
        self.compilation.replace(compilation)
    }

    /// A query model of the current compilation, with its kept graph.
    pub fn model<'w>(&'w self, compilation: &'w Compilation) -> piton_query::Model<'w> {
        let graph = self.graph.get_or_init(|| Arc::new(piton_query::DepGraph::build(compilation)));
        piton_query::Model::with_graph(compilation, graph.clone())
    }

    /// The slow checks of the current compilation.
    pub fn slow_job(&self) -> Option<SlowJob> {
        Some(SlowJob {
            generation: self.generation,
            compilation: self.compilation.clone()?,
            index: self.index.clone(),
            reached: self.plugin_reached.clone(),
        })
    }

    /// Records the slow diagnostics. It returns false, and records nothing,
    /// when another compilation came after the one that they describe.
    pub fn install_slow(&mut self, result: SlowResult) -> bool {
        if result.generation != self.generation {
            return false;
        }
        self.analysis.slow = result.diagnostics;
        true
    }

    /// All maps from the source file `file` to the compiled output.
    pub fn mappings_for(&self, file: &Path) -> Vec<crate::analysis::Mapping> {
        match &self.compilation {
            Some(compilation) => self.analysis.mappings_for(compilation, file),
            None => Vec::new(),
        }
    }

    /// The maps for the construct at `offset` in `file`. The widest is last.
    pub fn mappings_at(&self, file: &Path, offset: usize) -> Vec<crate::analysis::Mapping> {
        match &self.compilation {
            Some(compilation) => self.analysis.mappings_at(compilation, file, offset),
            None => Vec::new(),
        }
    }

    /// The smallest map with a slice of the output file `file` that covers
    /// `offset`.
    pub fn at_output(&self, file: &Path, offset: usize) -> Option<crate::analysis::Mapping> {
        let compilation = self.compilation.as_ref()?;
        self.analysis.at_output(compilation, file, offset)
    }

    /// The diagnostics to send: each file whose diagnostics, or whose version,
    /// differ from what the client has. A large project has thousands of
    /// files. A keystroke changes the diagnostics of few of them. The world
    /// records the result as sent. Thus the caller must send it, and in the
    /// order of the calls.
    pub fn outgoing(&mut self) -> Vec<(tower_lsp::lsp_types::Url, Vec<tower_lsp::lsp_types::Diagnostic>, Option<i32>)> {
        let grouped = self.diagnostics_by_file();
        let mut out = Vec::new();
        let mut sent = Vec::new();
        {
            let text_of = |path: &Path| self.source(path);
            for (path, diagnostics) in grouped {
                let Some(url) = crate::convert::path_to_url(&path) else {
                    continue;
                };
                // The spans are offsets into the text that the compilation
                // read. One line index serves all diagnostics of the file.
                let text = self.source(&path).unwrap_or_default();
                let lines = crate::convert::LineIndex::new(&text);
                let items = diagnostics
                    .iter()
                    .map(|diagnostic| crate::features::lsp_diagnostic(diagnostic, &lines, &text_of))
                    .collect::<Vec<_>>();
                // The result holds the version of the buffer that these came
                // from. Thus a client can discard them if the buffer changed
                // after that.
                let version = self.compiled_version(&path);
                if self.sent.get(&path) == Some(&(items.clone(), version)) {
                    continue;
                }
                sent.push((path, items.clone(), version));
                out.push((url, items, version));
            }
        }
        for (path, items, version) in sent {
            self.sent.insert(path, (items, version));
        }
        // A closed file without problems needs no entry.
        let documents = &self.documents;
        self.sent
            .retain(|path, (items, _)| !items.is_empty() || documents.contains_key(path));
        out
    }

    /// Diagnostics, in groups by the file that they belong to.
    pub fn diagnostics_by_file(&self) -> HashMap<PathBuf, Vec<Diagnostic>> {
        let mut out: HashMap<PathBuf, Vec<Diagnostic>> = HashMap::new();
        // Each open buffer has an entry, and each file that had problems. Thus
        // when a problem stops, the server also removes its diagnostic. The
        // files of another project keep what they have.
        let compiled = |path: &Path| {
            self.compilation
                .as_ref()
                .is_some_and(|compilation| compilation.graph().id_for(path).is_some())
        };
        let had = self
            .sent
            .iter()
            .filter(|(_, (items, _))| !items.is_empty())
            .map(|(path, _)| path);
        for path in self.documents.keys().chain(had) {
            if compiled(path) || !self.elsewhere(path) {
                out.entry(path.clone()).or_default();
            }
        }
        if let Some(compilation) = &self.compilation {
            for diagnostic in compilation.diagnostics.iter() {
                // A diagnostic without a file has no location to show.
                if diagnostic.file.as_os_str().is_empty() {
                    continue;
                }
                if diagnostic.file.to_string_lossy().starts_with('@') {
                    // The user cannot fix problems inside a bundled package.
                    // Also, these problems have no editable file.
                    continue;
                }
                out.entry(diagnostic.file.clone())
                    .or_default()
                    .push(diagnostic.clone());
            }
        }
        let extra = self
            .analysis
            .diagnostics
            .iter()
            .chain(&self.analysis.slow)
            .chain(&self.config_diagnostics);
        for diagnostic in extra {
            if diagnostic.file.to_string_lossy().starts_with('@') {
                continue;
            }
            // piton: Lsp.features.workspaceIndexing
            // A plugin gives the module of a file that is not Piton, for
            // example an `.emul` file. The user did not write that Piton
            // source. Thus the checks of the editor do not apply to it.
            if diagnostic.file.extension().is_some_and(|e| e != language::EXTENSION) {
                continue;
            }
            let list = out.entry(diagnostic.file.clone()).or_default();
            // The server reads the configuration separately. When it is open,
            // the server also compiles it with the workspace. Thus the same
            // problem can be there two times.
            let repeated = list.iter().any(|seen| {
                seen.code == diagnostic.code
                    && seen.span == diagnostic.span
                    && seen.message == diagnostic.message
            });
            if !repeated {
                list.push(diagnostic.clone());
            }
        }
        out
    }
}

/// The diagnostics of the compilation before, moved to the text of the new
/// compilation. A file that the new compilation does not have keeps none.
fn carried(diagnostics: &[Diagnostic], before: &Compilation, after: &Compilation) -> Vec<Diagnostic> {
    let mut by_file: HashMap<&Path, Vec<Diagnostic>> = HashMap::new();
    for diagnostic in diagnostics {
        by_file.entry(diagnostic.file.as_path()).or_default().push(diagnostic.clone());
    }
    let mut out = Vec::new();
    for (file, group) in by_file {
        let (Some(old), Some(new)) = (before.source_of(file), after.source_of(file)) else {
            continue;
        };
        out.extend(crate::analysis::carry_over(&group, old, new));
    }
    out
}
