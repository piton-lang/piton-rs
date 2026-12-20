//! Resolved Piton values for build scripts.
//!
//! A build script loads a Piton file with [`Export::load`]. The library runs
//! `piton compile --dependencies` and tells Cargo each file that the values
//! come from. The build script then makes native constants from the values
//! and writes them with [`write_if_changed`]. The application has no Piton
//! dependency at run time.
//!
//! With a snapshot path, each build that has Piton keeps a committed copy of
//! the values and a fingerprint of each dependency. A build without Piton
//! reads that copy, and fails when a dependency changed after it.

// piton: CargoBuild

pub mod rust;

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use serde_json::{Map, Value};

/// A failure of a build step. The text names the file, the value path and the remedy.
pub struct Error(String);

impl Error {
    /// Makes an error from a message.
    pub fn new(message: impl fmt::Display) -> Error {
        Error(message.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// The Debug form is the message, because `main` of a build script prints it.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\n{}", self.0)
    }
}

impl std::error::Error for Error {}

/// The resolved exports of one Piton file.
pub struct Export {
    source: PathBuf,
    value: Value,
    dependencies: Vec<PathBuf>,
}

impl Export {
    /// Loads the resolved exports of a Piton file, and keeps a snapshot at `snapshot`.
    ///
    /// Relative paths start at the directory of the package manifest.
    pub fn load(source: impl AsRef<Path>, snapshot: impl AsRef<Path>) -> Result<Export, Error> {
        load(source.as_ref(), Some(snapshot.as_ref()))
    }

    /// Loads the resolved exports of a Piton file without a snapshot. The build then needs Piton.
    pub fn load_without_snapshot(source: impl AsRef<Path>) -> Result<Export, Error> {
        load(source.as_ref(), None)
    }

    /// The whole resolved value: an object with one key for each export.
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The Piton files that the values come from.
    pub fn dependencies(&self) -> &[PathBuf] {
        &self.dependencies
    }

    /// The Piton file.
    pub fn source(&self) -> &Path {
        &self.source
    }

    /// The value at a dotted path, such as `Palette.blue`.
    pub fn get(&self, path: &str) -> Result<&Value, Error> {
        let mut current = &self.value;
        let mut walked = String::new();
        for key in path.split('.') {
            let object = current.as_object().ok_or_else(|| self.error(&walked, format!("is {}, not an object", kind(current))))?;
            current = object.get(key).ok_or_else(|| {
                let keys: Vec<&str> = object.keys().map(String::as_str).collect();
                let at = if walked.is_empty() { "the exports".to_string() } else { format!("`{walked}`") };
                self.error(path, format!("does not exist. The keys of {at} are: {}", keys.join(", ")))
            })?;
            if !walked.is_empty() {
                walked.push('.');
            }
            walked.push_str(key);
        }
        Ok(current)
    }

    /// The string at a dotted path.
    pub fn str(&self, path: &str) -> Result<&str, Error> {
        let value = self.get(path)?;
        value.as_str().ok_or_else(|| self.error(path, format!("is {}, not a string", kind(value))))
    }

    /// The number at a dotted path.
    pub fn number(&self, path: &str) -> Result<f64, Error> {
        let value = self.get(path)?;
        value.as_f64().ok_or_else(|| self.error(path, format!("is {}, not a number", kind(value))))
    }

    /// The boolean at a dotted path.
    pub fn bool(&self, path: &str) -> Result<bool, Error> {
        let value = self.get(path)?;
        value.as_bool().ok_or_else(|| self.error(path, format!("is {}, not true or false", kind(value))))
    }

    /// The object at a dotted path, with its keys in the order of the source.
    pub fn object(&self, path: &str) -> Result<&Map<String, Value>, Error> {
        let value = self.get(path)?;
        value.as_object().ok_or_else(|| self.error(path, format!("is {}, not an object", kind(value))))
    }

    /// The list at a dotted path.
    pub fn list(&self, path: &str) -> Result<&[Value], Error> {
        let value = self.get(path)?;
        value.as_array().map(Vec::as_slice).ok_or_else(|| self.error(path, format!("is {}, not a list", kind(value))))
    }

