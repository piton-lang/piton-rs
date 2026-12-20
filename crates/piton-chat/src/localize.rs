//! Localization: where in the project the user's request points.
//!
//! The harness finds names in the user message. These are paths, file
//! names with a location (`src/app.rs:40`) and identifiers in backticks.
//! They are also CamelCase and snake_case names, and Piton declaration
//! names such as `GlassMaterial.Refraction`. It then looks for them with one bounded
//! search and a time limit. It makes no model call and builds no index.
//!
//! The result is a short `[Located: ...]` note before the user message. It
//! names candidates; it does not claim that they are the right ones.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crate::tools::ToolContext;

/// The most names that one message gives to the search.
const MAX_NAMES: usize = 6;
/// The most locations in the note.
const MAX_HITS: usize = 10;
/// The time limit of the search.
pub const BUDGET: Duration = Duration::from_millis(1500);

const COMMON: &[&str] = &[
    "README", "TODO", "API", "CLI", "TUI", "JSON", "YAML", "TOML", "HTML", "CSS", "HTTP", "URL", "OK", "PR", "CI", "UI", "LSP",
    "MCP", "AGENTS", "CLAUDE", "Rust", "TypeScript", "JavaScript", "Python", "GitHub", "Piton", "Belay",
];

/// A name from the message.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Name {
    /// A path or a file name, with an optional line.
    Path(String, Option<usize>),
    /// An identifier, such as `parse_header` or `GlassMaterial`.
    Ident(String),
}

fn is_ident(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// True for a name that is probably code: CamelCase with two capitals,
/// snake_case, or a name in backticks.
fn looks_like_code(word: &str, quoted: bool) -> bool {
    if word.len() < 3 || !is_ident(word) || COMMON.contains(&word) {
        return false;
    }
    if quoted {
        return true;
    }
    let inner_upper = word.chars().skip(1).any(|c| c.is_ascii_uppercase());
    let lower = word.chars().any(|c| c.is_ascii_lowercase());
    (word.contains('_') && lower && word.len() > 4) || (inner_upper && lower)
}

/// The names in a message, in order, without duplicates.
pub fn names(text: &str) -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    let push = |name: Name, out: &mut Vec<Name>| {
        if !out.contains(&name) {
            out.push(name);
        }
    };
    let quoted: BTreeSet<&str> = text.split('`').skip(1).step_by(2).collect();
    let tokens = text.split(|c: char| c.is_whitespace() || matches!(c, '`' | '(' | ')' | '"' | '\'' | ',' | ';' | '<' | '>' | '[' | ']'));
    for raw in tokens {
        let token = raw.trim_matches(|c: char| matches!(c, '.' | ':' | '!' | '?' | '*'));
        if token.is_empty() || token.contains("://") {
            continue;
        }
        let is_quoted = quoted.iter().any(|q| q.contains(token));
        // A path, or a file name with an extension, with an optional line.
        let (path, line) = match token.rsplit_once(':') {
            Some((p, l)) if l.chars().all(|c| c.is_ascii_digit()) && !l.is_empty() => (p, l.parse().ok()),
            _ => (token, None),
        };
        let path = match path.rsplit_once(':') {
            Some((p, l)) if l.chars().all(|c| c.is_ascii_digit()) && !l.is_empty() => p,
            _ => path,
        };
        let has_extension = path.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty() && (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) && ext.chars().any(|c| c.is_ascii_lowercase())
        });
        let first_lower = path.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '.' || c == '_');
        let is_path = (path.contains('/') && !path.starts_with('/') && path.len() > 2) || (has_extension && (first_lower || is_quoted));
        if is_path {
            push(Name::Path(path.to_string(), line), &mut out);
            continue;
        }
        // A Piton name such as GlassMaterial.Refraction, or a method
        // such as Parser.parse_header.
        if let Some((head, tail)) = token.split_once('.') {
            if is_ident(head) && is_ident(tail.split('.').next().unwrap_or("")) && head.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                push(Name::Ident(head.to_string()), &mut out);
                let last = tail.rsplit('.').next().unwrap_or(tail);
                if last.len() > 2 {
                    push(Name::Ident(last.to_string()), &mut out);
                }
                continue;
            }
        }
        if looks_like_code(token, is_quoted) {
            push(Name::Ident(token.to_string()), &mut out);
        }
    }
    out.truncate(MAX_NAMES);
    out
}

/// One location.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub name: String,
    pub file: String,
    pub line: Option<usize>,
    pub kind: &'static str,
}

