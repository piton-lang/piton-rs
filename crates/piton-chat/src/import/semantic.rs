//! The optional indexes of compilers and indexers, in the SCIP format.
//!
//! piton: ImportAnalysis.resolution
//!
//! An indexer runs on a copy of the project, without code of the project, and
//! without the network where bubblewrap works.

use std::path::{Path, PathBuf};
use std::process::Command;

use piton_source::process::Cancel;
use piton_source::scip::Semantic;

use super::state::directory;

const LIMIT: std::time::Duration = std::time::Duration::from_secs(600);

/// A program that writes a SCIP index.
#[derive(Debug, PartialEq, Eq)]
pub struct Indexer {
    pub program: &'static str,
    /// The names of the languages in the analysis.
    pub languages: &'static [&'static str],
}

pub const RUST: Indexer = Indexer { program: "rust-analyzer", languages: &["rust"] };
pub const INDEXERS: &[Indexer] = &[RUST, Indexer { program: "scip-typescript", languages: &["typescript", "tsx", "javascript", "svelte"] }, Indexer { program: "scip-python", languages: &["python"] }];

/// The files of a project whose content can start a program or load code.
const ACTIVE: &[&str] = &["svelte.config.js", "svelte.config.ts", "vite.config.ts", "vite.config.js"];

impl Indexer {
    /// True when the program is installed. A shim of rustup without the
    /// component is on the path and gives no version.
    pub fn installed(&self) -> bool {
        static FOUND: std::sync::Mutex<std::collections::BTreeMap<&str, bool>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
        *FOUND.lock().unwrap().entry(self.program).or_insert_with(|| Command::new(self.program).arg("--version").stdin(std::process::Stdio::null()).output().is_ok_and(|o| o.status.success() && !o.stdout.trim_ascii().is_empty()))
    }

    fn file(&self, root: &Path, revision: &str) -> PathBuf {
        directory(root).join(format!("{revision}.{}.scip", self.program))
    }

    fn arguments(&self, copy: &Path, scratch: &Path, output: &Path) -> Result<Vec<String>, String> {
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let write = |name: &str, content: &str| std::fs::write(scratch.join(name), content).map(|()| text(&scratch.join(name))).map_err(|e| e.to_string());
        Ok(match self.program {
            "rust-analyzer" => {
                let config = write("config.json", r#"{"cargo":{"buildScripts":{"enable":false}},"procMacro":{"enable":false},"checkOnSave":false}"#)?;
                vec!["scip".into(), text(copy), "--output".into(), text(output), "--config-path".into(), config]
            }
            // Without this file, scip-python asks pip for the packages.
            "scip-python" => vec!["index".into(), ".".into(), "--project-name".into(), "project".into(), "--project-version".into(), "0".into(), "--environment".into(), write("environment.json", "[]")?, "--output".into(), text(output)],
            _ => {
                let mut out = vec!["index".into(), "--no-progress-bar".into(), "--infer-tsconfig".into(), "--output".into(), text(output)];
                out.extend(typescript_projects(copy)?);
                out
            }
        })
    }
}

/// The directories of a copy with a TypeScript configuration. SvelteKit makes
/// a part of its configuration with code of the project, so the copy gets the
/// part that resolves the modules.
fn typescript_projects(copy: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for file in piton_source::walk::Walk::new(copy).files().files {
        let Some(parent) = file.parent().filter(|_| file.file_name().is_some_and(|n| n == "tsconfig.json")) else { continue };
        out.push(parent.to_string_lossy().into_owned());
        let made = parent.join(".svelte-kit/tsconfig.json");
        if std::fs::read_to_string(&file).is_ok_and(|t| t.contains(".svelte-kit/tsconfig.json")) && !made.exists() {
            let content = r#"{"compilerOptions":{"paths":{"$lib":["../src/lib"],"$lib/*":["../src/lib/*"]},"module":"esnext","moduleResolution":"bundler","target":"esnext","lib":["esnext","DOM","DOM.Iterable"],"noEmit":true}}"#;
            std::fs::create_dir_all(parent.join(".svelte-kit")).and_then(|()| std::fs::write(made, content)).map_err(|e| e.to_string())?;
        }
    }
    if out.is_empty() {
        out.push(copy.to_string_lossy().into_owned());
    }
    Ok(out)
}

/// The installed indexers for these languages.
pub fn available<'a>(languages: impl Iterator<Item = &'a String>) -> Vec<&'static Indexer> {
    let languages: Vec<&String> = languages.collect();
    INDEXERS.iter().filter(|i| languages.iter().any(|l| i.languages.contains(&l.as_str())) && i.installed()).collect()
}

