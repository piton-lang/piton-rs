//! The guidance library.
//!
//! piton: InstructionLibrary
//!
//! The guidance of the models is a Piton project in `guidance/lib`. The
//! binary embeds its files and the guidance packages of `guidance/packages`
//! (see `build.rs`). At run time the harness writes the library to a
//! directory in the user cache, lays the files of the user over them, and
//! compiles the result with the Piton compiler. Each concrete guidance
//! declaration becomes an [`Entry`]: its selection metadata and its text,
//! rendered as Markdown.
//!
//! The effective library adds the guidance packages that the project
//! installed and the guidance of the project itself. Both are advice.
//!
//! Selection is deterministic. It needs no model call. The prompt of a role
//! gets the core guidance of the role, the selected guidance within a
//! budget, and a catalogue of the rest. The agent reads more with the tools
//! guidance_search and guidance_query.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use piton_query::{Decl, Model};
use serde_json::Value as Json;

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/guidance_files.rs"));
}

mod knowledge;
pub mod intent;

/// The revision of the guidance that this binary embeds.
// piton: GuidanceStatus
pub fn revision() -> &'static str {
    bundled::REVISION
}

pub use knowledge::{discipline_of, discipline_title, mandatory, strong, Form, Priority, Recognized, Strength, Terms, Tier, Unavailable};

/// The upper limit of the budget of one assembly, for a task of the
/// largest scale.
pub const SELECTED_TOKENS: usize = 20_000;

/// The property of an entry that names reading outside the library.
const SOURCES: &str = "sources";

/// A word without a common English ending, so that "relinking" and
/// "relinks" find "relink". Short words stay as they are.
pub fn stem(word: &str) -> String {
    let word = word.to_lowercase();
    for (ending, min) in [("ing", 7), ("ed", 6), ("es", 6), ("s", 5)] {
        if word.len() >= min && word.ends_with(ending) {
            return word[..word.len() - ending.len()].to_string();
        }
    }
    word
}

/// The stems of the words of a text, without words of fewer than 4 letters.
fn stems(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4).map(stem).collect()
}

/// The stems of the parts of a name such as `CargoTimings`.
fn name_stems(name: &str) -> BTreeSet<String> {
    let mut spaced = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            spaced.push(' ');
        }
        spaced.push(c);
    }
    stems(&spaced)
}

/// The three roles of the workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Author,
    Implementer,
    Reviewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Author => "author",
            Role::Implementer => "implementer",
            Role::Reviewer => "reviewer",
        }
    }

    pub fn parse(text: &str) -> Option<Role> {
        match text {
            "author" => Some(Role::Author),
            "implementer" => Some(Role::Implementer),
            "reviewer" => Some(Role::Reviewer),
            _ => None,
        }
    }
}

/// One guidance declaration.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub name: String,
    /// The file below the library root, or below the project root.
    pub file: String,
    /// `built in`, the name of an installed package, or `project`.
    pub origin: String,
    /// The installed version of the package, if the lock file records it.
    pub version: Option<String>,
    /// True for an entry of a bundled package that the project did not
    /// tether: the harness activated it for the session.
    pub activated: bool,
    /// The names of the declarations of the application that it applies to.
    pub applies: Vec<String>,
    /// True when the project selects it for its roles in each context.
    pub always: bool,
    pub summary: String,
    /// core, selected, demand or reference.
    pub level: String,
    /// For core guidance: base, harness, piton or role.
    pub part: String,
    pub roles: Vec<String>,
    pub order: f64,
    pub languages: Vec<String>,
    pub dependencies: Vec<String>,
    pub words: Vec<String>,
    pub tasks: Vec<String>,
    pub models: Vec<String>,
    pub includes: Vec<String>,
    pub see: Vec<String>,
    /// The discipline of the entry: the name of a discipline declaration.
    pub discipline: Option<String>,
    /// Knowledge that applies with the entry when the work also matches it.
    pub companions: Vec<String>,
    /// The guidance that verifies work of this entry.
    pub verified_by: Vec<String>,
    /// Alternatives that do not apply together with this entry.
    pub conflicts: Vec<String>,
    /// The properties of the concise form.
    pub essentials: Vec<String>,
    /// The operational core of the entry, for the concise form.
    pub brief: Option<String>,
    /// Specialized knowledge below this entry.
    pub specializations: Vec<String>,
    /// General entries that this entry specializes: the reverse of
    /// specializations.
    pub specializes: Vec<String>,
    /// For a discipline: its start points.
    pub members: Vec<String>,
    /// For a discipline: the wider discipline that holds it in the tree.
    pub within: Option<String>,
    /// For a discipline: the disciplines that its work also concerns.
    pub implies: Vec<String>,
    /// For a discipline: groups of equivalent terms.
    pub synonyms: Vec<Vec<String>>,
    /// For a discipline: its words that other work also uses.
    pub ambiguous: Vec<String>,
    /// Reading outside the library. A prompt never holds it.
    pub sources: Vec<String>,
    /// For a discipline: technologies whose names are also ordinary words.
    pub technologies: Vec<String>,
    /// Groups of words that show the entry when one statement has them all.
    pub situations: Vec<String>,
    /// For a discipline: the package that holds its knowledge.
    pub package: Option<String>,
    /// Globs of project files whose read delivers the entry.
    pub paths: Vec<String>,
    /// The tools that the text names. The entry needs each of them.
    pub requires: Vec<String>,
    /// For tool guidance: the name of the tool.
    pub tool: String,
    /// For event guidance: the event.
    pub event: String,
    /// For role guidance: the mode of the session that it is for. Empty is
    /// for each mode.
    pub mode: String,
    /// The text properties in source order, resolved.
    pub properties: Vec<(String, Json)>,
    /// The rendered text, without a title.
    pub text: String,
    pub tokens: u64,
    pub fingerprint: String,
    /// The text of each role whose text differs from `text`, because
    /// properties render only for some roles, with its tokens.
    pub parts: Vec<(String, String, u64)>,
    /// The properties that render only for some roles, with those roles.
    pub scoped: Vec<(String, Vec<String>)>,
}

impl Entry {
    /// True for a piece of knowledge that the list of the library names.
    /// Core, tool and event guidance, and the texts of the harness, are none.
    // piton: InstructionLibrary.knowledge
    pub fn listed(&self) -> bool {
        !self.roles.is_empty() && (matches!(self.level.as_str(), "selected" | "demand") || self.level == "reference" && self.origin == crate::reference::ORIGIN)
    }

    /// True when the entry is for the role and has text for it.
    // piton: InstructionLibrary.levels
    pub fn for_role(&self, role: Role) -> bool {
        self.roles.iter().any(|r| r == role.as_str()) && self.parts.iter().all(|(r, text, _)| r != role.as_str() || !text.is_empty())
    }

    /// The text that the role gets: the common properties and the
    /// properties of the role.
    pub fn text_for(&self, role: Role) -> &str {
        self.parts.iter().find(|(r, _, _)| r == role.as_str()).map(|(_, text, _)| text.as_str()).unwrap_or(&self.text)
    }

    pub fn tokens_for(&self, role: Role) -> u64 {
        self.parts.iter().find(|(r, _, _)| r == role.as_str()).map(|(_, _, tokens)| *tokens).unwrap_or(self.tokens)
    }

    /// True when the property renders for the role.
    pub fn visible(&self, property: &str, role: Option<Role>) -> bool {
        match (role, self.scoped.iter().find(|(k, _)| k == property)) {
            (Some(role), Some((_, roles))) => roles.iter().any(|r| r == role.as_str()),
            _ => true,
        }
    }

    /// The text that a query by name gives a role. The author gets the
    /// whole entry, because selection gave it only its own part.
    pub fn text_on_request(&self, role: Role) -> &str {
        if self.own_part(role) { &self.text } else { self.text_for(role) }
    }

    /// True when the entry has a part that is its whole text for the role.
    pub fn own_part(&self, role: Role) -> bool {
        role == Role::Author && self.scoped.iter().any(|(k, _)| k == AUTHOR_PART)
    }

    /// The line that says where the sources of the entry are, or nothing. A
    /// prompt never holds the sources themselves.
    // piton: InstructionLibrary.relationships
    pub fn sources_hint(&self) -> String {
        match self.sources.is_empty() {
            true => String::new(),
            false => format!("\n\n(Sources for a deeper question: guidance_query {}.{SOURCES}.)", self.name),
        }
    }

    /// Each text of the entry: the common text and the text of each role.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.text.as_str()).chain(self.parts.iter().map(|(_, text, _)| text.as_str()))
    }

    /// The text of one property, rendered, or `None`.
    pub fn property(&self, name: &str) -> Option<String> {
        if name == SOURCES && !self.sources.is_empty() {
            let list: Vec<String> = self.sources.iter().map(|s| format!("- {s}")).collect();
            return Some(format!("### {}\n\n{}", title(SOURCES), list.join("\n")));
        }
        self.properties.iter().find(|(key, _)| key == name).map(|(key, value)| {
            let mut out = String::new();
            render_value(value, 3, &mut out);
            format!("### {}\n\n{}", title(key), out.trim())
        })
    }
}

/// The settings of a profile for the library.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Another library root, instead of the bundled library.
    pub root: Option<PathBuf>,
    pub exclude: Vec<String>,
    pub include: Vec<String>,
    pub budget: Option<usize>,
    /// deterministic, auto or assisted. None is auto.
    pub selection: Option<String>,
    /// The configured model of assisted selection.
    pub selection_model: Option<String>,
    /// False when the project turns off the activation of bundled packages.
    pub activation: bool,
    /// The only bundled packages that activation may add. None is all.
    pub packages: Option<Vec<String>>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { root: None, exclude: Vec::new(), include: Vec::new(), budget: None, selection: None, selection_model: None, activation: true, packages: None }
    }
}

/// The source label of the bundled library.
pub const BUILT_IN: &str = "built in";

/// The source label of the guidance of the project.
pub const PROJECT: &str = "project";

