//! `docs`: the documentation and source of the dependencies of the project
//! on this computer, for the versions in the project.
//!
//! It reads files only. It never runs code of a dependency or a package
//! manager. Each ecosystem is one locator: Rust, JavaScript and
//! TypeScript, and Python.

// piton: WebResearch.tools.docs

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::web::{page, PAGE};
use super::{arg, arg_bool, arg_u64, Tool, ToolContext, ToolOutput};
use crate::permissions::Action;
use crate::provider::{BoxFuture, ToolSpec};
use piton_source::process::Cancel;

/// The most dependencies that a list shows.
const MAX_LIST: usize = 300;
/// The most files that a search reads.
const MAX_FILES: usize = 4000;
/// The most matches that a search shows.
const MAX_MATCHES: usize = 30;
/// The largest file that a search reads.
const MAX_FILE: u64 = 2 * 1024 * 1024;

/// A dependency ecosystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ecosystem {
    Rust,
    Npm,
    Python,
}

impl Ecosystem {
    fn parse(text: &str) -> Option<Ecosystem> {
        match text.trim().to_ascii_lowercase().as_str() {
            "rust" | "cargo" | "crate" => Some(Ecosystem::Rust),
            "npm" | "node" | "javascript" | "js" | "typescript" | "ts" => Some(Ecosystem::Npm),
            "python" | "py" | "pip" | "pypi" => Some(Ecosystem::Python),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Ecosystem::Rust => "rust",
            Ecosystem::Npm => "npm",
            Ecosystem::Python => "python",
        }
    }
}

/// A dependency that the project names.
#[derive(Debug, Clone)]
pub struct Dependency {
    pub ecosystem: Ecosystem,
    pub name: String,
    pub version: String,
    /// Where it comes from, such as the registry or a path.
    pub source: String,
}

/// A package found on this computer.
#[derive(Debug, Clone)]
pub struct Package {
    pub ecosystem: Ecosystem,
    pub name: String,
    pub version: Option<String>,
    /// The directory that the tool can read.
    pub dir: PathBuf,
    /// The first file to read, relative to `dir`.
    pub entry: Vec<String>,
    /// Local generated documentation.
    pub local_docs: Option<PathBuf>,
    /// The official documentation of this version.
    pub url: Option<String>,
    pub notes: Vec<String>,
}

/// The dependencies of the project: Cargo.lock, package.json with
/// node_modules, and the site-packages of a virtual environment.
pub fn dependencies(root: &Path) -> Vec<Dependency> {
    let mut out = Vec::new();
    if let Some(lock) = find_up(root, "Cargo.lock") {
        out.extend(cargo_lock(&lock));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(manifest) = serde_json::from_str::<Value>(&text) {
            for field in ["dependencies", "devDependencies", "peerDependencies"] {
                for (name, wanted) in manifest.get(field).and_then(Value::as_object).into_iter().flatten() {
                    let installed = read_json(&root.join("node_modules").join(name).join("package.json")).and_then(|p| p.get("version").and_then(Value::as_str).map(str::to_string));
                    out.push(Dependency {
                        ecosystem: Ecosystem::Npm,
                        name: name.clone(),
                        version: installed.unwrap_or_else(|| format!("{} (not installed)", wanted.as_str().unwrap_or("?"))),
                        source: field.into(),
                    });
                }
            }
        }
    }
    for site in site_packages(root) {
        let Ok(entries) = std::fs::read_dir(&site) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(stem) = name.strip_suffix(".dist-info") {
                let (name, version) = metadata(&entry.path()).unwrap_or_else(|| {
                    let (n, v) = stem.rsplit_once('-').unwrap_or((stem, "?"));
                    (n.to_string(), v.to_string())
                });
                out.push(Dependency { ecosystem: Ecosystem::Python, name, version, source: site.display().to_string() });
            }
        }
    }
    out.sort_by_key(|d| (d.ecosystem, d.name.to_ascii_lowercase()));
    out
}

