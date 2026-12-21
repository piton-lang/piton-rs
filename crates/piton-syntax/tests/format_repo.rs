//! The formatter on every `.pi` file of the repository. A second format
//! must give the same text as the first format.

use std::path::{Path, PathBuf};

use piton_syntax::format;

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "node_modules" || name == "target") {
                continue;
            }
            collect(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "pi") {
            out.push(path);
        }
    }
}

#[test]
fn formatting_the_repository_twice_changes_nothing() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["spec", "plugins", "crates/piton-chat-core/guidance", "examples", "editors/fixtures"] {
        collect(&root.join(dir), &mut files);
    }
    assert!(files.len() > 100, "found only {} files", files.len());
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap();
        // A file that does not parse has no canonical form.
        let Ok(once) = format::format_checked(&source, &path) else { continue };
        assert_eq!(format::format(&once, &path), once, "{}", path.display());
    }
}
