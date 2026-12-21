//! Embeds the guidance library and the specification of Piton in the binary,
//! and makes Rust constants from the limits of Piton Chat.
//!
//! The build script lists each file below `guidance/` and `spec/scope/` in
//! path order. It writes a table of their paths and their text to
//! `OUT_DIR`. Both are Piton source; the binary compiles them at run time.
//!
//! The limits come from `spec/scope/tooling/cli/ChatLimits.pi` through
//! piton-build. This crate is part of Piton, so a clean build has no Piton
//! program. The committed snapshot `piton/limits.json` holds the values. The
//! build reads it first and runs Piton only to refresh a stale snapshot, or
//! when the PITON environment variable names the program.

// piton: InstructionLibrary.bundling

use std::fmt::Write;
use std::path::{Path, PathBuf};

use piton_build::{rust, write_if_changed, Error, Export};

/// The native type of each limit, by its group and key in ChatLimits.
const LIMITS: &[(&str, &str, &str)] = &[
    ("context", "compactAt", "f64"),
    ("context", "shareTokens", "u64"),
    ("context", "unknownWindowTokens", "u64"),
    ("context", "discoveries", "usize"),
    ("context", "failedApproaches", "usize"),
    ("context", "savedFailures", "usize"),
    ("context", "savedPatterns", "usize"),
    ("context", "savedCommands", "usize"),
    ("waits", "streamIdleSeconds", "u64"),
    ("waits", "requestTimeoutSeconds", "u64"),
    ("retries", "attempts", "u32"),
    ("retries", "firstWaitSeconds", "u64"),
    ("drafts", "count", "usize"),
    ("drafts", "megabytes", "usize"),
    ("monitor", "repeats", "u32"),
    ("monitor", "stallCalls", "usize"),
    ("loop", "parallelReads", "usize"),
    ("permissions", "reviewerTimeoutSeconds", "u64"),
    ("prompt", "skills", "usize"),
    ("specification", "invalidRounds", "usize"),
    ("guidance", "questionTokens", "u64"),
    ("guidance", "smallTokens", "u64"),
    ("guidance", "ordinaryTokens", "u64"),
    ("guidance", "substantialTokens", "u64"),
    ("guidance", "complexTokens", "u64"),
    ("review", "rounds", "usize"),
    ("review", "autoFiles", "usize"),
    ("review", "autoLines", "usize"),
    ("review", "autoDeclarations", "usize"),
    ("research", "searchResults", "u64"),
    ("research", "pageCharacters", "usize"),
    ("research", "findMatches", "usize"),
    ("research", "queryCharacters", "usize"),
    ("workstation", "contextWarningPercent", "u64"),
];

// piton: ChatLimits
/// The Rust constants of the limits. A key without a native type is an
/// error, so that each new limit gets a decision here.
fn limits() -> Result<String, Error> {
    let export = Export::load_snapshot_first("../../spec/scope/tooling/cli/ChatLimits.pi", "piton/limits.json")?;
    let mut code = rust::header(&export);
    for (group, values) in export.object("ChatLimits")? {
        let Some(values) = values.as_object() else { continue };
        for key in values.keys() {
            if !LIMITS.iter().any(|(g, k, _)| g == group && k == key) {
                return Err(export.error(&format!("ChatLimits.{group}.{key}"), "has no native type. Add it to LIMITS in crates/piton-chat-core/build.rs"));
            }
        }
    }
    for (group, key, kind) in LIMITS {
        let path = format!("ChatLimits.{group}.{key}");
        let value = export.number(&path)?;
        let literal = if *kind == "f64" {
            rust::float(value)
        } else if value >= 0.0 && value.fract() == 0.0 && value <= u32::MAX as f64 {
            format!("{}", value as u64)
        } else {
            return Err(export.error(&path, format!("is {value}, not a whole number from 0 to {}", u32::MAX)));
        };
        writeln!(code, "/// ChatLimits.{group}.{key}\npub const {}: {kind} = {literal};", rust::const_name(&format!("{group}_{key}"))).unwrap();
    }
    Ok(code)
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|e| e == "pi") {
            files.push(path);
        }
    }
}

/// A table of the files below `roots` as a constant, with paths from `base`.
fn table(doc: &str, name: &str, roots: &[PathBuf], base: &Path) -> (String, u64) {
    let mut files = Vec::new();
    for root in roots {
        println!("cargo:rerun-if-changed={}", root.display());
        collect(root, &mut files);
    }
    files.sort();
    let mut code = format!("/// {doc}\npub const {name}: &[(&str, &str)] = &[\n");
    // An FNV-1a hash of each path and text.
    let mut hash: u64 = 0xcbf29ce484222325;
    for file in &files {
        println!("cargo:rerun-if-changed={}", file.display());
        let relative = file.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
        for byte in relative.bytes().chain(std::fs::read(file).unwrap_or_default()) {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        code.push_str(&format!("    ({relative:?}, include_str!({:?})),\n", file.display().to_string()));
    }
    code.push_str("];\n");
    (code, hash)
}

fn main() -> Result<(), Error> {
    let crate_root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = crate_root.join("guidance");
    // piton: GuidanceStatus
    // The revision says which guidance a binary carries.
    let (mut code, hash) = table("Each file of the guidance library: its path and its text.", "FILES", &[root.clone()], &root);
    // piton: InstructionLibrary.knowledge
    // The scope refers to the skills and commands in agent.
    let project = crate_root.join("../..");
    let (spec, _) = table("Each file of the specification of Piton: its path and its text.", "SPECIFICATION", &[project.join("spec/scope"), project.join("spec/agent")], &project);
    code.push_str(&spec);
    code.push_str(&format!("/// The revision of the embedded guidance.\npub const REVISION: &str = \"{hash:016x}\";\n"));
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("guidance_files.rs");
    if std::fs::read_to_string(&out).ok().as_deref() != Some(code.as_str()) {
        std::fs::write(out, code).unwrap();
    }
    write_if_changed(rust::out_dir().join("limits.rs"), &limits()?)?;
    Ok(())
}