    /// An error about the value at a path. It names the Piton file.
    pub fn error(&self, path: &str, message: impl fmt::Display) -> Error {
        Error(format!("{}: `{path}` {message}", self.source.display()))
    }
}

/// Writes a file only when its content changed. It tells if it wrote.
///
/// An unchanged file keeps its modification time, so nothing that depends on it builds again.
pub fn write_if_changed(path: impl AsRef<Path>, contents: &str) -> Result<bool, Error> {
    let path = path.as_ref();
    if std::fs::read(path).ok().as_deref() == Some(contents.as_bytes()) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error(format!("cannot make {}: {e}", parent.display())))?;
    }
    // A write through a temporary file never leaves half of a file.
    let staging = path.with_extension("piton-build-tmp");
    std::fs::write(&staging, contents).map_err(|e| Error(format!("cannot write {}: {e}", staging.display())))?;
    std::fs::rename(&staging, path).map_err(|e| Error(format!("cannot write {}: {e}", path.display())))?;
    Ok(true)
}

/// The directory of the package manifest, or the current directory outside Cargo.
fn base() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base().join(path)
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Tells Cargo a line of build output. Outside a build script it does nothing.
fn cargo(line: &str) {
    if std::env::var_os("OUT_DIR").is_some() {
        println!("cargo:{line}");
    }
}

fn load(source: &Path, snapshot: Option<&Path>) -> Result<Export, Error> {
    let file = absolute(source);
    let snapshot = snapshot.map(absolute);
    cargo("rerun-if-env-changed=PITON");
    let program = std::env::var_os("PITON").unwrap_or_else(|| "piton".into());
    let output = Command::new(&program).arg("compile").arg("--dependencies").arg(&file).current_dir(base()).output();
    let output = match output {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return match snapshot {
                Some(snapshot) => from_snapshot(source, &snapshot),
                None => Err(Error(format!(
                    "cannot run `{}` to compile {}. Install Piton, or name the program in the PITON environment variable.",
                    Path::new(&program).display(),
                    file.display()
                ))),
            };
        }
        Err(error) => return Err(Error(format!("cannot run `{}`: {error}", Path::new(&program).display()))),
    };
    if !output.status.success() {
        let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stdout));
        // Each file of the project stays watched, so a correction runs the build script again.
        cargo(&format!("rerun-if-changed={}", file.display()));
        return Err(Error(format!("piton cannot compile {}:\n{}", file.display(), text.trim_end())));
    }
    let wrapper: Value = serde_json::from_slice(&output.stdout).map_err(|e| Error(format!("piton gave output that is not JSON: {e}")))?;
    let value = wrapper.get("value").and_then(Value::as_str).ok_or_else(|| Error("the output of piton has no `value` string".into()))?;
    let value: Value = serde_json::from_str(value).map_err(|e| Error(format!("the `value` of piton is not JSON: {e}")))?;
    let dependencies: Vec<PathBuf> = wrapper
        .get("dependencies")
        .and_then(Value::as_array)
        .ok_or_else(|| Error("the output of piton has no `dependencies` list".into()))?
        .iter()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .collect();
    for dependency in &dependencies {
        cargo(&format!("rerun-if-changed={}", dependency.display()));
    }
    let export = Export { source: source.to_path_buf(), value, dependencies };
    if let Some(snapshot) = snapshot {
        write_if_changed(&snapshot, &snapshot_text(&export)?)?;
    }
    Ok(export)
}