/// The compiled library.
#[derive(Debug, Clone)]
pub struct Library {
    /// The directory of the compiled copy.
    pub dir: PathBuf,
    /// Where the files come from.
    pub source: String,
    pub fingerprint: String,
    pub entries: Vec<Entry>,
    /// Files of the user that lay over bundled files or add to them.
    pub overlay: Vec<String>,
    /// Problems of the user files. The bundled library then serves alone.
    pub warnings: Vec<String>,
    pub settings: Settings,
    /// The installed guidance packages: name, version and count of entries.
    pub packages: Vec<(String, Option<String>, usize)>,
    /// Bundled packages that the signals of the project match and that the
    /// project did not install, with the reason.
    pub recommended: Vec<(String, String)>,
    /// Bundled packages that the project did not tether and whose entries
    /// the session can use: activated, not installed.
    pub activated: Vec<String>,
}

/// The library that the session uses. A reload of the project guidance
/// replaces it; a reader keeps the library that it has.
#[derive(Debug, Clone)]
pub struct Shared(std::sync::Arc<std::sync::RwLock<std::sync::Arc<Library>>>);

impl Shared {
    pub fn new(library: Library) -> Shared {
        Shared(std::sync::Arc::new(std::sync::RwLock::new(std::sync::Arc::new(library))))
    }

    pub fn get(&self) -> std::sync::Arc<Library> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, library: Library) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = std::sync::Arc::new(library);
    }
}

impl Default for Shared {
    fn default() -> Shared {
        Shared::new(Library::empty(String::new()))
    }
}

/// The user extension directory: `guidance` next to the user file.
pub fn user_dir() -> Option<PathBuf> {
    crate::config::user_path().parent().map(|dir| dir.join("guidance"))
}

/// A fingerprint of the Piton files of a project and its packages: their
/// paths, sizes and times. A change of it reloads the project guidance.
pub fn project_files_fingerprint(root: &Path) -> String {
    if piton_compile::config::find_config(root).is_none() {
        return "none".into();
    }
    let (project, _) = piton_compile::config::load(root, piton_compile::config::find_config(root).as_deref());
    let mut files = piton_compile::module::sources(&project.source_root);
    for name in piton_compile::packages::installed_names(root) {
        files.extend(piton_compile::module::sources(&piton_compile::packages::package_directory(root, &name)));
    }
    files.push(root.join(piton_compile::packages::LOCK_FILE));
    let mut joined = String::new();
    for file in files {
        if let Ok(meta) = std::fs::metadata(&file) {
            let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            joined.push_str(&format!("{}:{}:{time}\n", file.display(), meta.len()));
        }
    }
    piton_source::revision(joined.as_bytes())
}

/// The files of the bundled library, without the packages.
fn library_files() -> Vec<(String, String)> {
    bundled::FILES.iter().filter(|(p, _)| !p.starts_with("packages/")).map(|(p, t)| (p.to_string(), t.to_string())).collect()
}

/// One guidance package that the binary embeds.
#[derive(Debug, Clone)]
pub struct Package {
    /// The short name, such as `rust`. It installs as `guidance-rust`.
    pub name: String,
    /// Each file below the package directory, with its text.
    pub files: Vec<(String, String)>,
    /// The fingerprint of the files.
    pub fingerprint: String,
}

impl Package {
    /// The name that the package installs under.
    pub fn install_name(&self) -> String {
        format!("guidance-{}", self.name)
    }

    /// The short names of the bundled packages that it depends on.
    pub fn dependencies(&self) -> Vec<String> {
        let config = self.files.iter().find(|(p, _)| p == "piton.config.pi").map(|(_, t)| t.as_str()).unwrap_or("");
        config.lines().filter_map(|l| l.trim().strip_prefix("- guidance:")).map(|n| n.trim().to_string()).collect()
    }
}

/// The guidance packages that the binary embeds, by name.
// piton: GuidancePackages.bundled
pub fn bundled_packages() -> Vec<Package> {
    let mut packages: Vec<Package> = Vec::new();
    for (path, text) in bundled::FILES {
        let Some(rest) = path.strip_prefix("packages/") else { continue };
        let Some((name, file)) = rest.split_once('/') else { continue };
        match packages.iter_mut().find(|p| p.name == name) {
            Some(package) => package.files.push((file.to_string(), text.to_string())),
            None => packages.push(Package { name: name.to_string(), files: vec![(file.to_string(), text.to_string())], fingerprint: String::new() }),
        }
    }
    for package in &mut packages {
        package.files.sort();
        let joined: String = package.files.iter().map(|(p, t)| format!("{p}\0{t}\0")).collect();
        package.fingerprint = piton_source::revision(joined.as_bytes());
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    packages
}

/// Writes a bundled package to the user cache and returns its directory.
/// `piton tether guidance:<name>` reads it there as a plain directory.
pub fn materialize_package(name: &str) -> Result<(PathBuf, Package), String> {
    let package = bundled_packages().into_iter().find(|p| p.name == name).ok_or_else(|| {
        let names: Vec<String> = bundled_packages().iter().map(|p| p.name.clone()).collect();
        format!("Piton bundles no guidance package `{name}`; it has {}", names.join(", "))
    })?;
    let files: Vec<(String, String)> = package.files.iter().map(|(p, t)| (format!("{}/{p}", package.name), t.clone())).collect();
    let (dir, _) = materialize_in(&cache_dir().join("packages"), &files, &format!("{}/piton.config.pi", package.name))?;
    Ok((dir.join(&package.name), package))
}

/// The entries of all bundled packages, compiled once. The harness uses
/// them to recommend packages that a project did not install.
pub fn catalogue() -> Result<&'static Vec<Entry>, String> {
    static CATALOGUE: std::sync::OnceLock<Result<Vec<Entry>, String>> = std::sync::OnceLock::new();
    CATALOGUE
        .get_or_init(|| {
            // A project that has each package installed in tethers/.
            let mut files = vec![
                ("piton.config.pi".to_string(), "use @piton/config\n\nexport piton-config Config:\n    root: ./lib\n".to_string()),
                ("lib/index.pi".to_string(), "// The packages are in tethers/.\n".to_string()),
            ];
            for package in bundled_packages() {
                for (path, text) in &package.files {
                    if let Some(rest) = path.strip_prefix("lib/") {
                        files.push((format!("tethers/{}/{rest}", package.install_name()), text.clone()));
                    }
                }
            }
            let (dir, _) = materialize_in(&cache_dir().join("catalogue"), &files, "piton.config.pi")?;
            let compilation = compile_project(&dir)?;
            let errors = errors(&compilation, &dir);
            if !errors.is_empty() {
                return Err(format!("the bundled packages have {} errors:\n{}", errors.len(), errors.iter().take(30).cloned().collect::<Vec<_>>().join("\n")));
            }
            let model = Model::new(&compilation);
            let (entries, problems) = checked_entries(&model, &dir, &piton_compile::packages::Lock::default());
            if !problems.is_empty() {
                return Err(format!("the bundled packages have {} malformed entries:\n{}", problems.len(), problems.join("\n")));
            }
            Ok(entries)
        })
        .as_ref()
        .map_err(|e| e.clone())
}

/// The cache directory of the guidance: compiled copies by fingerprint and
/// cached selection decisions.
pub fn cache_root() -> PathBuf {
    cache_dir()
}

fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_CACHE_HOME").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join("piton/guidance");
    }
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".cache/piton/guidance"),
        None => std::env::temp_dir().join("piton-guidance"),
    }
}