/// Finds the names in the project. The search stops at the time limit.
pub fn locate(ctx: &ToolContext, text: &str, budget: Duration) -> Vec<Hit> {
    let names = names(text);
    if names.is_empty() {
        return Vec::new();
    }
    let started = Instant::now();
    let mut hits = Vec::new();
    let mut files: Option<Vec<String>> = None;
    for name in &names {
        let Name::Path(path, line) = name else { continue };
        let path = path.trim_start_matches("./");
        let absolute = ctx.root.join(path);
        if absolute.is_file() || absolute.is_dir() {
            if !ctx.is_denied(&absolute) {
                hits.push(Hit { name: path.to_string(), file: path.to_string(), line: *line, kind: if absolute.is_dir() { "directory" } else { "file" } });
            }
            continue;
        }
        // A file name without its directory.
        let all = files.get_or_insert_with(|| {
            piton_source::walk::Walk::new(&ctx.root).limit(20_000).files().files.iter().map(|f| piton_source::relative(&ctx.root, f)).collect()
        });
        let wanted = format!("/{path}");
        for file in all.iter().filter(|f| f.ends_with(&wanted) || *f == path).take(3) {
            if !ctx.is_denied(&ctx.root.join(file)) {
                hits.push(Hit { name: path.to_string(), file: file.clone(), line: *line, kind: "file" });
            }
        }
    }
    let idents: Vec<&str> = names.iter().filter_map(|n| if let Name::Ident(i) = n { Some(i.as_str()) } else { None }).collect();
    if !idents.is_empty() && started.elapsed() < budget {
        let alternatives = idents.iter().map(|i| regex::escape(i)).collect::<Vec<_>>().join("|");
        // Definitions in common languages, and Piton landmarks.
        let pattern = format!(
            r"(?:\b(?:fn|struct|enum|trait|type|impl|class|def|function|interface|const|let|var|mod|anchor|abstract anchor|export anchor|[a-z][a-z-]*)\s+(?:{alternatives})\b)|(?:piton:\s*(?:{alternatives})\b)"
        );
        let search = piton_source::search::Search {
            pattern,
            regex: true,
            case_sensitive: true,
            glob: None,
            context: 0,
            max_matches: 40,
            max_per_file: 4,
        };
        let root = ctx.root.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(search.run(&root, &root));
        });
        let left = budget.saturating_sub(started.elapsed());
        if let Ok(Ok(found)) = receiver.recv_timeout(left) {
            for found in found.matches {
                if ctx.is_denied(&ctx.root.join(&found.file)) {
                    continue;
                }
                let Some(name) = idents.iter().find(|i| found.text.contains(*i)) else { continue };
                let kind = if found.text.contains("piton:") { "landmark" } else { "definition" };
                hits.push(Hit { name: name.to_string(), file: found.file, line: Some(found.line), kind });
            }
        }
    }
    // Definitions before landmarks would hide the landmarks; keep both
    // kinds but bound the count for each name.
    let mut out: Vec<Hit> = Vec::new();
    for hit in hits {
        if out.iter().filter(|h| h.name == hit.name).count() < 4 && !out.contains(&hit) {
            out.push(hit);
        }
    }
    out.truncate(MAX_HITS);
    out
}

/// The note for the model, or nothing.
pub fn note(ctx: &ToolContext, text: &str) -> Option<String> {
    let hits = locate(ctx, text, BUDGET);
    if hits.is_empty() {
        return None;
    }
    let items: Vec<String> = hits
        .iter()
        .map(|h| match (h.kind, h.line) {
            ("file" | "directory", Some(line)) => format!("{} (line {line})", h.file),
            ("file" | "directory", None) => h.file.clone(),
            (kind, Some(line)) => format!("{} {kind} at {}:{line}", h.name, h.file),
            (kind, None) => format!("{} {kind} in {}", h.name, h.file),
        })
        .collect();
    Some(format!("Located by the harness from names in the request (candidates, not verified): {}", items.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_a_request() {
        let names = names("Fix the crash in `parse_header` (src/parser.rs:40) when GlassMaterial.Refraction is null; see TokenStream and the README.");
        assert_eq!(
            names,
            vec![
                Name::Ident("parse_header".into()),
                Name::Path("src/parser.rs".into(), Some(40)),
                Name::Ident("GlassMaterial".into()),
                Name::Ident("Refraction".into()),
                Name::Ident("TokenStream".into()),
            ]
        );
        assert!(super::names("Please make it faster and simpler.").is_empty());
    }

    #[test]
    fn locates_definitions_and_landmarks() {
        let root = std::env::temp_dir().join(format!("piton-chat-localize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/parser.rs"), "pub fn parse_header() {}\n").unwrap();
        std::fs::write(root.join("src/glass.rs"), "// piton: GlassMaterial.Refraction\nfn refract() {}\n").unwrap();
        let ctx = ToolContext::new(&root);
        let text = note(&ctx, "Why does `parse_header` fail, and where is GlassMaterial.Refraction done? Look at parser.rs").unwrap();
        assert!(text.contains("parse_header definition at src/parser.rs:1"), "{text}");
        assert!(text.contains("GlassMaterial landmark at src/glass.rs:1"), "{text}");
        assert!(text.contains("src/parser.rs"), "{text}");
    }
}
