//! Content search with bounded output.

use std::path::{Path, PathBuf};

use regex::Regex;

use crate::walk::Walk;

/// One matching line.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Match {
    pub file: String,
    pub line: usize,
    pub text: String,
    /// Lines before and after the match, when the search asked for them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<(usize, String)>,
}

/// A search request.
pub struct Search {
    pub pattern: String,
    /// Treat the pattern as a regular expression. Else it is literal text.
    pub regex: bool,
    pub case_sensitive: bool,
    pub glob: Option<String>,
    pub context: usize,
    pub max_matches: usize,
    /// The most matches from one file.
    pub max_per_file: usize,
}

/// The result of a search.
#[derive(Debug, Default, serde::Serialize)]
pub struct Found {
    pub matches: Vec<Match>,
    pub files_searched: usize,
    /// True when the search stopped at a limit. More matches can exist.
    pub truncated: bool,
    /// Files that the search skipped: binary or larger than 2 MB.
    pub skipped: usize,
}

const LARGEST: u64 = 2_000_000;

impl Search {
    pub fn literal(pattern: &str) -> Search {
        Search {
            pattern: pattern.to_string(),
            regex: false,
            case_sensitive: false,
            glob: None,
            context: 0,
            max_matches: 100,
            max_per_file: 20,
        }
    }

    pub fn matcher(&self) -> Result<Regex, String> {
        let body = if self.regex { self.pattern.clone() } else { regex::escape(&self.pattern) };
        let body = if self.case_sensitive { body } else { format!("(?i){body}") };
        Regex::new(&body).map_err(|error| format!("invalid pattern: {error}"))
    }

    /// Searches the files below `root`, or the one file `root` names. The
    /// result shows each file relative to `base`.
    pub fn run(&self, root: &Path, base: &Path) -> Result<Found, String> {
        let matcher = self.matcher()?;
        let files: Vec<PathBuf> = if root.is_file() {
            vec![root.to_path_buf()]
        } else {
            let files = Walk::new(root).glob(self.glob.as_deref()).files().files;
            // A caller can also write the glob from `base`, as `src/**/*.rs`.
            match self.glob.as_deref() {
                Some(glob) if files.is_empty() && root != base && root.starts_with(base) => {
                    Walk::new(base).glob(Some(glob)).files().files.into_iter().filter(|file| file.starts_with(root)).collect()
                }
                _ => files,
            }
        };
        let mut found = Found::default();
        for file in files {
            if found.matches.len() >= self.max_matches {
                found.truncated = true;
                break;
            }
            if std::fs::metadata(&file).map(|meta| meta.len() > LARGEST).unwrap_or(true) {
                found.skipped += 1;
                continue;
            }
            let Ok(bytes) = std::fs::read(&file) else { continue };
            if crate::is_binary(&bytes) {
                found.skipped += 1;
                continue;
            }
            found.files_searched += 1;
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            let mut in_file = 0;
            for (index, line) in lines.iter().enumerate() {
                if !matcher.is_match(line) {
                    continue;
                }
                if in_file >= self.max_per_file || found.matches.len() >= self.max_matches {
                    found.truncated = true;
                    break;
                }
                in_file += 1;
                let context = if self.context == 0 {
                    Vec::new()
                } else {
                    let start = index.saturating_sub(self.context);
                    let end = (index + self.context + 1).min(lines.len());
                    (start..end).filter(|i| *i != index).map(|i| (i + 1, clip(lines[i]))).collect()
                };
                found.matches.push(Match { file: crate::relative(base, &file), line: index + 1, text: clip(line), context });
            }
        }
        Ok(found)
    }
}

/// A line of at most 300 characters.
pub fn clip(line: &str) -> String {
    if line.chars().count() <= 300 {
        line.to_string()
    } else {
        format!("{}… [line shortened]", line.chars().take(300).collect::<String>())
    }
}