/// The packages of Cargo.lock.
fn cargo_lock(path: &Path) -> Vec<Dependency> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(value) = text.parse::<toml::Table>() else { return Vec::new() };
    let mut out = Vec::new();
    for package in value.get("package").and_then(|p| p.as_array()).into_iter().flatten() {
        let get = |key: &str| package.get(key).and_then(|v| v.as_str()).map(str::to_string);
        let (Some(name), Some(version)) = (get("name"), get("version")) else { continue };
        let source = match get("source") {
            Some(s) if s.starts_with("registry+") => "crates.io".to_string(),
            Some(s) if s.starts_with("git+") => s.split('#').next().unwrap_or(&s).trim_start_matches("git+").to_string(),
            Some(s) => s,
            None => "this workspace".into(),
        };
        out.push(Dependency { ecosystem: Ecosystem::Rust, name, version, source });
    }
    out
}

fn find_up(root: &Path, name: &str) -> Option<PathBuf> {
    root.ancestors().take(4).map(|dir| dir.join(name)).find(|p| p.is_file())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The site-packages directories of the virtual environment of the
/// project.
fn site_packages(root: &Path) -> Vec<PathBuf> {
    let mut envs: Vec<PathBuf> = [".venv", "venv", "env", ".env"].iter().map(|d| root.join(d)).filter(|d| d.join("pyvenv.cfg").is_file()).collect();
    if let Some(active) = std::env::var_os("VIRTUAL_ENV").map(PathBuf::from) {
        if !envs.contains(&active) {
            envs.push(active);
        }
    }
    let mut out = Vec::new();
    for env in envs {
        if let Ok(entries) = std::fs::read_dir(env.join("lib")) {
            for entry in entries.flatten() {
                let site = entry.path().join("site-packages");
                if site.is_dir() {
                    out.push(site);
                }
            }
        }
        let windows = env.join("Lib").join("site-packages");
        if windows.is_dir() {
            out.push(windows);
        }
    }
    out
}

/// The name and version of a dist-info directory.
fn metadata(dist_info: &Path) -> Option<(String, String)> {
    let text = std::fs::read_to_string(dist_info.join("METADATA")).ok()?;
    let field = |name: &str| text.lines().take_while(|l| !l.is_empty()).find_map(|l| l.strip_prefix(name)).map(|v| v.trim().to_string());
    Some((field("Name:")?, field("Version:")?))
}

/// The normalized name of a Python distribution (PEP 503).
fn python_name(name: &str) -> String {
    name.to_ascii_lowercase().replace(['-', '.'], "_")
}

/// Finds a package on this computer.
pub fn locate(root: &Path, name: &str, ecosystem: Option<Ecosystem>) -> Result<Package, String> {
    let order = match ecosystem {
        Some(one) => vec![one],
        None => vec![Ecosystem::Rust, Ecosystem::Npm, Ecosystem::Python],
    };
    let mut problems = Vec::new();
    for ecosystem in order {
        let found = match ecosystem {
            Ecosystem::Rust => rust_package(root, name),
            Ecosystem::Npm => npm_package(root, name),
            Ecosystem::Python => python_package(root, name),
        };
        match found {
            Ok(package) => return Ok(package),
            Err(problem) => problems.push(format!("{}: {problem}", ecosystem.as_str())),
        }
    }
    Err(format!("`{name}` was not found on this computer. {}", problems.join("; ")))
}

const STANDARD: [&str; 5] = ["std", "core", "alloc", "proc_macro", "test"];

fn rust_package(root: &Path, name: &str) -> Result<Package, String> {
    if STANDARD.contains(&name) {
        return rust_standard(root, name);
    }
    let lock = find_up(root, "Cargo.lock").ok_or("the project has no Cargo.lock")?;
    let crate_name = name.replace('-', "_");
    let candidates: Vec<Dependency> = cargo_lock(&lock).into_iter().filter(|d| d.name == name || d.name.replace('-', "_") == crate_name).collect();
    let dependency = candidates.iter().max_by(|a, b| compare_versions(&a.version, &b.version)).ok_or_else(|| format!("Cargo.lock has no package `{name}`"))?;
    let mut notes = Vec::new();
    if candidates.len() > 1 {
        notes.push(format!("Cargo.lock has {} versions: {}; this is the newest. Give version to choose.", candidates.len(), candidates.iter().map(|d| d.version.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let lib = dependency.name.replace('-', "_");
    let local_docs = root.ancestors().take(4).map(|d| d.join("target").join("doc").join(&lib).join("index.html")).find(|p| p.is_file());
    let url = (dependency.source == "crates.io").then(|| format!("https://docs.rs/{}/{}/{lib}/", dependency.name, dependency.version));
    let dir = if dependency.source == "this workspace" {
        root.ancestors().take(4).flat_map(|d| [d.join(&dependency.name), d.join("crates").join(&dependency.name)]).find(|d| d.join("Cargo.toml").is_file())
    } else {
        let cargo = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".cargo"))).ok_or("no Cargo home")?;
        let wanted = format!("{}-{}", dependency.name, dependency.version);
        std::fs::read_dir(cargo.join("registry").join("src")).ok().into_iter().flatten().flatten().map(|index| index.path().join(&wanted)).find(|d| d.is_dir())
    };
    let Some(dir) = dir else {
        return Err(format!(
            "{} {} is in Cargo.lock ({}), but its source is not on this computer; `cargo fetch` downloads it{}",
            dependency.name,
            dependency.version,
            dependency.source,
            url.as_ref().map(|u| format!(", or read {u}")).unwrap_or_default()
        ));
    };
    let entry = ["README.md", "readme.md", "README", "src/lib.rs", "Cargo.toml"].iter().filter(|f| dir.join(f).is_file()).map(|f| f.to_string()).collect();
    Ok(Package { ecosystem: Ecosystem::Rust, name: dependency.name.clone(), version: Some(dependency.version.clone()), dir, entry, local_docs, url, notes })
}

/// The standard library documentation of the toolchain of the project.
fn rust_standard(root: &Path, name: &str) -> Result<Package, String> {
    let rustup = std::env::var_os("RUSTUP_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".rustup"))).ok_or("no rustup home")?;
    let pinned = ["rust-toolchain.toml", "rust-toolchain"].iter().find_map(|f| find_up(root, f)).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|text| {
        text.lines().find_map(|l| l.trim().strip_prefix("channel").map(|v| v.trim_start_matches([' ', '=']).trim().trim_matches('"').to_string())).or_else(|| Some(text.trim().to_string()).filter(|t| !t.is_empty() && !t.contains('\n')))
    });
    let default = std::fs::read_to_string(rustup.join("settings.toml")).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("default_toolchain").map(|v| v.trim_start_matches([' ', '=']).trim().trim_matches('"').to_string())));
    let channel = pinned.clone().or(default).unwrap_or_else(|| "stable".into());
    let mut toolchains: Vec<PathBuf> = std::fs::read_dir(rustup.join("toolchains")).ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("share/doc/rust/html").join(name).is_dir()).collect();
    toolchains.sort();
    let chosen = toolchains.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&channel))).or(toolchains.last()).ok_or("no installed toolchain has the rust-docs component; `rustup component add rust-docs` installs it")?;
    let toolchain = chosen.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let version = toolchain.split('-').next().filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit())).map(str::to_string);
    let html = chosen.join("share/doc/rust/html");
    let url_channel = match &version {
        Some(v) => v.clone(),
        None if toolchain.starts_with("nightly") => "nightly".into(),
        None if toolchain.starts_with("beta") => "beta".into(),
        None => "stable".into(),
    };
    let mut notes = vec![format!("Toolchain {toolchain}{}.", if pinned.is_some() { ", pinned by the project" } else { "" })];
    notes.push("Paths are relative to the html directory, such as std/vec/struct.Vec.html. A pattern finds file names first.".into());
    Ok(Package {
        ecosystem: Ecosystem::Rust,
        name: name.into(),
        version,
        dir: html,
        entry: vec![format!("{name}/index.html")],
        local_docs: None,
        url: Some(format!("https://doc.rust-lang.org/{url_channel}/{name}/")),
        notes,
    })
}

