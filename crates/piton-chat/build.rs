//! Embeds the guidance library and the specification of Piton in the binary.
//!
//! The build script lists each file below `guidance/` and `spec/scope/` in
//! path order. It writes a table of their paths and their text to
//! `OUT_DIR`. Both are Piton source; the binary compiles them at run time.

// piton: InstructionLibrary.bundling

use std::path::{Path, PathBuf};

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

fn main() {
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
}