/// The snapshot: the values, and each dependency with a fingerprint of its content.
/// Paths are relative to the manifest directory, so that the file is the same in each checkout.
fn snapshot_text(export: &Export) -> Result<String, Error> {
    let root = base().canonicalize().unwrap_or_else(|_| base());
    let mut dependencies = Vec::new();
    for path in &export.dependencies {
        let bytes = std::fs::read(path).map_err(|e| Error(format!("cannot read {}: {e}", path.display())))?;
        let shown = path.strip_prefix(&root).unwrap_or(path);
        let mut entry = Map::new();
        entry.insert("path".into(), Value::String(slashes(shown)));
        entry.insert("fingerprint".into(), Value::String(fingerprint(&bytes)));
        dependencies.push(Value::Object(entry));
    }
    let mut object = Map::new();
    object.insert("generated".into(), Value::String("by piton-build. Commit this file. Do not edit it.".into()));
    object.insert("source".into(), Value::String(slashes(&export.source)));
    object.insert("dependencies".into(), Value::Array(dependencies));
    object.insert("value".into(), export.value.clone());
    let mut text = serde_json::to_string_pretty(&Value::Object(object)).map_err(|e| Error(e.to_string()))?;
    text.push('\n');
    Ok(text)
}

fn from_snapshot(source: &Path, snapshot: &Path) -> Result<Export, Error> {
    cargo(&format!("rerun-if-changed={}", snapshot.display()));
    let text = std::fs::read_to_string(snapshot).map_err(|e| {
        Error(format!(
            "Piton is not installed, and the snapshot {} cannot be read: {e}. Install Piton, or name the program in the PITON environment variable.",
            snapshot.display()
        ))
    })?;
    let stored: Value = serde_json::from_str(&text).map_err(|e| Error(format!("the snapshot {} is not valid: {e}", snapshot.display())))?;
    let refresh = "Install Piton and build again to refresh the snapshot, or name the program in the PITON environment variable.";
    let mut dependencies = Vec::new();
    for entry in stored.get("dependencies").and_then(Value::as_array).into_iter().flatten() {
        let (Some(path), Some(expected)) = (entry.get("path").and_then(Value::as_str), entry.get("fingerprint").and_then(Value::as_str)) else {
            return Err(Error(format!("the snapshot {} has a dependency without a path or fingerprint", snapshot.display())));
        };
        let file = absolute(Path::new(path));
        cargo(&format!("rerun-if-changed={}", file.display()));
        let bytes = std::fs::read(&file).map_err(|e| Error(format!("{path}, a dependency of the snapshot, cannot be read: {e}. {refresh}")))?;
        if fingerprint(&bytes) != expected {
            return Err(Error(format!("{path} changed after the snapshot {} was made, so its values are stale. {refresh}", snapshot.display())));
        }
        dependencies.push(file);
    }
    let value = stored.get("value").cloned().ok_or_else(|| Error(format!("the snapshot {} has no value", snapshot.display())))?;
    Ok(Export { source: source.to_path_buf(), value, dependencies })
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The 64-bit FNV-1a hash of the bytes, in hex. It finds a change, and it is not a security check.
fn fingerprint(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(value: Value) -> Export {
        Export { source: "spec/design.pi".into(), value, dependencies: Vec::new() }
    }

    #[test]
    fn paths_reach_values_and_errors_name_the_keys() {
        let data = export(serde_json::json!({"Palette": {"blue": "#2F6BFF", "teal": "#14C8B2"}, "Motion": {"pulsePeriodMs": 4200}}));
        assert_eq!(data.str("Palette.blue").unwrap(), "#2F6BFF");
        assert_eq!(data.number("Motion.pulsePeriodMs").unwrap(), 4200.0);
        let missing = data.str("Palette.red").unwrap_err().to_string();
        assert!(missing.contains("spec/design.pi") && missing.contains("Palette.red") && missing.contains("blue, teal"), "{missing}");
        let wrong = data.str("Motion.pulsePeriodMs").unwrap_err().to_string();
        assert!(wrong.contains("not a string"), "{wrong}");
    }

    #[test]
    fn an_unchanged_file_is_not_written() {
        let path = std::env::temp_dir().join(format!("piton-build-{}.rs", std::process::id()));
        assert!(write_if_changed(&path, "a").unwrap());
        assert!(!write_if_changed(&path, "a").unwrap());
        assert!(write_if_changed(&path, "b").unwrap());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn fingerprints_differ_for_different_content() {
        assert_ne!(fingerprint(b"blue: #2F6BFF"), fingerprint(b"blue: #2F6BFE"));
        assert_eq!(fingerprint(b""), "fnv1a64:cbf29ce484222325");
    }
}