fn npm_package(root: &Path, name: &str) -> Result<Package, String> {
    let dir = root.ancestors().take(4).map(|d| d.join("node_modules").join(name)).find(|d| d.join("package.json").is_file()).ok_or("not in node_modules")?;
    let manifest = read_json(&dir.join("package.json")).ok_or("package.json cannot be read")?;
    let version = manifest.get("version").and_then(Value::as_str).map(str::to_string);
    let mut entry: Vec<String> = Vec::new();
    for file in ["README.md", "readme.md", "README"] {
        if dir.join(file).is_file() {
            entry.push(file.into());
            break;
        }
    }
    for field in ["types", "typings", "module", "main"] {
        if let Some(file) = manifest.get(field).and_then(Value::as_str) {
            let file = file.trim_start_matches("./").to_string();
            if dir.join(&file).is_file() && !entry.contains(&file) {
                entry.push(file);
            }
        }
    }
    entry.push("package.json".into());
    let mut notes = Vec::new();
    if let Some(exports) = manifest.get("exports") {
        notes.push(format!("exports: {}", super::super::web::search::clip(&exports.to_string(), 400)));
    }
    let types = root.join("node_modules").join("@types").join(name.trim_start_matches('@').replace('/', "__"));
    if types.join("package.json").is_file() {
        notes.push(format!("Type declarations are in {} (docs package @types/{}).", types.display(), name.trim_start_matches('@').replace('/', "__")));
    }
    let url = version.as_ref().map(|v| format!("https://www.npmjs.com/package/{name}/v/{v}"));
    Ok(Package { ecosystem: Ecosystem::Npm, name: name.into(), version, dir, entry, local_docs: None, url, notes })
}

