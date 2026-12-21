//! Code landmarks.
//!
//! A landmark is a comment such as `// piton: GlassMaterial.refraction` in
//! the code. It names a declaration or a property for a person or an agent
//! who looks for the code of a specification. A landmark is a hint, not an
//! association. This module finds the landmarks of a project, resolves each
//! target and counts them in each directory.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use piton_core::{Span, Value};
use piton_query::{Decl, DeclSource, Model};
use serde::Serialize;

/// One landmark in the code.
#[derive(Debug, Clone, Serialize)]
pub struct Landmark {
    /// The file, relative to the project root.
    pub file: String,
    /// The line, from 1.
    pub line: usize,
    /// The target as written.
    pub target: String,
    /// The byte range of the target in the file.
    #[serde(skip)]
    pub span: Span,
}

/// A landmark whose target names no declaration, or more than one.
#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    pub file: String,
    pub line: usize,
    pub target: String,
    pub message: String,
    /// The nearest names, or the keys to choose from.
    pub near: Vec<String>,
    #[serde(skip)]
    pub span: Span,
}

/// The count of landmarks in one directory.
#[derive(Debug, Clone, Serialize)]
pub struct Directory {
    pub directory: String,
    pub files: usize,
    pub landmarks: usize,
    pub problems: usize,
}

/// The languages whose comments the scan knows.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    Rust,
    Script,
    Go,
    Python,
}

fn family(path: &Path) -> Option<Family> {
    match path.extension()?.to_str()? {
        "rs" => Some(Family::Rust),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => Some(Family::Script),
        "go" => Some(Family::Go),
        "py" => Some(Family::Python),
        _ => None,
    }
}

/// The files of the code: each file that the ignore rules keep below the
/// project root, without the source root, tethers/ and nested projects.
pub fn code_files(root: &Path, source_root: &Path) -> Vec<PathBuf> {
    let files = piton_source::walk::Walk::new(root).files().files;
    let tethers = root.join(piton_compile::packages::TETHERS);
    let nested: Vec<PathBuf> = files
        .iter()
        .filter(|file| file.file_name().is_some_and(|name| name == "piton.config.pi"))
        .filter_map(|file| file.parent().map(Path::to_path_buf))
        .filter(|directory| directory != root)
        .collect();
    files
        .into_iter()
        .filter(|file| family(file).is_some())
        .filter(|file| !file.starts_with(source_root) || source_root == root)
        .filter(|file| !file.starts_with(&tethers))
        .filter(|file| !nested.iter().any(|directory| file.starts_with(directory)))
        .collect()
}

/// The landmarks of one file, with the line and the byte range of each
/// target. Only a comment that starts with `piton:` is a landmark. Text in a
/// string is never a comment.
pub fn scan(path: &Path, text: &str) -> Vec<(usize, Span, String)> {
    let Some(family) = family(path) else { return Vec::new() };
    if !text.contains("piton:") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (start, end) in comments(text, family) {
        let comment = &text[start..end];
        let mut offset = start;
        for line in comment.split_inclusive('\n') {
            let body = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '/' | '*' | '!' | '#'));
            if let Some(rest) = body.strip_prefix("piton:") {
                let lead = rest.len() - rest.trim_start().len();
                let target: String = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '#'))
                    .collect();
                let target = target.trim_end_matches('.').to_string();
                if target.chars().next().is_some_and(char::is_alphabetic) {
                    let at = offset + (line.len() - body.len()) + "piton:".len() + lead;
                    let number = text[..at].matches('\n').count() + 1;
                    out.push((number, Span::new(at, at + target.len()), target));
                }
            }
            offset += line.len();
        }
    }
    out
}

/// The byte ranges of the comments of a text, without their opening marks.
/// The lexer knows strings, raw strings, characters and nested block
/// comments well enough to tell code from text.
fn comments(text: &str, family: Family) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let line_end = |from: usize| bytes[from..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |p| from + p);
    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        match (family, b) {
            (Family::Python, b'#') => {
                let end = line_end(i);
                out.push((i + 1, end));
                i = end;
            }
            (Family::Python, b'"' | b'\'') => {
                let triple = bytes.get(i + 1) == Some(&b) && bytes.get(i + 2) == Some(&b);
                i = if triple { close_triple(bytes, i + 3, b) } else { close_line_quote(bytes, i + 1, b) };
            }
            (Family::Python, _) => i += 1,
            (_, b'/') if next == Some(b'/') => {
                let end = line_end(i);
                out.push((i + 2, end));
                i = end;
            }
            (_, b'/') if next == Some(b'*') => {
                let (end, close) = close_block(bytes, i + 2, family == Family::Rust);
                out.push((i + 2, end));
                i = close;
            }
            (Family::Script, b'"' | b'\'') => i = close_line_quote(bytes, i + 1, b),
            (_, b'"') => i = close_quote(bytes, i + 1, b'"'),
            (Family::Script, b'`') => i = close_quote(bytes, i + 1, b'`'),
            (Family::Go, b'`') => i = bytes[i + 1..].iter().position(|b| *b == b'`').map_or(bytes.len(), |p| i + p + 2),
            (Family::Rust | Family::Go, b'\'') => i = close_character(text, i),
            (Family::Rust, b'r' | b'b' | b'c') if !previous_is_ident(bytes, i) => i = raw_string(bytes, i).unwrap_or(i + 1),
            _ => i += 1,
        }
    }
    out
}

