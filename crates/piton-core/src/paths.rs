//! Paths in the form that all Piton crates use.

use std::path::{Path, PathBuf};

/// The real path, as [`std::fs::canonicalize`] gives it, but without the
/// verbatim prefix `\\?\` of Windows. Other programs, such as git, do not
/// accept that prefix, and a path with it is not below the same path without
/// it.
pub fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(without_verbatim_prefix)
}

/// A path as text with forward slashes on each platform. On Unix a backslash
/// is a usual character of a name, so it stays.
pub fn forward(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) { text.replace('\\', "/") } else { text.into_owned() }
}

fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else if let Some(local) = text.strip_prefix(r"\\?\") {
        PathBuf::from(local)
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_path_has_no_verbatim_prefix() {
        assert_eq!(without_verbatim_prefix(r"\\?\C:\work\app".into()), PathBuf::from(r"C:\work\app"));
        assert_eq!(without_verbatim_prefix(r"\\?\UNC\server\share".into()), PathBuf::from(r"\\server\share"));
        assert_eq!(without_verbatim_prefix("/work/app".into()), PathBuf::from("/work/app"));
    }
}