fn python_package(root: &Path, name: &str) -> Result<Package, String> {
    let wanted = python_name(name);
    for site in site_packages(root) {
        let Ok(entries) = std::fs::read_dir(&site) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_string();
            let Some(stem) = file.strip_suffix(".dist-info") else { continue };
            let (dist, version) = metadata(&entry.path()).unwrap_or_else(|| (stem.rsplit_once('-').map(|(n, _)| n).unwrap_or(stem).to_string(), "?".into()));
            if python_name(&dist) != wanted {
                continue;
            }
            let top = std::fs::read_to_string(entry.path().join("top_level.txt")).ok().and_then(|t| t.lines().next().map(str::to_string)).unwrap_or_else(|| wanted.clone());
            let module = site.join(&top);
            let dir = if module.is_dir() { module } else { site.clone() };
            let mut entries = Vec::new();
            for candidate in ["__init__.pyi", "__init__.py", "py.typed"] {
                if dir.join(candidate).is_file() {
                    entries.push(candidate.to_string());
                }
            }
            if dir == site {
                for candidate in [format!("{top}.pyi"), format!("{top}.py")] {
                    if site.join(&candidate).is_file() {
                        entries.push(candidate);
                    }
                }
            }
            let mut notes = vec![format!("The README and description are in {}/METADATA.", entry.path().display())];
            let stubs = site.join(format!("{top}-stubs"));
            if stubs.is_dir() {
                notes.push(format!("Type stubs: {}", stubs.display()));
            }
            return Ok(Package {
                ecosystem: Ecosystem::Python,
                name: dist.clone(),
                version: Some(version.clone()),
                dir,
                entry: entries,
                local_docs: None,
                url: Some(format!("https://pypi.org/project/{dist}/{version}/")),
                notes,
            });
        }
    }
    Err("not in the site-packages of a virtual environment of the project".into())
}

/// Orders two versions by their numeric parts.
fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| v.split(['.', '-', '+']).map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a).cmp(&parts(b))
}

/// A path inside the directory of a package, or an error when it goes
/// outside.
fn inside(dir: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = dir.join(relative.trim_start_matches('/'));
    let real = piton_compile::paths::canonicalize(&path).map_err(|_| format!("{relative} does not exist in the package"))?;
    let base = piton_compile::paths::canonicalize(&dir).map_err(|e| e.to_string())?;
    if !real.starts_with(&base) {
        return Err(format!("{relative} is outside the package"));
    }
    Ok(real)
}