fn previous_is_ident(bytes: &[u8], i: usize) -> bool {
    i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
}

/// The end of a quoted text whose content starts at `from`. A backslash
/// escapes the next byte.
fn close_quote(bytes: &[u8], mut from: usize, quote: u8) -> usize {
    while from < bytes.len() {
        match bytes[from] {
            b'\\' => from += 2,
            b if b == quote => return from + 1,
            _ => from += 1,
        }
    }
    bytes.len()
}

/// The end of a quoted text that cannot hold a line break. A line break
/// ends it also when the quote is missing, for example in a regular
/// expression of a script.
fn close_line_quote(bytes: &[u8], mut from: usize, quote: u8) -> usize {
    while from < bytes.len() {
        match bytes[from] {
            b'\\' => from += 2,
            b'\n' => return from,
            b if b == quote => return from + 1,
            _ => from += 1,
        }
    }
    bytes.len()
}

fn close_triple(bytes: &[u8], mut from: usize, quote: u8) -> usize {
    while from < bytes.len() {
        if bytes[from] == b'\\' {
            from += 2;
        } else if bytes[from..].starts_with(&[quote, quote, quote]) {
            return from + 3;
        } else {
            from += 1;
        }
    }
    bytes.len()
}

/// The end of the content of a block comment, and the position after it.
fn close_block(bytes: &[u8], mut from: usize, nests: bool) -> (usize, usize) {
    let mut depth = 1;
    while from < bytes.len() {
        if bytes[from..].starts_with(b"*/") {
            depth -= 1;
            if depth == 0 {
                return (from, from + 2);
            }
            from += 2;
        } else if nests && bytes[from..].starts_with(b"/*") {
            depth += 1;
            from += 2;
        } else {
            from += 1;
        }
    }
    (bytes.len(), bytes.len())
}

/// A character literal such as `'a'` or `'\n'`, or else a lifetime.
fn close_character(text: &str, at: usize) -> usize {
    let rest = &text[at + 1..];
    if rest.starts_with('\\') {
        return rest.find('\'').filter(|end| *end <= 12).map_or(at + 1, |end| at + 1 + end + 1);
    }
    let mut chars = rest.chars();
    match (chars.next(), chars.next()) {
        (Some(c), Some('\'')) if c != '\'' => at + 1 + c.len_utf8() + 1,
        _ => at + 1,
    }
}

/// A Rust raw or byte string at `at`: `r"…"`, `r#"…"#`, `b"…"` or `br"…"`.
fn raw_string(bytes: &[u8], at: usize) -> Option<usize> {
    let mut i = at;
    if matches!(bytes[i], b'b' | b'c') {
        i += 1;
    }
    let raw = bytes.get(i) == Some(&b'r');
    if raw {
        i += 1;
    }
    let hashes = bytes[i..].iter().take_while(|b| **b == b'#').count();
    i += hashes;
    if bytes.get(i) != Some(&b'"') || (!raw && (hashes > 0 || i == at)) {
        return None;
    }
    if !raw {
        return Some(close_quote(bytes, i + 1, b'"'));
    }
    let mut close = vec![b'"'];
    close.extend(std::iter::repeat_n(b'#', hashes));
    let start = i + 1;
    let end = bytes[start..].windows(close.len()).position(|w| w == close.as_slice()).map_or(bytes.len(), |p| start + p + close.len());
    Some(end)
}

/// The resolution of targets against one compilation.
pub struct Resolver<'m, 'c> {
    model: &'m Model<'c>,
    by_name: HashMap<String, Vec<Decl>>,
}

/// What a target names.
pub enum Resolution {
    Found,
    Missing(Vec<String>),
    /// The declaration is there, but the property path is not.
    NoProperty(Vec<String>),
    Ambiguous(Vec<String>),
}

