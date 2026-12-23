//! Snapshots of the specification at other revisions.
//!
//! A git revision is read with `git archive` into a temporary directory and
//! compiled there. The working tree does not change, and no checkout
//! happens. Only the configuration, the source root and `tethers/` are
//! read. A plain directory is compiled where it is. A project without git
//! can compare two directories, or compare with its baseline.

use std::path::{Path, PathBuf};
use std::process::Command;

use piton_query::{Model, SpecSnapshot};

use crate::workspace::{compile_at, Workspace};

/// Where a snapshot comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The files as they are now.
    Working,
    /// A git revision: a commit, a branch or a tag.
    Git(String),
    /// Another directory that holds the project.
    Directory(PathBuf),
    /// The implementation baseline.
    Baseline,
    /// No declaration: the state before the first one.
    Empty,
}

impl Source {
    /// Reads what a person writes: `baseline`, `working`, a directory that
    /// exists, or else a git revision.
    pub fn parse(text: &str) -> Source {
        match text {
            "baseline" | "--baseline" => Source::Baseline,
            "working" | "worktree" | "." => Source::Working,
            other if Path::new(other).is_dir() => Source::Directory(PathBuf::from(other)),
            other => Source::Git(other.to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Source::Working => "working tree".into(),
            Source::Git(revision) => revision.clone(),
            Source::Directory(path) => path.display().to_string(),
            Source::Baseline => "baseline".into(),
            Source::Empty => "an empty specification".into(),
        }
    }

    /// The state to compare from when nobody names one: HEAD when it holds
    /// the project, else the baseline, else nothing. It needs no git.
    // piton: Diff.start
    pub fn start(workspace: &Workspace) -> Source {
        // The path with ./ is relative to the project, also below the top
        // level of the repository.
        if git(&workspace.root, &["cat-file", "-e", "HEAD:./piton.config.pi"]).is_ok() {
            Source::Git("HEAD".into())
        } else if crate::baseline::Baseline::path(&workspace.root).is_file() {
            Source::Baseline
        } else {
            Source::Empty
        }
    }
}

/// A temporary directory that is removed when it is dropped.
pub struct Scratch(pub PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The snapshot of the project declarations at a source.
pub fn snapshot(workspace: &Workspace, source: &Source) -> Result<SpecSnapshot, String> {
    match source {
        Source::Working => {
            let compilation = workspace.compile();
            Ok(Model::new(&compilation).project_snapshot())
        }
        Source::Baseline => {
            let baseline = crate::baseline::Baseline::load(&workspace.root)?
                .ok_or("this project has no implementation baseline; start one with `piton baseline init`")?;
            Ok(baseline.origin())
        }
        Source::Empty => Ok(SpecSnapshot::default()),
        Source::Directory(path) => {
            let compilation = compile_at(path)?;
            Ok(Model::new(&compilation).project_snapshot())
        }
        Source::Git(revision) => {
            let (scratch, root) = extract(workspace, revision)?;
            let compilation = compile_at(&root)?;
            let snapshot = Model::new(&compilation).project_snapshot();
            drop(scratch);
            Ok(snapshot)
        }
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_string())
}

/// The current commit and whether the specification has changes that are
/// not committed. `None` outside git.
pub fn head(workspace: &Workspace) -> Option<(String, bool)> {
    let commit = git(&workspace.root, &["rev-parse", "--short=12", "HEAD"]).ok()?;
    let (project, _) = workspace.project();
    let source = workspace.relative(&project.source_root);
    let dirty = git(&workspace.root, &["status", "--porcelain", "--", &source])
        .map(|text| !text.trim().is_empty())
        .unwrap_or(false);
    Some((commit, dirty))
}

/// Extracts the project files of a revision. Returns the scratch directory
/// and the project root inside it.
fn extract(workspace: &Workspace, revision: &str) -> Result<(Scratch, PathBuf), String> {
    let top = PathBuf::from(git(&workspace.root, &["rev-parse", "--show-toplevel"])?);
    let commit = git(&workspace.root, &["rev-parse", "--verify", &format!("{revision}^{{commit}}")])
        .map_err(|_| format!("`{revision}` is not a git revision of this repository"))?;
    let root = piton_core::paths::canonicalize(&workspace.root).unwrap_or_else(|_| workspace.root.clone());
    let top = piton_core::paths::canonicalize(&top).unwrap_or(top);
    let prefix = root.strip_prefix(&top).unwrap_or(Path::new("")).to_path_buf();
    let (project, _) = workspace.project();
    let mut wanted: Vec<PathBuf> = vec![prefix.join("piton.config.pi"), prefix.join(piton_compile::packages::TETHERS)];
    if let Ok(source) = project.source_root.strip_prefix(&workspace.root) {
        wanted.push(prefix.join(source));
    }
    // A path that the revision does not have makes `git archive` fail. Thus
    // only the paths that the revision has go to it.
    let mut present = Vec::new();
    for path in wanted {
        let text = path.to_string_lossy().replace('\\', "/");
        let text = if text.is_empty() { ".".to_string() } else { text };
        if !git(&top, &["ls-tree", "--name-only", &commit, "--", &text]).unwrap_or_default().is_empty() {
            present.push(text);
        }
    }
    if present.is_empty() {
        return Err(format!("revision `{revision}` has no Piton project at {}", prefix.display()));
    }
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "piton-rev-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    )));
    std::fs::create_dir_all(&scratch.0).map_err(|error| error.to_string())?;
    let archive = Command::new("git")
        .arg("-C")
        .arg(&top)
        .args(["archive", "--format=tar", &commit, "--"])
        .args(&present)
        .output()
        .map_err(|error| format!("cannot run git archive: {error}"))?;
    if !archive.status.success() {
        return Err(format!("git archive failed: {}", String::from_utf8_lossy(&archive.stderr).trim()));
    }
    unpack(&archive.stdout, &scratch.0)?;
    let root = scratch.0.join(&prefix);
    Ok((scratch, root))
}

/// Unpacks a tar archive of regular files and directories. Other entries
/// and paths that leave the directory are skipped.
fn unpack(bytes: &[u8], into: &Path) -> Result<(), String> {
    let mut at = 0;
    // A pax header gives a long path to the entry after it.
    let mut long_path: Option<String> = None;
    while at + 512 <= bytes.len() {
        let header = &bytes[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let field = |range: std::ops::Range<usize>| -> String {
            String::from_utf8_lossy(&header[range]).trim_end_matches('\0').to_string()
        };
        let name = field(0..100);
        let prefix = field(345..500);
        let size = usize::from_str_radix(field(124..136).trim().trim_end_matches('\0'), 8).unwrap_or(0);
        let kind = header[156];
        let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        at += 512;
        let data = bytes.get(at..at + size).ok_or("a truncated archive")?;
        at += size.div_ceil(512) * 512;
        if kind == b'x' {
            for record in String::from_utf8_lossy(data).lines() {
                if let Some((_, rest)) = record.split_once(" path=") {
                    long_path = Some(rest.to_string());
                }
            }
            continue;
        }
        let path = match long_path.take() {
            Some(long) if kind != b'g' => long,
            _ => path,
        };
        if path.split('/').any(|part| part == "..") || path.starts_with('/') {
            continue;
        }
        let target = into.join(&path);
        match kind {
            b'0' | 0 => {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::write(&target, data).map_err(|e| e.to_string())?;
            }
            b'5' => std::fs::create_dir_all(&target).map_err(|e| e.to_string())?,
            _ => {}
        }
    }
    Ok(())
}