fn text_file(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let extension = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(extension.as_str(), "rs" | "md" | "toml" | "ts" | "mts" | "cts" | "js" | "mjs" | "cjs" | "py" | "pyi" | "txt" | "rst" | "json" | "h" | "c")
        || name.starts_with("readme")
        || name == "metadata"
}

/// The files of a package, without build output and nested packages.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    // Generated documentation has a src directory of source pages, which a
    // search skips.
    let rustdoc = dir.join("static.files").is_dir();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else { continue };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !matches!(name.as_str(), "target" | "node_modules" | ".git" | "__pycache__" | "static.files") && !(rustdoc && name == "src") {
                    stack.push(path);
                }
            } else if kind.is_file() {
                out.push(path);
                if out.len() >= MAX_FILES {
                    return out;
                }
            }
        }
    }
    out
}

/// Matches of a pattern: file names first, then lines of the text files.
fn search(dir: &Path, regex: &regex::Regex) -> (Vec<String>, usize) {
    let mut shown = Vec::new();
    let mut total = 0;
    let all = files(dir);
    for path in &all {
        let relative = path.strip_prefix(dir).unwrap_or(path).to_string_lossy().to_string();
        if regex.is_match(path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default().as_ref()) {
            total += 1;
            if shown.len() < MAX_MATCHES {
                shown.push(format!("{relative} (file)"));
            }
        }
    }
    for path in all.iter().filter(|p| text_file(p)) {
        if path.metadata().map(|m| m.len() > MAX_FILE).unwrap_or(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let relative = path.strip_prefix(dir).unwrap_or(path).to_string_lossy().to_string();
        for (number, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                total += 1;
                if shown.len() < MAX_MATCHES {
                    shown.push(format!("{relative}:{}: {}", number + 1, super::super::web::search::clip(line.trim(), 200)));
                }
            }
        }
    }
    (shown, total)
}

pub struct Docs;

impl Tool for Docs {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "docs".into(),
            description: "Find the documentation and source of a dependency of this project on this computer, for the version that the project uses: Rust crates (Cargo.lock, the Cargo registry, target/doc, the standard library docs of the toolchain), npm packages (node_modules, READMEs, type declarations) and Python packages (the site-packages of the project's virtual environment). Without package: list the dependencies with versions. With package: its version, local directory, entry files and the official documentation URL of that version. With path: read a file of the package in pages (HTML as Markdown). With pattern: find file names and lines in the package. It reads files only and never runs package code. Use it before a web search for library documentation.".into(),
            schema: json!({"type": "object", "properties": {
                "package": {"type": "string", "description": "The package name, such as serde, react or requests; std, core or alloc for the Rust standard library."},
                "ecosystem": {"type": "string", "enum": ["rust", "npm", "python"], "description": "Where to look first. Default: each, in this order."},
                "path": {"type": "string", "description": "A file inside the package to read, relative to its directory."},
                "pattern": {"type": "string", "description": "Text to find in file names and lines of the package (case is ignored)."},
                "regex": {"type": "boolean", "description": "Treat pattern as a regular expression."},
                "offset": {"type": "integer", "minimum": 0, "description": "Where a page of path starts."}}}),
        }
    }

    fn read_only(&self) -> bool {
        true
    }

    fn action(&self, _ctx: &ToolContext, _input: &Value) -> Result<Option<Action>, String> {
        Ok(None)
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let root = ctx.root.clone();
            let owned = input.clone();
            let output = tokio::task::spawn_blocking(move || run(&root, &owned)).await.unwrap_or_else(|e| Err(e.to_string()));
            match output {
                Ok((summary, text)) => ToolOutput::ok(summary, ctx.finish_text(&text)),
                Err(problem) => ToolOutput::error(arg(input, "package").unwrap_or("dependencies").to_string(), problem),
            }
        })
    }
}