impl<'m, 'c> Resolver<'m, 'c> {
    pub fn new(model: &'m Model<'c>) -> Resolver<'m, 'c> {
        let mut by_name: HashMap<String, Vec<Decl>> = HashMap::new();
        for decl in model.all() {
            by_name.entry(model.name(decl).to_string()).or_default().push(decl);
        }
        Resolver { model, by_name }
    }

    /// Resolves a target as a query does: a key or a bare name, then a
    /// property path. The project comes before the packages.
    pub fn resolve(&self, target: &str) -> Resolution {
        let (path, rest) = match target.rsplit_once('#') {
            Some((path, rest)) => (Some(path.trim_start_matches("./")), rest),
            None => (None, target),
        };
        let mut segments = rest.split('.');
        let name = segments.next().unwrap_or_default();
        let properties: Vec<&str> = segments.collect();
        let candidates: Vec<Decl> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|decl| match path {
                Some(path) => piton_query::path_matches(&self.model.module_key(self.model.module_path(*decl)), path),
                None => true,
            })
            .collect();
        if candidates.is_empty() {
            return Resolution::Missing(self.model.near_names(name, 3));
        }
        let (project, packages): (Vec<Decl>, Vec<Decl>) =
            candidates.iter().partition(|decl| self.model.source(**decl) == DeclSource::Project);
        let mut missing = Vec::new();
        for group in [project, packages] {
            let found: Vec<Decl> = group
                .into_iter()
                .filter(|decl| match self.property_path(*decl, &properties) {
                    Ok(()) => true,
                    Err(near) => {
                        if missing.is_empty() {
                            missing = near;
                        }
                        false
                    }
                })
                .collect();
            match found.as_slice() {
                [] => continue,
                [_] => return Resolution::Found,
                many => return Resolution::Ambiguous(many.iter().map(|decl| self.model.key(*decl)).collect()),
            }
        }
        Resolution::NoProperty(missing)
    }

    /// Follows a property path into a declaration. On a miss, the nearest
    /// names at the level where the path ends.
    fn property_path(&self, decl: Decl, properties: &[&str]) -> Result<(), Vec<String>> {
        let Some((first, rest)) = properties.split_first() else { return Ok(()) };
        let Decl::Anchor(anchor) = decl else { return Err(Vec::new()) };
        let def = self.model.compilation.store().anchor(anchor);
        let prefix = self.model.name(decl).to_string();
        let mut names: Vec<String> = def.slots.keys().cloned().collect();
        names.extend(def.properties.keys().filter(|key| !def.slots.contains_key(*key)).cloned());
        let Some(mut value) = def.properties.get(*first) else {
            if def.slots.contains_key(*first) && rest.is_empty() {
                return Ok(());
            }
            return Err(nearest(&prefix, first, &names));
        };
        let mut prefix = format!("{prefix}.{first}");
        for segment in rest {
            let keys = self.keys(value);
            match self.entry(value, segment) {
                Some(next) => value = next,
                None => return Err(nearest(&prefix, segment, &keys)),
            }
            prefix = format!("{prefix}.{segment}");
        }
        Ok(())
    }

    fn entry<'v>(&'v self, value: &'v Value, key: &str) -> Option<&'v Value> {
        match value {
            Value::Dict(map) => map.get(key),
            Value::Mixed(mixed) => mixed.items.iter().find_map(|item| match item {
                piton_core::MixedItem::Entry(name, value) if name == key => Some(value),
                _ => None,
            }),
            Value::Anchor(anchor) => self.model.compilation.store().anchor(*anchor).properties.get(key),
            Value::List(items) => items.iter().find_map(|item| self.entry(item, key)),
            _ => None,
        }
    }

    fn keys(&self, value: &Value) -> Vec<String> {
        match value {
            Value::Dict(map) => map.keys().cloned().collect(),
            Value::Mixed(mixed) => mixed
                .items
                .iter()
                .filter_map(|item| match item {
                    piton_core::MixedItem::Entry(name, _) => Some(name.clone()),
                    _ => None,
                })
                .collect(),
            Value::Anchor(anchor) => self.model.compilation.store().anchor(*anchor).properties.keys().cloned().collect(),
            Value::List(items) => items.iter().flat_map(|item| self.keys(item)).collect(),
            _ => Vec::new(),
        }
    }
}

/// The names that look most like `wanted`, each with its prefix. With no
/// close one, the first names in order.
fn nearest(prefix: &str, wanted: &str, names: &[String]) -> Vec<String> {
    let low = wanted.to_lowercase();
    let mut scored: Vec<(usize, &String)> = names
        .iter()
        .map(|name| {
            let other = name.to_lowercase();
            let score = if other.contains(&low) || low.contains(&other) { 0 } else { distance(&other, &low) };
            (score, name)
        })
        .collect();
    scored.sort_by_key(|(score, _)| *score);
    scored.into_iter().take(3).map(|(_, name)| format!("{prefix}.{name}")).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + cost);
        }
        previous = current;
    }
    previous[b.len()]
}