/// The indexes of this content of the project that an earlier run made, and
/// their programs.
pub fn cached(root: &Path, revision: &str) -> (Option<Semantic>, Vec<&'static Indexer>) {
    let (mut bytes, mut made) = (Vec::new(), Vec::new());
    for indexer in INDEXERS {
        if let Ok(one) = std::fs::read(indexer.file(root, revision)) {
            // Two messages of this format in a row are one merged message.
            bytes.extend(one);
            made.push(indexer);
        }
    }
    match Semantic::parse(&bytes) {
        Ok(semantic) if !semantic.is_empty() => (Some(semantic), made),
        _ => (None, Vec::new()),
    }
}

/// Indexes a copy of the files and keeps the result for this revision.
pub fn index(root: &Path, files: &[String], revision: &str, indexer: &Indexer, program: &Path, cancel: &Cancel) -> Result<(), String> {
    let scratch = std::env::temp_dir().join(format!("piton-import-{}-{revision}-{}", std::process::id(), indexer.program));
    let result = run(root, files, &scratch, indexer, program, cancel);
    let _ = std::fs::remove_dir_all(&scratch);
    let bytes = result?;
    if Semantic::parse(&bytes)?.is_empty() {
        return Err(format!("{} gave an index without symbols", indexer.program));
    }
    let dir = directory(root);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // An index of other content has no more use.
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "scip") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{revision}.")))) {
        let _ = std::fs::remove_file(old);
    }
    std::fs::write(indexer.file(root, revision), bytes).map_err(|e| e.to_string())
}

/// Runs each installed indexer that the languages need and has no index yet.
/// Gives what each one did.
pub fn index_all(root: &Path, analysis: &super::inventory::Analysis, cancel: &Cancel) -> Vec<(&'static str, Result<(), String>)> {
    let files: Vec<String> = analysis.files.keys().cloned().collect();
    available(analysis.languages().keys()).into_iter().filter(|i| !analysis.indexes.contains(i)).map(|i| (i.program, index(root, &files, &analysis.revision, i, Path::new(i.program), cancel))).collect()
}

fn run(root: &Path, files: &[String], scratch: &Path, indexer: &Indexer, program: &Path, cancel: &Cancel) -> Result<Vec<u8>, String> {
    let name = indexer.program;
    let copy = scratch.join("project");
    let fail = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&copy).map_err(fail)?;
    for file in files {
        // A cargo configuration can name programs, so the copy has none.
        if file.split('/').any(|p| p == ".cargo") || ACTIVE.contains(&file.rsplit('/').next().unwrap_or(file)) {
            continue;
        }
        let target = copy.join(file);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(fail)?;
        }
        std::fs::copy(root.join(file), target).map_err(fail)?;
    }
    let lock = root.join("Cargo.lock");
    if lock.is_file() {
        let _ = std::fs::copy(lock, copy.join("Cargo.lock"));
    }
    let output: PathBuf = scratch.join("index.scip");
    let arguments = indexer.arguments(&copy, scratch, &output)?;
    let mut command = if crate::tools::shell::sandbox_works() {
        let mut c = Command::new("bwrap");
        c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--unshare-net", "--die-with-parent", "--bind"]).arg(scratch).arg(scratch).arg("--").arg(program);
        c
    } else {
        Command::new(program)
    };
    command.args(arguments).env("CARGO_NET_OFFLINE", "true").current_dir(&copy).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let mut child = command.spawn().map_err(|e| format!("{name} did not start: {e}"))?;
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(fail)? {
            break status;
        }
        if cancel.is_cancelled() || started.elapsed() > LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if cancel.is_cancelled() { "the index was cancelled".into() } else { format!("{name} took too long") });
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    if !status.success() {
        return Err(format!("{name} ended with {status}"));
    }
    std::fs::read(&output).map_err(|e| format!("{name} wrote no index: {e}"))
}