pub(crate) fn run(root: &Path, input: &Value) -> Result<(String, String), String> {
    let ecosystem = arg(input, "ecosystem").and_then(Ecosystem::parse);
    let Some(name) = arg(input, "package").map(str::trim).filter(|n| !n.is_empty()) else {
        let all: Vec<Dependency> = dependencies(root).into_iter().filter(|d| ecosystem.is_none_or(|e| e == d.ecosystem)).collect();
        if all.is_empty() {
            return Err("No Cargo.lock, package.json or Python virtual environment was found in the project.".into());
        }
        let mut by: BTreeMap<Ecosystem, Vec<&Dependency>> = BTreeMap::new();
        for dependency in &all {
            by.entry(dependency.ecosystem).or_default().push(dependency);
        }
        let mut out = String::new();
        for (ecosystem, list) in &by {
            out.push_str(&format!("{} ({}):\n", ecosystem.as_str(), list.len()));
            for dependency in list.iter().take(MAX_LIST) {
                out.push_str(&format!("  {} {}{}\n", dependency.name, dependency.version, if dependency.source == "crates.io" { String::new() } else { format!(" · {}", dependency.source) }));
            }
            if list.len() > MAX_LIST {
                out.push_str(&format!("  … {} more\n", list.len() - MAX_LIST));
            }
        }
        out.push_str("Call docs with package for the local source and the documentation URL of one of them.");
        return Ok((format!("@Local dependencies · {}", all.len()), out));
    };
    let package = locate(root, name, ecosystem)?;
    let label = format!("{} {}", package.name, package.version.as_deref().unwrap_or(""));
    if let Some(relative) = arg(input, "path").map(str::trim).filter(|p| !p.is_empty()) {
        let path = inside(&package.dir, relative)?;
        if path.is_dir() {
            let mut names: Vec<String> = std::fs::read_dir(&path).map_err(|e| e.to_string())?.flatten().map(|e| format!("{}{}", e.file_name().to_string_lossy(), if e.path().is_dir() { "/" } else { "" })).collect();
            names.sort();
            return Ok((format!("@Local {} · {relative}/", label.trim()), format!("{}:\n{}", path.display(), names.join("\n"))));
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let raw = String::from_utf8_lossy(&bytes).into_owned();
        let text = if path.extension().is_some_and(|e| e == "html" || e == "htm") {
            let base = url::Url::from_file_path(&path).map_err(|_| "the path is not absolute".to_string())?;
            crate::web::extract::extract(crate::web::Kind::Html, &raw, &base).text
        } else {
            raw
        };
        let offset = arg_u64(input, "offset").unwrap_or(0) as usize;
        let (start, end) = page(&text, offset, PAGE);
        let mut out = format!("{} · {}\n{}\n---\n{}\n---\n", label.trim(), relative, if start == 0 && end == text.len() { format!("complete, {} characters", text.len()) } else { format!("characters {start}–{end} of {}", text.len()) }, &text[start..end]);
        if end < text.len() {
            out.push_str(&format!("More follows: call docs with offset {end}, or with a pattern.\n"));
        }
        return Ok((format!("@Local {} · {relative}", label.trim()), out));
    }
    if let Some(pattern) = arg(input, "pattern").filter(|p| !p.is_empty()) {
        let regex = if arg_bool(input, "regex").unwrap_or(false) {
            regex::RegexBuilder::new(pattern).case_insensitive(true).size_limit(1 << 20).build().map_err(|e| format!("the regular expression is not valid: {e}"))?
        } else {
            regex::RegexBuilder::new(&regex::escape(pattern)).case_insensitive(true).build().expect("an escaped pattern is valid")
        };
        let (shown, total) = search(&package.dir, &regex);
        let mut out = format!("{} in {}\n", label.trim(), package.dir.display());
        if total == 0 {
            out.push_str(&format!("No match for `{pattern}`.\n"));
        } else {
            out.push_str(&format!("{total} match{} for `{pattern}`{}:\n", if total == 1 { "" } else { "es" }, if total > MAX_MATCHES { format!(", the first {MAX_MATCHES} shown") } else { String::new() }));
            for line in shown {
                out.push_str(&format!("  {line}\n"));
            }
            out.push_str("Read a file with path.\n");
        }
        return Ok((format!("@Local {} · {pattern} · {total}", label.trim()), out));
    }
    let mut out = format!("{} ({})\nversion: {}\nlocal directory: {}\n", package.name, package.ecosystem.as_str(), package.version.as_deref().unwrap_or("unknown"), package.dir.display());
    if !package.entry.is_empty() {
        out.push_str(&format!("start with: {}\n", package.entry.join(", ")));
    }
    if let Some(local) = &package.local_docs {
        out.push_str(&format!("local rustdoc: {}\n", local.display()));
    }
    if let Some(url) = &package.url {
        out.push_str(&format!("documentation of this version: {url}\n"));
    }
    for note in &package.notes {
        out.push_str(&format!("{note}\n"));
    }
    out.push_str("Read a file with path, find a name with pattern, or read the documentation URL with web_fetch.");
    Ok((format!("@Local {}", label.trim()), out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("piton-docs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn npm_and_python_packages_are_found_without_running_them() {
        let root = project("npm-py");
        let module = root.join("node_modules/left-pad");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(module.join("package.json"), r#"{"name":"left-pad","version":"1.3.0","types":"index.d.ts","exports":{".":"./index.js"}}"#).unwrap();
        std::fs::write(module.join("index.d.ts"), "export declare function leftPad(text: string, length: number): string;\n").unwrap();
        std::fs::write(root.join("package.json"), r#"{"dependencies":{"left-pad":"^1.3.0"}}"#).unwrap();
        let site = root.join(".venv/lib/python3.12/site-packages");
        std::fs::create_dir_all(site.join("requests")).unwrap();
        std::fs::create_dir_all(site.join("requests-2.32.3.dist-info")).unwrap();
        std::fs::write(root.join(".venv/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
        std::fs::write(site.join("requests-2.32.3.dist-info/METADATA"), "Metadata-Version: 2.1\nName: requests\nVersion: 2.32.3\n\nHTTP for Humans.\n").unwrap();
        std::fs::write(site.join("requests-2.32.3.dist-info/top_level.txt"), "requests\n").unwrap();
        std::fs::write(site.join("requests/__init__.py"), "def get(url, params=None, **kwargs):\n    \"\"\"Sends a GET request.\"\"\"\n").unwrap();

        let deps = dependencies(&root);
        assert!(deps.iter().any(|d| d.name == "left-pad" && d.version == "1.3.0"));
        assert!(deps.iter().any(|d| d.name == "requests" && d.version == "2.32.3"));

        let npm = locate(&root, "left-pad", None).unwrap();
        assert_eq!(npm.url.as_deref(), Some("https://www.npmjs.com/package/left-pad/v/1.3.0"));
        assert!(npm.entry.contains(&"index.d.ts".to_string()));
        let (summary, text) = run(&root, &json!({"package": "left-pad", "pattern": "leftPad"})).unwrap();
        assert!(summary.starts_with("@Local left-pad 1.3.0") && text.contains("index.d.ts:1:"), "{text}");

        let python = locate(&root, "Requests", Some(Ecosystem::Python)).unwrap();
        assert_eq!(python.url.as_deref(), Some("https://pypi.org/project/requests/2.32.3/"));
        let (_, text) = run(&root, &json!({"package": "requests", "path": "__init__.py"})).unwrap();
        assert!(text.contains("Sends a GET request."));
        assert!(run(&root, &json!({"package": "requests", "path": "../../../../pyvenv.cfg"})).is_err(), "a path cannot leave the package");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cargo_lock_versions_choose_the_documentation() {
        let root = project("cargo");
        std::fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"egui-wgpu\"\nversion = \"0.29.1\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let deps = dependencies(&root);
        assert!(deps.iter().any(|d| d.name == "app" && d.source == "this workspace"));
        let error = locate(&root, "egui_wgpu", Some(Ecosystem::Rust)).err().unwrap_or_default();
        // The source is present only when Cargo downloaded it.
        assert!(error.is_empty() || error.contains("https://docs.rs/egui-wgpu/0.29.1/egui_wgpu/"), "{error}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