/// The landmarks of the code of a project, in file order.
pub fn find(root: &Path, source_root: &Path) -> Vec<Landmark> {
    let mut out = Vec::new();
    for file in code_files(root, source_root) {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let relative = piton_source::relative(root, &file);
        for (line, span, target) in scan(&file, &text) {
            out.push(Landmark { file: relative.clone(), line, target, span });
        }
    }
    out
}

/// The landmarks whose target names no declaration, or more than one.
// piton: Associations.landmarks
pub fn problems(model: &Model<'_>, landmarks: &[Landmark]) -> Vec<Problem> {
    let resolver = Resolver::new(model);
    let mut cache: HashMap<&str, Option<(String, Vec<String>)>> = HashMap::new();
    let mut out = Vec::new();
    for landmark in landmarks {
        let verdict = cache.entry(landmark.target.as_str()).or_insert_with(|| match resolver.resolve(&landmark.target) {
            Resolution::Found => None,
            Resolution::Missing(near) => Some((format!("landmark `{}` names no declaration", landmark.target), near)),
            Resolution::NoProperty(near) => Some((format!("landmark `{}` names no property", landmark.target), near)),
            Resolution::Ambiguous(keys) => {
                Some((format!("landmark `{}` names more than one declaration; write a key", landmark.target), keys))
            }
        });
        if let Some((message, near)) = verdict {
            out.push(Problem {
                file: landmark.file.clone(),
                line: landmark.line,
                target: landmark.target.clone(),
                message: message.clone(),
                near: near.clone(),
                span: landmark.span,
            });
        }
    }
    out
}

/// The count of landmarks and problems in each directory that has one.
pub fn directories(landmarks: &[Landmark], problems: &[Problem]) -> Vec<Directory> {
    let parent = |file: &str| file.rsplit_once('/').map_or(".", |(directory, _)| directory).to_string();
    let mut counts: BTreeMap<String, (std::collections::BTreeSet<String>, usize, usize)> = BTreeMap::new();
    for landmark in landmarks {
        let entry = counts.entry(parent(&landmark.file)).or_default();
        entry.0.insert(landmark.file.clone());
        entry.1 += 1;
    }
    for problem in problems {
        counts.entry(parent(&problem.file)).or_default().2 += 1;
    }
    counts
        .into_iter()
        .map(|(directory, (files, landmarks, problems))| Directory { directory, files: files.len(), landmarks, problems })
        .collect()
}

/// The problems as warnings, at the target of each landmark.
pub fn diagnostics(model: &Model<'_>, root: &Path, source_root: &Path) -> Vec<piton_core::Diagnostic> {
    let landmarks = find(root, source_root);
    problems(model, &landmarks)
        .into_iter()
        .map(|problem| {
            let diagnostic = piton_core::Diagnostic::warning("invalid-landmark", problem.message, root.join(&problem.file), problem.span);
            match problem.near.is_empty() {
                true => diagnostic,
                false => diagnostic.with_help(format!("nearest: {}", problem.near.join(", "))),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(file: &str, text: &str) -> Vec<(usize, String)> {
        scan(Path::new(file), text).into_iter().map(|(line, _, target)| (line, target)).collect()
    }

    #[test]
    fn comments_hold_landmarks_and_strings_do_not() {
        let text = "// piton: Board.cells\nfn a() {\n    let s = \"// piton: Refund\";\n    let r = r#\"\n// piton: Fake.x\n\"#;\n    //! piton: spec/a.pi#Real\n}\n/* note\n * piton: Block.inner\n */\nfn b<'a>(x: &'a str) -> char { '\"' } // piton: After\n";
        assert_eq!(
            targets("a.rs", text),
            [(1, "Board.cells".to_string()), (7, "spec/a.pi#Real".to_string()), (10, "Block.inner".to_string()), (12, "After".to_string())]
        );
    }

    #[test]
    fn scripts_and_python_have_their_own_strings() {
        let ts = "const t = `\n// piton: Template\n`;\nconst q = '// piton: Quote';\nconst r = /[\"']/;\n// piton: Real.one.\n";
        assert_eq!(targets("a.ts", ts), [(6, "Real.one".to_string())]);
        let py = "x = \"\"\"\n# piton: Doc\n\"\"\"\n# piton: Real\n";
        assert_eq!(targets("a.py", py), [(4, "Real".to_string())]);
        // Prose that only mentions the word is no landmark.
        assert!(targets("a.rs", "// The output is piton: done\n").is_empty());
    }
}