/// The files of a directory below it, as relative paths and text.
fn read_tree(dir: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().is_some_and(|e| e == "pi") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    out.push((piton_source::relative(root, &path), text));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Writes files to a directory named by their fingerprint, once. The write
/// goes to a staging directory first, so a reader never sees half of it.
fn materialize(files: &[(String, String)]) -> Result<(PathBuf, String), String> {
    materialize_in(&cache_dir(), files, "piton.config.pi")
}

pub(crate) use bundled::SPECIFICATION;

/// Writes the specification of Piton to the cache, once.
// piton: InstructionLibrary.knowledge
pub(crate) fn materialize_specification(files: &[(String, String)]) -> Result<PathBuf, String> {
    materialize_in(&cache_dir().join("specification"), files, "piton.config.pi").map(|(dir, _)| dir)
}

/// Writes files below `base`, in a directory named by their fingerprint.
/// `marker` is a file that shows a complete copy.
fn materialize_in(base: &Path, files: &[(String, String)], marker: &str) -> Result<(PathBuf, String), String> {
    let mut joined = String::new();
    for (path, text) in files {
        joined.push_str(path);
        joined.push('\0');
        joined.push_str(text);
        joined.push('\0');
    }
    let fingerprint = piton_source::revision(joined.as_bytes());
    let dir = base.join(&fingerprint);
    if dir.join(marker).is_file() {
        return Ok((dir, fingerprint));
    }
    let staging = base.join(format!(".{fingerprint}.{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    for (path, text) in files {
        let target = staging.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| format!("cannot write the guidance cache {}: {e}", staging.display()))?;
        std::fs::write(&target, text).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    }
    if std::fs::rename(&staging, &dir).is_err() {
        // Another process wrote the same files first.
        let _ = std::fs::remove_dir_all(&staging);
    }
    Ok((dir, fingerprint))
}

impl Library {
    /// The bundled library alone, for tests and as the fallback.
    /// The process compiles it once.
    pub fn bundled() -> Result<Library, String> {
        static BUNDLED: std::sync::OnceLock<Result<Library, String>> = std::sync::OnceLock::new();
        BUNDLED
            .get_or_init(|| {
                let (dir, fingerprint) = materialize(&library_files())?;
                let entries = compile(&dir)?;
                Ok(Library { dir, source: BUILT_IN.into(), fingerprint, entries, overlay: Vec::new(), warnings: Vec::new(), settings: Settings::default(), packages: Vec::new(), recommended: Vec::new(), activated: Vec::new() })
            })
            .clone()
    }

    /// A library without guidance, with the reason. The harness uses it
    /// only when the bundled library cannot load.
    pub fn empty(warning: String) -> Library {
        Library {
            dir: PathBuf::new(),
            source: "none".into(),
            fingerprint: String::new(),
            entries: Vec::new(),
            overlay: Vec::new(),
            warnings: if warning.is_empty() { Vec::new() } else { vec![warning] },
            settings: Settings::default(),
            packages: Vec::new(),
            recommended: Vec::new(),
            activated: Vec::new(),
        }
    }

    /// Loads the library of a profile: its root, or the bundled files with
    /// the files of the user over them.
    pub fn load(settings: &Settings) -> Result<Library, String> {
        let mut library = match &settings.root {
            Some(root) => {
                let files = read_tree(root);
                if files.is_empty() {
                    return Err(format!("guidance_root {} holds no .pi files", root.display()));
                }
                let (dir, fingerprint) = materialize(&files)?;
                let entries = compile(&dir).map_err(|e| format!("guidance_root {}: {e}", root.display()))?;
                Library { dir, source: root.display().to_string(), fingerprint, entries, overlay: Vec::new(), warnings: Vec::new(), settings: Settings::default(), packages: Vec::new(), recommended: Vec::new(), activated: Vec::new() }
            }
            None => {
                let user = user_dir().map(|dir| read_tree(&dir)).unwrap_or_default();
                if user.is_empty() {
                    Library::bundled()?
                } else {
                    let mut files = library_files();
                    let overlay: Vec<String> = user.iter().map(|(p, _)| p.clone()).collect();
                    for (path, text) in user {
                        match files.iter_mut().find(|(p, _)| *p == path) {
                            Some(file) => file.1 = text,
                            None => files.push((path, text)),
                        }
                    }
                    files.sort();
                    let (dir, fingerprint) = materialize(&files)?;
                    match compile(&dir) {
                        Ok(entries) => Library {
                            dir,
                            source: format!("built in, with {}", user_dir().unwrap().display()),
                            fingerprint,
                            entries,
                            overlay,
                            warnings: Vec::new(),
                            settings: Settings::default(),
                            packages: Vec::new(),
                            recommended: Vec::new(),
            activated: Vec::new(),
                        },
                        Err(error) => {
                            let mut library = Library::bundled()?;
                            library.warnings.push(format!("the guidance of {} was not used: {error}", user_dir().unwrap().display()));
                            library
                        }
                    }
                }
            }
        };
        library.settings = settings.clone();
        for name in settings.exclude.iter().chain(&settings.include) {
            if library.get(name).is_none() {
                library.warnings.push(format!("the profile names guidance {name}, which the library does not have"));
            }
        }
        Ok(library)
    }

    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// The effective library of a project: this library, then the guidance
    /// of the installed packages, then the guidance of the project. A name
    /// that an earlier source has stays with that source.
    // piton: InstructionLibrary.sources
    pub fn with_project(&self, root: &Path) -> Library {
        let mut library = self.project_sources(root);
        library.activate();
        library
    }

    /// The bundled packages that the project did not tether join the
    /// library as activated entries, unless the project turns activation
    /// off or restricts it. A name of the library or the project wins.
    // piton: GuidancePackages.activation
    pub fn activate(&mut self) {
        self.entries.retain(|e| !e.activated && e.origin != crate::reference::ORIGIN);
        self.activated.clear();
        // piton: InstructionLibrary.knowledge
        if self.source != "none" {
            match crate::reference::entries() {
                Ok(entries) => self.entries.extend(entries.iter().cloned()),
                Err(error) => self.warnings.push(error),
            }
        }
        if !self.settings.activation || self.source != BUILT_IN && !self.source.starts_with("built in") {
            return;
        }
        let Ok(catalogue) = catalogue() else { return };
        for entry in catalogue {
            let short = entry.origin.trim_start_matches("guidance-");
            if self.packages.iter().any(|(n, _, _)| *n == entry.origin) || self.settings.packages.as_ref().is_some_and(|p| !p.iter().any(|n| n == short)) {
                continue;
            }
            if self.get(&entry.name).is_some() {
                continue;
            }
            let mut entry = entry.clone();
            entry.activated = true;
            // An activated entry is advice for the work that concerns it,
            // never guidance for each context.
            entry.always = false;
            if !self.activated.contains(&entry.origin) {
                self.activated.push(entry.origin.clone());
            }
            self.entries.push(entry);
        }
    }

    /// This library with the packages and the guidance of a project.
    fn project_sources(&self, root: &Path) -> Library {
        let mut library = self.clone();
        library.entries.retain(|e| !e.activated);
        library.activated.clear();
        library.packages.clear();
        library.recommended.clear();
        if piton_compile::config::find_config(root).is_none() {
            return library;
        }
        let compilation = match compile_project(root) {
            Ok(compilation) => compilation,
            Err(error) => {
                library.warnings.push(format!("the project guidance was not read: {error}"));
                return library;
            }
        };
        let model = Model::new(&compilation);
        let lock = piton_compile::packages::Lock::load(root);
        let (mut found, problems) = checked_entries(&model, root, &lock);
        library.warnings.extend(problems);
        // Package guidance first, then the guidance of the project.
        found.sort_by_key(|e| e.origin == PROJECT);
        for mut entry in found {
            if let Some(existing) = library.get(&entry.name) {
                library.warnings.push(format!("{} in {} has the name of guidance from {}; the {} guidance is used", entry.name, entry.file, existing.origin, existing.origin));
                continue;
            }
            // piton: InstructionLibrary.levels
            if entry.level == "core" {
                library.warnings.push(format!("{} in {} is core; only the built-in library gives core guidance, so it is selected guidance", entry.name, entry.file));
                entry.level = "selected".into();
            }
            if entry.origin != PROJECT {
                match library.packages.iter_mut().find(|(n, _, _)| *n == entry.origin) {
                    Some(package) => package.2 += 1,
                    None => library.packages.push((entry.origin.clone(), entry.version.clone(), 1)),
                }
            }
            library.entries.push(entry);
        }
        library.packages.sort();
        library
    }

    /// Bundled packages that the signals match and that the project has
    /// not installed. The harness recommends them; it never installs one.
    // piton: GuidancePackages.recommendation
    pub fn recommend(&mut self, signals: &Signals) {
        let Ok(catalogue) = catalogue() else { return };
        let mut out: Vec<(String, String)> = Vec::new();
        for entry in catalogue {
            if self.packages.iter().any(|(n, _, _)| *n == entry.origin) || out.iter().any(|(n, _)| *n == entry.origin) {
                continue;
            }
            let mut project = signals.clone();
            project.words.clear();
            project.tasks.clear();
            let reasons = project.matches(entry);
            if let Some(reason) = reasons.into_iter().find(|r| r.starts_with("language") || r.starts_with("dependency")) {
                out.push((entry.origin.clone(), format!("{} matches {reason}", entry.name)));
            }
        }
        self.recommended = out;
    }

    /// A text property of the tool guidance of a tool, such as its
    /// `description`.
    // piton: InstructionLibrary.tools
    pub fn tool_text(&self, tool: &str, key: &str) -> Option<String> {
        let entry = self.entries.iter().find(|e| e.level == "tool" && e.tool == tool)?;
        entry.properties.iter().find(|(k, _)| k == key).map(|(_, v)| paragraph_of(v))
    }

    /// The next action of the event guidance of an event, when the tools
    /// permit it.
    pub fn recovery(&self, event: &str, tools: Option<&BTreeSet<String>>) -> Option<(String, String)> {
        let entry = self.entries.iter().find(|e| e.level == "event" && e.event == event && !self.settings.exclude.contains(&e.name))?;
        if tools.is_some_and(|tools| !entry.requires.iter().all(|t| tools.contains(t))) {
            return None;
        }
        let text = entry.properties.iter().find(|(k, _)| k == "next").map(|(_, v)| paragraph_of(v))?;
        Some((entry.name.clone(), text))
    }

    /// The next action of an event entry, as the harness delivers it.
    pub fn event_text(&self, entry: &Entry) -> String {
        entry.properties.iter().find(|(k, _)| k == "next").map(|(_, v)| paragraph_of(v)).unwrap_or_default()
    }

    /// The entries whose paths match a project file that a read showed,
    /// for a role and its tools.
    pub fn for_path(&self, role: Role, path: &str, tools: Option<&BTreeSet<String>>) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| !e.paths.is_empty() && e.for_role(role) && !self.settings.exclude.contains(&e.name))
            .filter(|e| tools.is_none_or(|t| e.requires.iter().all(|r| t.contains(r))))
            .filter(|e| path_matches(&e.paths, path))
            .collect()
    }

    /// The core entries of a role in one part, in order, for each mode of
    /// the session.
    pub fn core(&self, role: Role, part: &str) -> Vec<&Entry> {
        let mut out: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.level == "core" && e.part == part && e.for_role(role) && !self.settings.exclude.contains(&e.name))
            .collect();
        out.sort_by(|a, b| a.order.total_cmp(&b.order).then(a.name.cmp(&b.name)));
        out
    }

    /// The entries of a discipline that the list names, in library order.
    // piton: InstructionLibrary.knowledge
    pub fn entries_of(&self, discipline: &str) -> Vec<&Entry> {
        self.entries.iter().filter(|e| e.listed() && discipline_of(e) == discipline && !self.settings.exclude.contains(&e.name)).collect()
    }

    /// The contents of one discipline, or the map of the library for `all`.
    // piton: InstructionLibrary.assistance
    pub fn overview(&self, name: &str) -> String {
        let tree = crate::tree::of_library(self);
        if name == ALL { tree.map() } else { tree.opened(name, crate::tree::STEP).unwrap_or_default() }
    }

    /// The text of the selected guidance and the catalogue, for a prompt:
    /// an index of the disciplines, each entry in its form, the catalogue
    /// and the packages that the project lacks.
    // piton: InstructionLibrary.placement
    pub fn selected_text(&self, selection: &Selection) -> String {
        let mut text = String::new();
        let groups = self.by_discipline(selection);
        // piton: InstructionLibrary.assistance
        for name in &selection.overview {
            text.push_str(&self.overview(name));
            text.push('\n');
        }
        // piton: InstructionLibrary.placement
        // The frame says what the knowledge is worth against the user, the
        // specification and the harness. It comes once, from Piton.
        if !selection.selected.is_empty() {
            if let Some(frame) = self.get("KnowledgeAuthority") {
                text.push_str(&frame.text);
                text.push_str("\n\n");
            }
        }
        if groups.len() > 1 {
            text.push_str("Knowledge for this work, by discipline:\n");
            for (title, names) in &groups {
                text.push_str(&format!("- {title}: {}\n", names.join(", ")));
            }
            text.push('\n');
        }
        // A paragraph that an earlier entry already gave is not repeated.
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (_, names) in &groups {
            for name in names {
                let Some(selected) = selection.selected.iter().find(|s| s.name == *name) else { continue };
                let Some(block) = self.entry_block(selected, selection.role) else { continue };
                let mut kept: Vec<&str> = Vec::new();
                for paragraph in block.split("\n\n") {
                    let key: String = paragraph.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
                    if key.len() < 80 || seen.insert(key) {
                        kept.push(paragraph);
                    }
                }
                text.push_str(&kept.join("\n\n"));
                // piton: KnowledgeTree.delivery
                // A short entry can look cut, so a chosen one says that it
                // is not.
                if !selection.discovery.is_empty() && !block.contains(CONCISE) {
                    text.push_str(&format!("\n\n(Whole entry: {name}.)"));
                }
                text.push_str("\n\n");
            }
        }
        if !selection.catalogue.is_empty() {
            text.push_str("## More guidance\n\nRead one with guidance_query when the task needs it:\n");
            for name in &selection.catalogue {
                if let Some(entry) = self.get(name) {
                    text.push_str(&format!("- {}: {}\n", entry.name, entry.summary));
                }
            }
            text.push('\n');
        }
        for missing in &selection.unavailable {
            text.push_str(&format!("Not installed: the package {} holds {} knowledge for this task ({}). Tell the user that `{}` installs it; do not install it yourself.\n", missing.package, missing.discipline, missing.reason, missing.command()));
        }
        text.trim_end().to_string()
    }

    /// The selected text without the frame of authority, for a block that
    /// follows one that had it.
    pub fn selected_text_plain(&self, selection: &Selection) -> String {
        let text = self.selected_text(selection);
        match self.get("KnowledgeAuthority") {
            Some(frame) => text.strip_prefix(&frame.text).map(|t| t.trim_start().to_string()).unwrap_or(text),
            None => text,
        }
    }

    /// The selected names by the title of their discipline, in the order of
    /// the selection.
    pub fn by_discipline(&self, selection: &Selection) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for selected in &selection.selected {
            let title = discipline_title(self, &selected.discipline);
            match out.iter_mut().find(|(t, _)| *t == title) {
                Some((_, names)) => names.push(selected.name.clone()),
                None => out.push((title, vec![selected.name.clone()])),
            }
        }
        // Examples come after the instructions of their discipline.
        for (_, names) in &mut out {
            names.sort_by_key(|n| self.get(n).is_some_and(|e| e.file.contains("example")));
        }
        out
    }

    /// The core entries of a part that apply in the mode of the session.
    // piton: SpecificationOnlyMode.guidance
    pub fn core_in(&self, role: Role, part: &str, spec_only: bool) -> Vec<&Entry> {
        let mode = if spec_only { SPECIFICATION_ONLY } else { HANDOFF };
        self.core(role, part).into_iter().filter(|e| e.mode.is_empty() || e.mode == mode).collect()
    }

    /// The text of the core entries of a part.
    pub fn core_text(&self, role: Role, part: &str, spec_only: bool) -> String {
        let entries = self.core_in(role, part, spec_only);
        let single = entries.len() == 1 && part != "base";
        entries
            .iter()
            .map(|e| if single || e.order <= 1.0 { e.text.clone() } else { format!("## {}\n\n{}", title(&e.name), e.text) })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The start of the last line of a concise form.
pub const CONCISE: &str = "(Concise form.";

/// The modes of a session that role guidance names.
const HANDOFF: &str = "handoff";
const SPECIFICATION_ONLY: &str = "specification-only";

/// The property that is the whole text of an entry for the author.
const AUTHOR_PART: &str = "author";

/// The name of an overview of the whole library.
pub const ALL: &str = "all";

/// What selection knows about the work.
#[derive(Debug, Clone)]
pub struct Signals {
    pub role: Role,
    pub languages: BTreeSet<String>,
    pub dependencies: BTreeSet<String>,
    pub words: BTreeSet<String>,
    pub tasks: BTreeSet<String>,
    pub model: String,
    /// The names of declarations of the application that the work concerns:
    /// named in the task, in its scope, or in a landmark of a changed file.
    pub declarations: BTreeSet<String>,
    /// Guidance that the context already has in full. Selection skips it.
    pub present: BTreeSet<String>,
    /// True for a selection at an operation boundary: only the task signals
    /// count, because the system prompt has the project signals.
    pub task_only: bool,
    /// The words of the task in order, for phrases.
    pub text: String,
    /// The task as written, with its punctuation, for its sentences.
    pub raw: String,
    /// The tools of the context. `None` filters nothing.
    pub tools: Option<BTreeSet<String>>,
    /// True for a selection at a change of activity in an implementation.
    pub activity: bool,
    /// True when the task asks a question, not for work: "Can you add ...?"
    /// asks for work.
    pub question: bool,
    /// The count of declarations of the work, for its scale.
    pub scope: usize,
    /// The context window of the model, in tokens. 0 is unknown.
    pub window: u64,
    /// The working size of the context, in tokens. 0 is unknown.
    pub working: u64,
    /// The validated discovery of the task.
    pub discovery: Option<crate::selector::Discovery>,
    /// Context of the work with less weight than the task: the earlier
    /// request of a follow-up, and the specification that the task concerns.
    pub context: String,
    /// What the agent wrote about its next step. A weak signal: it selects
    /// only within a discipline that stronger signals recognized.
    pub weak: String,
    /// The estimated tokens of the request without this guidance. 0 is
    /// unknown.
    pub used: u64,
    /// The output limit of the model, which the context must keep free.
    pub reserve: u64,
    /// The statements of the work with their importance.
    pub objectives: Vec<intent::Objective>,
}

impl Signals {
    pub fn new(role: Role) -> Signals {
        Signals {
            role,
            languages: BTreeSet::new(),
            dependencies: BTreeSet::new(),
            words: BTreeSet::new(),
            tasks: BTreeSet::new(),
            model: String::new(),
            declarations: BTreeSet::new(),
            present: BTreeSet::new(),
            task_only: false,
            text: String::new(),
            raw: String::new(),
            tools: None,
            activity: false,
            question: false,
            scope: 0,
            window: 0,
            working: 0,
            discovery: None,
            context: String::new(),
            weak: String::new(),
            used: 0,
            reserve: 0,
            objectives: Vec::new(),
        }
    }

    /// The signals of a project: its languages and its dependencies.
    pub fn project(role: Role, ctx: &crate::tools::ToolContext, model: &str) -> Signals {
        let mut signals = Signals::new(role);
        signals.model = model.to_lowercase();
        for (language, _) in &ctx.facts().languages {
            signals.languages.insert(language.to_lowercase());
        }
        // piton: InstructionLibrary.disciplines
        // A project with no source beyond its specification is new: the
        // task kind new-project recognizes the disciplines that list it.
        if ctx.facts().languages.iter().all(|(l, _)| l.eq_ignore_ascii_case("piton")) {
            signals.tasks.insert("new-project".into());
        }
        for dependency in crate::tools::docs::dependencies(&ctx.root) {
            signals.dependencies.insert(dependency.name.to_lowercase());
        }
        // A Rust project without a lock file names its dependencies in
        // Cargo.toml only.
        if let Ok(text) = std::fs::read_to_string(ctx.root.join("Cargo.toml")) {
            let mut inside = false;
            for line in text.lines().map(str::trim) {
                if line.starts_with('[') {
                    inside = line.trim_matches(['[', ']']).ends_with("dependencies");
                } else if inside {
                    if let Some((name, _)) = line.split_once('=') {
                        let name = name.trim().trim_matches('"');
                        if !name.is_empty() && !name.starts_with('#') {
                            signals.dependencies.insert(name.to_lowercase());
                        }
                    }
                }
            }
        }
        signals
    }

    /// The signals of a task alone: its words and the declarations that it
    /// names. The project signals are in the system prompt already.
    pub fn task(role: Role, text: &str, library: &Library) -> Signals {
        let mut signals = Signals::new(role);
        signals.task_only = true;
        let first = text.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or("").to_lowercase();
        // A short message such as "which styles do you have" is a question
        // without its mark. "What I want is ..." is not one.
        let words: Vec<String> = text.split_whitespace().take(15).map(str::to_lowercase).collect();
        let opens = words.len() <= 14
            && ["what", "which", "why", "how", "where", "who", "when", "does", "is", "are"].contains(&first.as_str())
            && !words.get(1).is_some_and(|w| ["i", "we", "about"].contains(&w.as_str()));
        signals.question = (text.trim_end().ends_with('?') || opens) && !["can", "could", "would", "will", "please"].contains(&first.as_str());
        signals.add_request(text, "the request", library);
        signals.add_declarations(text, library);
        signals
    }

    // piton: GuidancePreview
    /// The signals of a user message, for the session and for the preview:
    /// the message, the project, the earlier request that it continues and
    /// the specification that it concerns.
    pub fn of_message(role: Role, ctx: &crate::tools::ToolContext, library: &Library, model: &str, text: &str, earlier: Option<&str>) -> Signals {
        let mut signals = Signals::task(role, text, library);
        let project = Signals::project(role, ctx, model);
        signals.model = project.model;
        signals.languages = project.languages;
        signals.dependencies = project.dependencies;
        signals.tasks.extend(project.tasks);
        // piton: InstructionLibrary.placement
        // A follow-up continues the earlier request of the conversation.
        if let Some(earlier) = earlier {
            signals.add_context(earlier);
        }
        // The specification that the request concerns is context: what the
        // application is, its targets and its components.
        let query = format!("{text} {}", earlier.unwrap_or(""));
        let (spec, names) = specification_context(&ctx.root, &[], Some(&query), 4);
        signals.add_context(&spec);
        signals.declarations.extend(names);
        signals
    }

    // piton: GuidancePreview
    /// The signals of a handed-off work, for the session and for the
    /// preview. `names` are the declarations of the work.
    pub fn of_work(role: Role, ctx: &crate::tools::ToolContext, library: &Library, model: &str, task: &str, names: &[String], priority: Option<&str>) -> Signals {
        let mut signals = Signals::project(role, ctx, model);
        // piton: InstructionLibrary.placement
        // The words of the resolved specification select, not the
        // frame of the task that the harness writes around it.
        signals.add_words(&specification_words(task));
        // piton: spec/scope/tooling/cli/ChatGuidance.pi#ProjectGuidance.association
        // The declarations of the task and the landmarks of the code
        // that it names select the guidance that applies to them.
        signals.add_declarations(task, library);
        signals.add_landmarks(task);
        signals.scope = names.len();
        // piton: InstructionLibrary.placement
        // The resolved declarations of the work, with their parents and
        // the declarations that they reference, select as units.
        if !names.is_empty() {
            let (spec, found) = specification_context(&ctx.root, names, None, 16);
            signals.add_words(&spec);
            signals.declarations.extend(found);
        }
        signals.used = crate::usage::estimate_tokens(task);
        // piton: InstructionLibrary.intent
        // The objectives come from the resolved specification and the
        // brief, never from the conversation.
        signals.set_objectives(intent::of_work(library, task, priority));
        signals
    }

    // piton: InstructionLibrary.intent
    /// Adds a request with its objectives. The terms of an exclusion select
    /// nothing, and behaviour to preserve is context of the work.
    pub fn add_request(&mut self, text: &str, source: &str, library: &Library) {
        let objectives = intent::read(library, text, source);
        let before = self.raw.len();
        self.add_objectives(objectives, text);
        // The sentences stay as the user wrote them: the capitals of the
        // names, and what the work excludes or keeps.
        self.raw.truncate(before);
        self.raw.push_str(text);
        self.raw.push_str("\n\n");
    }

    /// Adds objectives: the words of the work, and the context of the
    /// behaviour to preserve. `text` is the fallback when no statement has
    /// two words.
    pub fn add_objectives(&mut self, objectives: Vec<intent::Objective>, text: &str) {
        use intent::Kind;
        if objectives.is_empty() {
            self.add_words(text);
            return;
        }
        self.add_words(&intent::text_of(&objectives, &[Kind::Primary, Kind::Supporting, Kind::Limited]));
        let preserved = intent::text_of(&objectives, &[Kind::Preserved]);
        if !preserved.is_empty() {
            self.add_context(&preserved);
        }
        self.add_intent_kinds(&objectives);
        self.objectives.extend(objectives);
    }

    /// The task kinds that the importance of the statements gives: guidance
    /// about intent declares them.
    fn add_intent_kinds(&mut self, objectives: &[intent::Objective]) {
        use intent::Kind;
        for (kind, task) in [(Kind::Primary, "prioritized"), (Kind::Limited, "limited-scope"), (Kind::Excluded, "exclusions")] {
            if objectives.iter().any(|o| o.kind == kind) {
                self.tasks.insert(task.to_string());
            }
        }
    }

    /// Sets the objectives of a handed-off work, whose words the signals
    /// have already. The words of the brief come in; the words of an
    /// exclusion leave unless another statement uses them; behaviour to
    /// preserve is context.
    pub fn set_objectives(&mut self, objectives: Vec<intent::Objective>) {
        use intent::Kind;
        for o in objectives.iter().filter(|o| o.source == "the execution brief" && o.kind != Kind::Excluded) {
            self.add_words(&o.subject);
        }
        let kept = intent::text_of(&objectives, &[Kind::Primary, Kind::Supporting, Kind::Limited]).to_lowercase();
        for o in objectives.iter().filter(|o| o.kind == Kind::Excluded) {
            for word in o.subject.split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| w.len() >= 2) {
                let word = word.to_lowercase();
                if !kept.split(|c: char| !(c.is_alphanumeric() || c == '-')).any(|k| k == word) {
                    self.words.remove(&word);
                    self.text = self.text.replace(&format!(" {word} "), " ");
                }
            }
        }
        let preserved = intent::text_of(&objectives, &[Kind::Preserved]);
        if !preserved.is_empty() {
            self.add_context(&preserved);
        }
        self.objectives.extend(objectives);
    }

    /// The text of the primary objectives.
    pub fn primary_text(&self) -> String {
        intent::text_of(&self.objectives, &[intent::Kind::Primary])
    }

    /// Adds the names of declarations that a text names and that guidance
    /// applies to, such as `@BooleanOperations` or `Geometry.BooleanOperations`.
    pub fn add_declarations(&mut self, text: &str, library: &Library) {
        let applies: BTreeSet<&str> = library.entries.iter().flat_map(|e| e.applies.iter()).map(String::as_str).collect();
        for token in text.split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_')) {
            let token = token.trim_matches('.');
            if token.is_empty() {
                continue;
            }
            for target in &applies {
                let last = target.rsplit('.').next().unwrap_or(target);
                if *target == token || last == token || target.split('.').next() == Some(token) {
                    self.declarations.insert(token.to_string());
                }
            }
        }
    }

    /// Adds the declarations that `// piton:` landmarks in a text name.
    pub fn add_landmarks(&mut self, text: &str) {
        for line in text.lines() {
            if let Some(rest) = line.split("piton:").nth(1) {
                if let Some(name) = rest.split_whitespace().next() {
                    self.declarations.insert(name.trim_end_matches(',').to_string());
                }
            }
        }
    }

    /// Adds context of the work, such as the earlier request of a follow-up.
    pub fn add_context(&mut self, text: &str) {
        self.context.push(' ');
        self.context.push_str(text);
    }

    /// Adds the words of a text, such as the task of a handoff.
    pub fn add_words(&mut self, text: &str) {
        self.raw.push_str(text);
        self.raw.push_str("\n\n");
        for word in text.split(|c: char| !(c.is_alphanumeric() || c == '-')) {
            let word = word.trim_matches('-').to_lowercase();
            if word.len() >= 2 {
                self.text.push(' ');
                self.text.push_str(&word);
                self.words.insert(word);
            }
        }
        self.text.push(' ');
    }

    /// True when the context has each tool that the entry requires.
    pub fn permits(&self, entry: &Entry) -> bool {
        self.tools.as_ref().is_none_or(|tools| entry.requires.iter().all(|t| tools.contains(t)))
    }

    /// The reasons that an entry matches, one for each kind of signal.
    pub fn matches(&self, entry: &Entry) -> Vec<String> {
        let mut reasons = Vec::new();
        let hit = |list: &[String], set: &BTreeSet<String>| list.iter().filter(|w| set.contains(&w.to_lowercase())).cloned().collect::<Vec<_>>();
        let languages = hit(&entry.languages, &self.languages);
        if !languages.is_empty() {
            reasons.push(format!("language {}", languages.join(", ")));
        }
        let dependencies = hit(&entry.dependencies, &self.dependencies);
        if !dependencies.is_empty() {
            reasons.push(format!("dependency {}", dependencies.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
        }
        // One phrase, or two different words. One word alone can mean
        // something else, such as token in "token colour".
        let phrases: Vec<String> = entry.words.iter().filter(|w| w.contains(' ') && self.text.contains(&format!(" {} ", w.to_lowercase()))).cloned().collect();
        let words = hit(&entry.words, &self.words);
        if !phrases.is_empty() {
            reasons.push(format!("phrase {}", phrases.iter().take(2).cloned().collect::<Vec<_>>().join(", ")));
        } else if words.len() >= 2 {
            reasons.push(format!("words {}", words.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
        }
        let tasks = hit(&entry.tasks, &self.tasks);
        if !tasks.is_empty() {
            reasons.push(format!("task {}", tasks.join(", ")));
        }
        if entry.models.iter().any(|m| !self.model.is_empty() && self.model.contains(&m.to_lowercase())) {
            reasons.push(format!("model {}", self.model));
        }
        // A declaration matches its own name, its anchor, or a property of it.
        let applied: Vec<&String> = entry
            .applies
            .iter()
            .filter(|target| {
                self.declarations.iter().any(|d| {
                    *target == d || target.starts_with(&format!("{d}.")) || d.starts_with(&format!("{target}.")) || target.rsplit('.').next() == Some(d.as_str())
                })
            })
            .collect();
        if !applied.is_empty() {
            reasons.push(format!("applies to {}", applied.iter().take(3).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
        }
        reasons
    }
}

/// The words of the specification in an implementation task: the names
/// and the values of the declarations, without the frame that the harness
/// writes around them, such as headings, fingerprints and the impact.
// piton: InstructionLibrary.placement
pub fn specification_words(task: &str) -> String {
    let frame = ["#", "anchor \u{b7}", "Declared at", "Fingerprint", "Impact follows", "No code landmarks", "Implement the", "Repair the", "Changed declarations", "An earlier", "Affected through", "No other declaration", "```", "- `", "The resolved specification below", "An outcome that no check", "The implementer linked", "Declarations that the code"];
    let mut out = String::new();
    for line in task.lines() {
        let line = line.trim();
        if line.is_empty() || frame.iter().any(|f| line.starts_with(f)) || line.split_whitespace().next().is_some_and(|w| w.parse::<u32>().is_ok()) {
            continue;
        }
        // `- **Canvas** — declared here, spec/app.pi:3` gives `Canvas`.
        if let Some(rest) = line.strip_prefix("- **") {
            if let Some((name, _)) = rest.split_once("**") {
                out.push_str(name);
                out.push('\n');
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The resolved specification of declarations, as context of a
/// selection: each declaration with its inherited and composed values, the
/// names of its parents, and the names and descriptions of the
/// declarations that it references. `names` are keys or names; `query`
/// adds the declarations that its words find. Guidance declarations never
/// count. The result is the text and the names of the declarations.
// piton: InstructionLibrary.placement
pub fn specification_context(root: &Path, names: &[String], query: Option<&str>, limit: usize) -> (String, BTreeSet<String>) {
    let mut text = String::new();
    let mut found: BTreeSet<String> = BTreeSet::new();
    if piton_compile::config::find_config(root).is_none() {
        return (text, found);
    }
    let Ok(compilation) = compile_project(root) else { return (text, found) };
    let model = Model::new(&compilation);
    let store = compilation.store();
    let mut targets: Vec<Decl> = Vec::new();
    for name in names {
        let decl = model.decl_by_key(name).or_else(|| model.all().into_iter().find(|d| model.name(*d) == name.as_str()));
        if let Some(decl) = decl {
            if !targets.contains(&decl) {
                targets.push(decl);
            }
        }
    }
    if let Some(query) = query {
        for hit in model.search(query, limit * 2) {
            if let Some(decl) = model.decl_by_key(&hit.key) {
                if !targets.contains(&decl) && hit.score >= 40 {
                    targets.push(decl);
                }
            }
        }
    }
    fn strings(json: &Json, out: &mut Vec<String>) {
        match json {
            Json::String(s) => out.push(s.clone()),
            Json::Array(items) => items.iter().for_each(|i| strings(i, out)),
            Json::Object(map) => {
                for (key, value) in map {
                    if key != "$ref" && !key.to_lowercase().contains("fingerprint") {
                        strings(value, out);
                    }
                }
            }
            _ => {}
        }
    }
    for decl in targets.into_iter().filter(|d| model.source(*d) == piton_query::DeclSource::Project && !model.is_guidance(*d)).take(limit) {
        let Decl::Anchor(anchor) = decl else { continue };
        let def = store.anchor(anchor);
        found.insert(def.name.clone());
        let mut unit = vec![def.name.clone(), def.keyword.clone()];
        unit.extend(def.bases.iter().map(|b| store.anchor(*b).name.clone()));
        let mut values = Vec::new();
        strings(&Json::Object(piton_query::canon::resolved_properties(&model, anchor)), &mut values);
        unit.extend(values);
        // The declarations that it references keep the relation visible:
        // an application, its implementation target, its components.
        for edge in model.graph().dependencies_of(decl).iter().take(12) {
            if model.source(edge.to) != piton_query::DeclSource::Project || model.is_guidance(edge.to) {
                continue;
            }
            let summary = model.summary(edge.to);
            unit.push(summary.name.clone());
            if let Some(description) = summary.description {
                unit.push(description);
            }
        }
        let joined = unit.join(" ");
        let words: Vec<&str> = joined.split_whitespace().take(600).collect();
        text.push_str(&words.join(" "));
        text.push('\n');
    }
    (text, found)
}

/// True when a project path matches one glob of a list.
pub fn path_matches(globs: &[String], path: &str) -> bool {
    globs.iter().any(|g| globset::Glob::new(g).map(|g| g.compile_matcher().is_match(path)).unwrap_or(false))
}

/// One selected declaration and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    pub name: String,
    pub reason: String,
    pub tokens: u64,
    /// The discipline key: a discipline declaration or a package.
    pub discipline: String,
    pub form: Form,
    /// The importance of the entry for the work, the evidence of its match
    /// and the steps of the relation that reached it. They decide what
    /// stays when the budget is short.
    pub priority: Priority,
    pub score: u32,
    pub depth: u8,
}

impl Selected {
    /// How the entry came: matched, start point, prerequisite, relation,
    /// discovery, profile or always.
    // piton: ContextInspector.detail
    pub fn via(&self) -> &'static str {
        let r = self.reason.as_str();
        if r.starts_with("included by") {
            "prerequisite"
        } else if r.starts_with("companion of") || r.starts_with("specialization of") || r.starts_with("verifies") {
            "relation"
        } else if r.contains("the discovery of the task") {
            "discovery"
        } else if r.starts_with("start point") || r.starts_with("entry point") {
            "start point"
        } else if r.starts_with("the profile") {
            "profile"
        } else if r.contains("marks it always") {
            "always"
        } else if r.starts_with("the earlier work") {
            "earlier work"
        } else if r.starts_with("the agent says") {
            "activity"
        } else {
            "matched"
        }
    }
}

/// The guidance of one prompt.
#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub role: Option<Role>,
    pub selected: Vec<Selected>,
    /// Names that matched but did not fit, with the reason.
    pub dropped: Vec<(String, String)>,
    /// The disciplines whose full contents the user asks for.
    pub overview: Vec<String>,
    /// Names that the prompt lists for retrieval.
    pub catalogue: Vec<String>,
    /// Entries that only weak signals match: in the catalogue, with the
    /// reason.
    pub available: Vec<(String, String)>,
    pub tokens: u64,
    /// The disciplines that the work concerns.
    pub disciplines: Vec<Recognized>,
    /// Disciplines of packages that the project did not install.
    pub unavailable: Vec<Unavailable>,
    /// The scale of the task and the budget that it gave.
    pub tier: Tier,
    pub budget: u64,
    /// The lines of the discovery that chose the disciplines.
    pub discovery: Vec<String>,
    /// Chosen disciplines whose technology the specification does not name.
    pub unconfirmed: Vec<String>,
    /// Disciplines of the work that bring nothing to the role, with the
    /// reason.
    pub withheld: Vec<(String, String)>,
    /// The bundled packages that are not tethered and that the selected
    /// entries come from.
    pub activated: Vec<String>,
    /// The estimated tokens of the request without this guidance, and the
    /// room that the context has, when the window is known.
    pub request: u64,
    pub room: Option<u64>,
    /// The estimated tokens of the rendered guidance over the budget that
    /// the mandatory entries keep, and the exact bytes of that text.
    pub overflow: u64,
    pub bytes: usize,
    /// The objectives of the work, with their kind and source.
    pub objectives: Vec<intent::Objective>,
}

impl Selection {
    pub fn names(&self) -> Vec<String> {
        self.selected.iter().map(|s| s.name.clone()).collect()
    }
}

/// Compiles a project with each source below its root and each file of
/// its installed packages, also those that nothing imports.
pub(crate) fn compile_project(dir: &Path) -> Result<piton_compile::Compilation, String> {
    let config = piton_compile::config::find_config(dir);
    let (mut project, diagnostics) = piton_compile::config::load(dir, config.as_deref());
    if diagnostics.has_errors() {
        let first = diagnostics.iter().find(|d| d.is_error()).map(|d| d.message.clone()).unwrap_or_default();
        return Err(format!("the configuration at {} has errors: {first}", dir.display()));
    }
    let mut also = Vec::new();
    for name in piton_compile::packages::installed_names(dir) {
        also.extend(piton_compile::module::sources(&piton_compile::packages::package_directory(dir, &name)));
    }
    if !project.entry.is_file() {
        match piton_compile::module::sources(&project.source_root).first().or(also.first()) {
            Some(first) => project = project.with_entry(first),
            None => return Err(format!("{} has no Piton sources", dir.display())),
        }
    }
    Ok(piton_compile::Compilation::build_workspace(project, Default::default(), &also))
}

/// The errors of a compilation, each with its file.
pub(crate) fn errors(compilation: &piton_compile::Compilation, dir: &Path) -> Vec<String> {
    compilation
        .diagnostics
        .iter()
        .chain(compilation.evaluation.iter().map(|(_, d)| d))
        .filter(|d| d.is_error())
        .map(|d| format!("{}: {}", piton_source::relative(dir, &d.file), d.message))
        .collect()
}

/// Compiles a library directory into its entries. An error fails it.
fn compile(dir: &Path) -> Result<Vec<Entry>, String> {
    let compilation = compile_project(dir)?;
    let errors = errors(&compilation, dir);
    if !errors.is_empty() {
        return Err(format!("{} errors, the first: {}", errors.len(), errors[0]));
    }
    let model = Model::new(&compilation);
    let (mut entries, problems) = checked_entries(&model, dir, &piton_compile::packages::Lock::default());
    if !problems.is_empty() {
        return Err(format!("{} malformed entries: {}", problems.len(), problems.join("; ")));
    }
    for entry in &mut entries {
        entry.origin = BUILT_IN.into();
    }
    Ok(entries)
}

/// The guidance entries of a compiled project, and the problems of entries
/// that would otherwise go silently: a summary that is not one text, or
/// metadata with the wrong shape.
fn checked_entries(model: &Model, root: &Path, lock: &piton_compile::packages::Lock) -> (Vec<Entry>, Vec<String>) {
    let mut problems = Vec::new();
    let mut entries = guidance_entries(model, root, root, lock, &mut problems);
    // The scopes of the library itself, else those of the bundled library.
    let scopes = scopes_of(&entries).or_else(|| Library::bundled().ok().and_then(|l| scopes_of(&l.entries))).unwrap_or_default();
    apply_scopes(&mut entries, &scopes);
    (entries, problems)
}

/// The properties that render only for some roles, from the reference
/// guidance RoleScopes: property name to roles.
// piton: InstructionLibrary.levels
fn scopes_of(entries: &[Entry]) -> Option<BTreeMap<String, Vec<String>>> {
    let entry = entries.iter().find(|e| e.name == "RoleScopes")?;
    let (_, value) = entry.properties.iter().find(|(k, _)| k == "scopes")?;
    let map = value.as_object()?;
    Some(map.iter().map(|(k, v)| (k.clone(), strings(v))).collect())
}

/// Renders the text of each role of each entry that has scoped
/// properties. Disciplines, tools and events have no role parts.
fn apply_scopes(entries: &mut [Entry], scopes: &BTreeMap<String, Vec<String>>) {
    for entry in entries.iter_mut() {
        if !matches!(entry.level.as_str(), "selected" | "demand") {
            continue;
        }
        entry.scoped = entry.properties.iter().filter_map(|(k, _)| scopes.get(k).map(|roles| (k.clone(), roles.clone()))).collect();
        if entry.scoped.is_empty() {
            continue;
        }
        for role in entry.roles.clone() {
            // The part for the author is its whole text.
            let own = role == Role::Author.as_str() && entry.properties.iter().any(|(k, _)| k == AUTHOR_PART);
            let visible: Vec<(String, Json)> = entry.properties.iter().filter(|(k, _)| if own { k == AUTHOR_PART } else { scopes.get(k).is_none_or(|roles| roles.contains(&role)) }).cloned().collect();
            let text = render(&visible);
            if text != entry.text {
                let tokens = crate::usage::estimate_tokens(&text);
                entry.parts.push((role, text, tokens));
            }
        }
    }
}

/// The guidance entries of a compiled project: its own declarations and
/// those of its installed packages. `root` is the project root.
// piton: InstructionLibrary.sources
fn guidance_entries(model: &Model, root: &Path, _library: &Path, lock: &piton_compile::packages::Lock, problems: &mut Vec<String>) -> Vec<Entry> {
    let store = model.compilation.store();
    let tethers = root.join(piton_compile::packages::TETHERS);
    let mut entries = Vec::new();
    for decl in model.all() {
        let Decl::Anchor(anchor) = decl else { continue };
        let def = store.anchor(anchor);
        if def.is_abstract || !model.is_guidance(decl) {
            continue;
        }
        let path = model.module_path(decl);
        let (origin, version) = match model.source(decl) {
            piton_query::DeclSource::Bundled => continue,
            piton_query::DeclSource::Package => {
                let name = path.strip_prefix(&tethers).ok().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();
                let version = lock.get(&name).and_then(|i| i.commit.clone());
                (name, version)
            }
            piton_query::DeclSource::Project => (PROJECT.to_string(), None),
        };
        let mut entry = Entry {
            name: def.name.clone(),
            file: piton_source::relative(root, path),
            origin,
            version,
            activated: false,
            applies: Vec::new(),
            always: false,
            summary: String::new(),
            level: "demand".into(),
            part: "role".into(),
            roles: Vec::new(),
            order: 50.0,
            languages: Vec::new(),
            dependencies: Vec::new(),
            words: Vec::new(),
            tasks: Vec::new(),
            models: Vec::new(),
            includes: Vec::new(),
            see: Vec::new(),
            discipline: None,
            companions: Vec::new(),
            verified_by: Vec::new(),
            conflicts: Vec::new(),
            essentials: Vec::new(),
            brief: None,
            specializations: Vec::new(),
            specializes: Vec::new(),
            members: Vec::new(),
            within: None,
            implies: Vec::new(),
            synonyms: Vec::new(),
            ambiguous: Vec::new(),
            sources: Vec::new(),
            technologies: Vec::new(),
            situations: Vec::new(),
            package: None,
            paths: Vec::new(),
            requires: Vec::new(),
            tool: String::new(),
            event: String::new(),
            mode: String::new(),
            properties: Vec::new(),
            text: String::new(),
            tokens: 0,
            fingerprint: String::new(),
            parts: Vec::new(),
            scoped: Vec::new(),
        };
        for (name, value) in def.properties.iter() {
            let json = piton_query::canon::value(model, value);
            // A prose line of the form `word: text` can turn a value into a
            // dictionary. Metadata of the wrong shape is a problem.
            let list = ["roles", "languages", "dependencies", "words", "tasks", "models", "includes", "see", "paths", "requires", "companions", "verifiedBy", "conflicts", "essentials", "implies", "synonyms", "ambiguous", "sources", "technologies", "situations", "specializations", "specializes"];
            let text = ["summary", "level", "part", "tool", "event", "discipline", "within", "package", "brief"];
            if (list.contains(&name.as_str()) && !json.is_array()) || (text.contains(&name.as_str()) && !json.is_string() && !json.is_null()) {
                problems.push(format!("{}.{name} in {} does not have the form of metadata; a prose key of this name, or a line such as `word: text`, can cause this", def.name, piton_source::relative(root, path)));
            }
            match name.as_str() {
                "summary" => entry.summary = json.as_str().unwrap_or("").to_string(),
                "level" => entry.level = json.as_str().unwrap_or("demand").to_string(),
                "part" => entry.part = json.as_str().unwrap_or("role").to_string(),
                "order" => entry.order = json.as_f64().unwrap_or(50.0),
                "roles" => entry.roles = strings(&json),
                "languages" => entry.languages = strings(&json),
                "dependencies" => entry.dependencies = strings(&json),
                "words" => entry.words = strings(&json),
                "tasks" => entry.tasks = strings(&json),
                "models" => entry.models = strings(&json),
                "includes" => entry.includes = strings(&json),
                "see" => entry.see = strings(&json),
                "discipline" => entry.discipline = json.as_str().map(str::to_string),
                "within" => entry.within = json.as_str().map(str::to_string),
                "companions" => entry.companions = strings(&json),
                "verifiedBy" => entry.verified_by = strings(&json),
                "conflicts" => entry.conflicts = strings(&json),
                "essentials" => entry.essentials = strings(&json),
                "brief" => entry.brief = json.as_str().map(str::to_string),
                "specializations" => entry.specializations = strings(&json),
                "specializes" => entry.specializes = strings(&json),
                "implies" => entry.implies = strings(&json),
                "synonyms" => entry.synonyms = groups(&json),
                "ambiguous" => entry.ambiguous = strings(&json),
                "sources" => entry.sources = strings(&json),
                "technologies" => entry.technologies = strings(&json),
                "situations" => entry.situations = strings(&json),
                "package" => entry.package = json.as_str().map(str::to_string),
                "appliesTo" => entry.applies = references(&json),
                "always" => entry.always = json.as_bool().unwrap_or(false),
                "paths" => entry.paths = strings(&json),
                "requires" => entry.requires = strings(&json),
                "tool" => entry.tool = json.as_str().unwrap_or("").to_string(),
                "event" => entry.event = json.as_str().unwrap_or("").to_string(),
                "mode" => entry.mode = json.as_str().unwrap_or("").to_string(),
                _ => entry.properties.push((name.clone(), json)),
            }
        }
        // A discipline is not text: its start points come from `entries`.
        if entry.level == "discipline" {
            if let Some(index) = entry.properties.iter().position(|(k, _)| k == "entries") {
                entry.members = strings(&entry.properties.remove(index).1);
            }
            entry.properties.clear();
        }
        if entry.summary.is_empty() {
            problems.push(format!("{} in {} has no summary as one text, so it is not guidance", def.name, entry.file));
            continue;
        }
        entry.text = render(&entry.properties);
        entry.tokens = crate::usage::estimate_tokens(&entry.text);
        entry.fingerprint = piton_source::revision(entry.text.as_bytes());
        entries.push(entry);
    }
    entries.sort_by(|a, b| a.file.cmp(&b.file).then(a.name.cmp(&b.name)));
    entries
}

/// The declaration names of a list of references: the anchor name, and the
/// property path after it, such as `Geometry.BooleanOperations`.
fn references(json: &Json) -> Vec<String> {
    match json {
        Json::Array(items) => items.iter().flat_map(references).collect(),
        Json::Object(map) => match map.get("$ref").and_then(Json::as_str) {
            Some(key) => vec![short(key)],
            None => Vec::new(),
        },
        Json::String(text) => vec![reference_names(text).trim().to_string()],
        _ => Vec::new(),
    }
}

/// The groups of a list of lists, each in lower case. A single term is a
/// group of one.
fn groups(json: &Json) -> Vec<Vec<String>> {
    match json {
        Json::Array(items) => items
            .iter()
            .map(|item| strings(item).into_iter().map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect::<Vec<_>>())
            .filter(|g| !g.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// The strings of a list value. A reference gives the name of its target.
fn strings(json: &Json) -> Vec<String> {
    match json {
        Json::Array(items) => items.iter().flat_map(strings).collect(),
        Json::String(text) => vec![reference_names(text)],
        Json::Object(map) => match map.get("$ref").and_then(Json::as_str) {
            Some(key) => vec![short(key)],
            None => Vec::new(),
        },
        Json::Null => Vec::new(),
        other => vec![other.to_string()],
    }
}

/// The name of a declaration key, such as `lib/core/core.pi#Identity`.
fn short(key: &str) -> String {
    key.rsplit('#').next().unwrap_or(key).to_string()
}

/// A text with each `@{key}` as the name of its target.
pub(crate) fn reference_names(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("@{") {
        out.push_str(&rest[..start]);
        match rest[start..].find('}').filter(|end| rest[start..start + end].contains('#')) {
            Some(end) => {
                out.push_str(&short(&rest[start + 2..start + end]));
                rest = &rest[start + end + 1..];
            }
            None => {
                // Literal text such as an escaped `@{Name}` stays.
                out.push_str("@{");
                rest = &rest[start + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A camelCase or PascalCase key as a title: `beforeTheHandoff` gives
/// `Before The Handoff`.
/// The text of a value as one paragraph.
fn paragraph_of(value: &Json) -> String {
    let mut out = String::new();
    render_value(value, 3, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn title(key: &str) -> String {
    // A name of the specification of Piton stays as guidance_query reads it.
    if key.contains('/') {
        return key.to_string();
    }
    let mut out = String::new();
    let mut previous_lower = false;
    for (index, c) in key.chars().enumerate() {
        if index == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() && previous_lower {
            out.push(' ');
            out.push(c);
        } else {
            out.push(c);
        }
        previous_lower = c.is_lowercase() || c.is_ascii_digit();
    }
    out
}

/// Renders the text properties of an entry. A property named `text` has no
/// heading.
pub fn render(properties: &[(String, Json)]) -> String {
    let mut out = String::new();
    let single = properties.len() == 1;
    for (key, value) in properties {
        if key != "text" && !single {
            out.push_str(&format!("### {}\n\n", title(key)));
        }
        render_value(value, 4, &mut out);
        out.push('\n');
    }
    out.trim().to_string()
}

fn paragraph(text: &str) -> String {
    let text = reference_names(text);
    if text.contains("```") {
        text
    } else {
        text.replace('\n', "\n\n")
    }
}

fn render_value(value: &Json, level: usize, out: &mut String) {
    match value {
        Json::String(text) => {
            out.push_str(&paragraph(text));
            out.push_str("\n\n");
        }
        Json::Array(items) => {
            render_list(items, 0, out);
            out.push('\n');
        }
        Json::Object(map) if map.contains_key("$mixed") => {
            for item in map["$mixed"].as_array().into_iter().flatten() {
                match item {
                    Json::Object(entry) if !entry.contains_key("$ref") && !entry.contains_key("$embeds") => {
                        for (key, value) in entry {
                            out.push_str(&format!("{} {}\n\n", "#".repeat(level.min(6)), title(key)));
                            render_value(value, level + 1, out);
                        }
                    }
                    other => render_value(other, level, out),
                }
            }
        }
        Json::Object(map) if map.contains_key("$ref") => {
            out.push_str(&short(map["$ref"].as_str().unwrap_or("")));
            out.push_str("\n\n");
        }
        Json::Object(map) if map.contains_key("$embeds") => {
            out.push_str(&short(map["$embeds"].as_str().unwrap_or("")));
            out.push_str("\n\n");
        }
        Json::Object(map) => {
            for (key, value) in map {
                out.push_str(&format!("{} {}\n\n", "#".repeat(level.min(6)), title(key)));
                render_value(value, level + 1, out);
            }
        }
        Json::Null => {}
        other => {
            out.push_str(&other.to_string());
            out.push_str("\n\n");
        }
    }
}

fn render_list(items: &[Json], depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    for item in items {
        match item {
            Json::Array(inner) => render_list(inner, depth + 1, out),
            Json::String(text) => out.push_str(&format!("{indent}- {}\n", reference_names(text).replace('\n', " "))),
            Json::Object(map) if map.contains_key("$ref") => out.push_str(&format!("{indent}- {}\n", short(map["$ref"].as_str().unwrap_or("")))),
            other => {
                let mut inner = String::new();
                render_value(other, 5, &mut inner);
                out.push_str(&format!("{indent}- {}\n", inner.trim().replace('\n', &format!("\n{indent}  "))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(title("beforeTheHandoff"), "Before The Handoff");
        assert_eq!(title("ContextUse"), "Context Use");
        assert_eq!(title("text"), "Text");
    }

    #[test]
    fn the_bundled_library_compiles() {
        let library = Library::bundled().unwrap();
        assert!(library.entries.len() > 30, "{}", library.entries.len());
        // A prose line of the shape `word: text` becomes a key. In a list it
        // gives an object; the guidance must not hold one.
        fn keys_in_lists(value: &Json, inside: bool) -> bool {
            match value {
                Json::Array(items) => items.iter().any(|item| keys_in_lists(item, true)),
                Json::Object(map) if map.contains_key("$ref") || map.contains_key("$embeds") => false,
                Json::Object(map) => inside || map.values().any(|v| keys_in_lists(v, false)),
                _ => false,
            }
        }
        for entry in &library.entries {
            // A discipline recognizes work; it has no text.
            assert!(!entry.summary.is_empty() && (entry.level == "discipline" || !entry.text.is_empty()), "{} has a summary and text", entry.name);
            for (key, value) in &entry.properties {
                assert!(!keys_in_lists(value, false), "{}.{key} has a key inside a list: a prose line reads as a key", entry.name);
            }
            for name in entry.includes.iter().chain(&entry.see) {
                assert!(library.get(name).is_some(), "{} names {name}", entry.name);
            }
        }
        // piton: InstructionLibrary.levels
        // The text of each role: no heading inside a list item, which a
        // wrapped line of the shape `word: text` gives, and no property name
        // of the entry, which is private metadata.
        let packages = catalogue().unwrap();
        for entry in library.entries.iter().chain(packages.iter()) {
            let names: Vec<&str> = entry.properties.iter().map(|(k, _)| k.as_str()).filter(|k| k.chars().any(|c| c.is_uppercase()) && k.chars().next().is_some_and(|c| c.is_lowercase())).collect();
            for text in entry.texts() {
                for line in text.lines() {
                    assert!(!line.trim_start().starts_with("- #"), "{} has a heading inside a list item: {line}", entry.name);
                }
                for name in &names {
                    assert!(!text.contains(name), "{} names its property {name} in its text", entry.name);
                }
            }
        }
        // The list item of Wgpu that a wrapped line broke, as the
        // implementer reads it.
        let wgpu = packages.iter().find(|e| e.name == "Wgpu").unwrap().text_for(Role::Implementer);
        assert!(wgpu.contains("- Handle each result of get_current_texture in the locked release of wgpu. An outdated surface needs a new configuration"), "{wgpu}");
        assert!(!wgpu.contains("Version\n"), "{wgpu}");
        if std::env::var_os("PITON_GUIDANCE_DUMP").is_some() {
            for role in [Role::Author, Role::Implementer, Role::Reviewer] {
                let core: Vec<String> = ["base", "harness", "piton", "role"].iter().map(|p| library.core_text(role, p, false)).collect();
                let selection = library.select(&Signals::new(role));
                eprintln!("==== {} core {} tokens\n{}\n---- selected\n{}", role.as_str(), crate::usage::estimate_tokens(&core.join("\n\n")), core.join("\n\n"), library.selected_text(&selection));
            }
        }
    }

    #[test]
    fn references_become_names() {
        assert_eq!(reference_names("see @{lib/a.pi#Other} and @{lib/b.pi#X.y}"), "see Other and X.y");
        assert_eq!(reference_names("write @{Other} to refer"), "write @{Other} to refer");
    }
}

#[cfg(test)]
mod package_tests {
    use super::*;

    // piton: GuidancePackages.bundled
    #[test]
    fn the_bundled_library_holds_no_specialized_guidance() {
        let library = Library::bundled().unwrap();
        for name in ["Rust", "TypeScript", "Python", "Go", "Graphics", "GraphicsVerification", "ComputationalGeometry", "DesktopUi", "WebUi", "Databases", "Networking", "Security", "Wgpu", "Egui"] {
            assert!(library.get(name).is_none(), "{name} is not bundled");
        }
        assert!(library.entries.iter().all(|e| e.origin == BUILT_IN));
    }

    // piton: InstructionLibrary.levels
    /// The author gets the craft of an entry only when the craft is its own.
    #[test]
    fn each_shared_entry_has_a_part_for_the_author() {
        let own = ["SpecificationDesign", "HistoricalInterfaces", "DefectDiagnosis"];
        for entry in catalogue().unwrap() {
            let shared = entry.for_role(Role::Author) && entry.for_role(Role::Implementer);
            let knowledge = matches!(entry.level.as_str(), "selected" | "demand") && entry.models.is_empty();
            if !shared || !knowledge || entry.discipline.as_deref().is_none_or(|d| own.contains(&d)) {
                continue;
            }
            let keys: Vec<&str> = entry.properties.iter().map(|(k, _)| k.as_str()).collect();
            assert!(keys.contains(&"author") || keys.contains(&"forTheAuthor"), "{} in {} has no part for the author: {keys:?}", entry.name, entry.file);
            if entry.own_part(Role::Author) {
                assert!(entry.tokens_for(Role::Author) < 450, "{}: {}", entry.name, entry.tokens_for(Role::Author));
            }
        }
    }

    #[test]
    fn each_bundled_package_compiles_into_the_catalogue() {
        let catalogue = catalogue().unwrap();
        let packages = bundled_packages();
        assert_eq!(packages.len(), 28);
        for package in &packages {
            assert!(catalogue.iter().any(|e| e.origin == package.install_name()), "{} has guidance", package.name);
        }
        let wgpu = catalogue.iter().find(|e| e.name == "Wgpu").unwrap();
        assert_eq!(wgpu.includes, vec!["Graphics".to_string()]);
        assert_eq!(packages.iter().find(|p| p.name == "wgpu").unwrap().dependencies(), vec!["graphics".to_string()]);
        let names: BTreeSet<&str> = catalogue.iter().map(|e| e.name.as_str()).collect();
        let library = Library::bundled().unwrap();
        for entry in catalogue {
            for name in entry.includes.iter().chain(&entry.see) {
                assert!(names.contains(name.as_str()) || library.get(name).is_some(), "{} names {name}", entry.name);
            }
            assert!(!entry.summary.trim().is_empty() && (entry.level == "discipline" || !entry.text.trim().is_empty()), "{} has a summary and text", entry.name);
        }
    }

    /// A library with each bundled package installed.
    fn everything() -> Library {
        let mut library = Library::bundled().unwrap();
        library.entries.extend(catalogue().unwrap().iter().cloned());
        library
    }

    #[test]
    fn the_catalogue_is_bounded_and_follows_the_task() {
        let library = everything();
        for role in [Role::Author, Role::Implementer, Role::Reviewer] {
            let selection = library.select(&Signals::new(role));
            assert!(selection.catalogue.len() <= 8 + 4 * 4, "{role:?}: {:?}", selection.catalogue);
        }
        // A task that names nothing of the library gets no catalogue.
        let quiet = library.select(&Signals::task(Role::Implementer, "Explain how a session is named", &library));
        assert!(quiet.selected.is_empty() && quiet.catalogue.is_empty(), "{quiet:?}");
    }
}

/// Compiles Piton data files that the binary embeds, and gives each
/// concrete anchor as a JSON object of its properties. The files go to a
/// cache directory under `name` first, because the compiler reads files.
pub fn compile_data(name: &str, files: &[(String, String)]) -> Result<BTreeMap<String, serde_json::Value>, String> {
    let (dir, _) = materialize_in(&cache_dir().join(name), files, "piton.config.pi")?;
    let compilation = compile_project(&dir)?;
    let errors = errors(&compilation, &dir);
    if let Some(first) = errors.first() {
        return Err(format!("{name} has {} errors, the first: {first}", errors.len()));
    }
    let model = Model::new(&compilation);
    let store = model.compilation.store();
    let mut out = BTreeMap::new();
    for decl in model.all() {
        let Decl::Anchor(anchor) = decl else { continue };
        let def = store.anchor(anchor);
        if def.is_abstract || model.source(decl) != piton_query::DeclSource::Project {
            continue;
        }
        let mut object = serde_json::Map::new();
        for (key, value) in def.properties.iter() {
            object.insert(key.clone(), piton_query::canon::value(&model, value));
        }
        out.insert(def.name.clone(), serde_json::Value::Object(object));
    }
    Ok(out)
}
