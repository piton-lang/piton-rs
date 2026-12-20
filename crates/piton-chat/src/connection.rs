//! The connection between a declaration and the code that a report cites.
//!
//! piton: ImplementationLifecycle.grounding
//!
//! The harness cuts the cited files into regions: a symbol, or a line of a
//! file without symbols. A region connects with a declaration through a
//! landmark, an association, its name, a value or several terms. A
//! connection shows where to look. It does not prove the behaviour.

use std::collections::{BTreeMap, BTreeSet};

use piton_query::snapshot::SpecSnapshot;
use piton_source::index::{outline_of, Outline, Symbol};
use serde_json::Value;

use crate::ledger::short;

/// Words that code or prose of any project holds. They connect nothing.
const ORDINARY: &[&str] = &[
    // Words of programming languages and of ordinary program structure.
    "main", "func", "function", "self", "this", "super", "crate", "class", "struct", "enum", "impl", "trait", "type", "types", "const", "static", "public", "private", "return", "returns", "string", "str", "bool", "true", "false",
    "none", "null", "some", "option", "result", "error", "unwrap", "clone", "into", "from", "iter", "collect", "vec", "list", "item", "items", "value", "values", "data", "name", "names", "text", "file", "files", "test", "tests", "assert",
    "import", "export", "default", "module", "println", "print", "format", "write", "read", "else", "match", "while", "loop", "async", "await", "args", "input", "output", "run", "new", "get", "set", "app", "src", "lib", "mod", "use", "let", "pub", "fn", "def", "var",
    // Words of ordinary prose.
    "the", "and", "for", "are", "can", "not", "has", "its", "all", "any", "one", "two", "but", "may", "was", "who", "how", "why", "out", "off", "per", "too", "yet", "own", "via", "nor", "now", "top", "add", "end", "way", "day", "key", "old", "let", "yes",
    "that", "with", "when", "each", "every", "they", "them", "then", "than", "there", "their", "these", "those", "have", "has", "does", "must", "shall", "will", "would", "should", "could", "which", "where", "what", "while", "only", "also", "other",
    "another", "same", "more", "most", "less", "least", "such", "same", "over", "under", "before", "after", "between", "through", "without", "within", "about", "because", "still", "never", "always", "first", "last", "next", "user", "users", "description", "summary",
    "behaviour", "behavior", "feature", "features", "application", "program", "system", "software", "shows", "show", "uses", "make", "makes", "keep", "keeps", "thing", "things", "work", "works", "whole", "their", "both", "many", "much", "like", "just", "here", "very", "take", "takes", "give", "gives",
];

/// Ordinary words of code that a name can have for its subject, such as a
/// declaration Export. They count in the name of a symbol, not in its body.
const VERBS: &[&str] = &["import", "export", "print", "format", "write", "read", "list", "item", "items", "file", "files", "text", "error", "input", "output", "name", "names", "run", "user", "users", "key", "day", "end", "add"];

/// Words that start a statement and name nothing.
const KEYWORDS: &[&str] = &["import", "export", "default", "const", "let", "var", "pub", "static", "public", "private", "use", "from"];

/// The words of a text as a declaration and code share them. A name such as
/// `parseDate` gives two words.
fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut end = |word: &mut String| {
        if !word.is_empty() {
            out.push(std::mem::take(word).to_lowercase());
        }
    };
    for (i, c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            end(&mut word);
            continue;
        }
        let before = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1);
        let hump = c.is_uppercase() && before.is_some_and(|b| b.is_lowercase() || b.is_numeric() || b.is_uppercase() && next.is_some_and(|n| n.is_lowercase()));
        if hump {
            end(&mut word);
        }
        word.push(*c);
    }
    end(&mut word);
    out
}

/// True when two words are forms of one word, such as parse and parsing.
fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let shared = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let (short, long) = (a.chars().count().min(b.chars().count()), a.chars().count().max(b.chars().count()));
    // The forms differ only in a known ending.
    let ending = |w: &str| ["", "s", "es", "e", "ed", "er", "ers", "ing", "ings", "or", "y", "ies", "ion", "ions", "ation", "ter", "ting", "ted"].contains(&w.chars().skip(shared).collect::<String>().as_str());
    short >= 4 && shared >= 4.max(short.saturating_sub(3)) && long - shared <= 5 && ending(a) && ending(b)
}

fn holds(list: &BTreeSet<String>, word: &str) -> bool {
    list.contains(word) || list.iter().any(|w| alike(w, word))
}

fn ordinary(word: &str) -> bool {
    ORDINARY.contains(&word)
}

/// What the harness looks for of one declaration.
#[derive(Debug, Clone, Default)]
struct Profile {
    name: String,
    /// The distinctive words of the name.
    named: Vec<String>,
    /// All words of the name, for a symbol with the same name.
    whole: Vec<String>,
    /// The distinctive terms of its resolved text.
    terms: BTreeSet<String>,
    /// The scalar values, with the property that holds each.
    values: Vec<(String, String)>,
    /// The values that it shares with other declarations, such as one that
    /// it gets through a reference.
    shared: Vec<String>,
    /// The files and the symbols that it names as its implementation.
    associated: Vec<(String, Option<String>)>,
    /// The short names of the declarations that it refers to or extends.
    relations: BTreeSet<String>,
}

/// The profiles of the declarations of a piece of work.
#[derive(Debug, Clone, Default)]
pub struct Profiles {
    of: BTreeMap<String, Profile>,
}

/// A resolved text without the quotes that the specification writes.
pub fn bare(text: &str) -> &str {
    text.trim().trim_matches(|c| matches!(c, '"' | '`')).trim()
}

fn scalars(property: &str, value: &Value, out: &mut Vec<(String, String)>) {
    match value {
        Value::String(s) if !bare(s).is_empty() => out.push((property.into(), bare(s).to_string())),
        Value::Number(n) => out.push((property.into(), n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e15).map(|f| format!("{}", f as i64)).unwrap_or_else(|| n.to_string()))),
        Value::Bool(b) => out.push((property.into(), b.to_string())),
        Value::Array(items) => items.iter().for_each(|i| scalars(property, i, out)),
        Value::Object(map) => map.iter().for_each(|(k, v)| scalars(k, v, out)),
        _ => {}
    }
}

impl Profiles {
    /// The profiles of some keys. A word that many declarations share is
    /// not distinctive, so the whole specification counts.
    pub fn of(keys: &[String], snapshot: &SpecSnapshot) -> Profiles {
        let all: BTreeSet<&String> = snapshot.declarations.keys().chain(keys).collect();
        let count = all.len();
        let mut named: BTreeMap<String, usize> = BTreeMap::new();
        let mut termed: BTreeMap<String, usize> = BTreeMap::new();
        let mut valued: BTreeMap<String, usize> = BTreeMap::new();
        let mut read: BTreeMap<String, (Vec<(String, String)>, Vec<(String, String)>, BTreeSet<String>)> = BTreeMap::new();
        for key in &all {
            for word in words(short(key)).into_iter().collect::<BTreeSet<_>>() {
                *named.entry(word).or_default() += 1;
            }
            let mut values = Vec::new();
            if let Some(d) = snapshot.declarations.get(*key) {
                d.resolved.iter().for_each(|(k, v)| scalars(k, v, &mut values));
            }
            let mut terms: BTreeSet<String> = values.iter().filter(|(p, _)| !is_association(p)).flat_map(|(p, v)| words(p).into_iter().chain(words(v))).collect();
            terms.retain(|w| w.chars().count() >= 3 && !ordinary(w) && !w.chars().all(char::is_numeric));
            terms.iter().for_each(|w| *termed.entry(w.clone()).or_default() += 1);
            // A value counts where a declaration writes it, not where others
            // get it through a reference.
            let written = snapshot.declarations.get(*key).map(|d| d.declared.to_string().to_lowercase()).unwrap_or_default();
            let writes = |v: &str| written.len() <= 2 || written.contains(Value::from(v).to_string().trim_matches('"'));
            values.iter().map(|(_, v)| v.to_lowercase()).filter(|v| writes(v)).collect::<BTreeSet<_>>().into_iter().for_each(|v| *valued.entry(v).or_default() += 1);
            let (values, got): (Vec<_>, Vec<_>) = values.into_iter().partition(|(p, v)| is_association(p) || writes(&v.to_lowercase()));
            read.insert((*key).clone(), (values, got, terms));
        }
        // With few declarations a shared word is still a sign. With many,
        // a word of a quarter of them is none.
        let rare = |n: usize| n <= 2.max(count / 4);
        let of = keys
            .iter()
            .map(|key| {
                let (values, got, terms) = read.remove(key).unwrap_or_default();
                let whole = words(short(key));
                let names: BTreeSet<&str> = whole.iter().map(String::as_str).collect();
                let usual = |w: &&str| ordinary(w) && !VERBS.contains(w);
                // A word that names share, such as the Task of TaskTitle and
                // TaskUndo, tells neither. Without another word it must do.
                let mut distinctive: Vec<String> = names.iter().filter(|w| !usual(w) && named.get(**w).copied().unwrap_or(0) <= 1.max(count / 4)).map(|w| w.to_string()).collect();
                if distinctive.is_empty() {
                    distinctive = names.iter().filter(|w| !usual(w)).map(|w| w.to_string()).collect();
                }
                let associated = values
                    .iter()
                    .filter(|(p, _)| is_association(p))
                    .flat_map(|(_, v)| v.split_whitespace())
                    .filter(|v| piton_dev::associations::looks_like_path(v))
                    .map(|v| match v.split_once('#') {
                        Some((path, symbol)) => (path.trim_start_matches("./").to_string(), Some(symbol.to_string())),
                        None => (v.trim_start_matches("./").to_string(), None),
                    })
                    .collect();
                let relations = snapshot.declarations.get(key).map(|d| d.relations.iter().map(|r| r.rsplit(' ').next().unwrap_or(r)).chain(d.bases.iter().map(String::as_str)).map(|t| short(t).split('.').next().unwrap_or("").to_string()).collect()).unwrap_or_default();
                let (own, common): (Vec<_>, Vec<_>) = values.into_iter().filter(|(p, _)| !is_association(p)).partition(|(_, v)| valued.get(&v.to_lowercase()).is_none_or(|n| rare(*n)));
                let profile = Profile {
                    name: short(key).to_string(),
                    named: distinctive,
                    whole,
                    terms: terms.into_iter().filter(|w| rare(termed.get(w).copied().unwrap_or(0))).collect(),
                    values: own,
                    shared: common.into_iter().chain(got).map(|(_, v)| v).filter(|v| telling(v)).collect(),
                    associated,
                    relations,
                };
                (key.clone(), profile)
            })
            .collect();
        Profiles { of }
    }

    /// True when one declaration refers to the other, also through others.
    fn related(&self, a: &str, b: &str) -> bool {
        self.uses(a).contains(b) || self.uses(b).contains(a)
    }

    /// The declarations that a declaration refers to, also through others.
    pub fn uses(&self, key: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut queue = vec![key.to_string()];
        while let Some(next) = queue.pop() {
            let Some(profile) = self.of.get(&next) else { continue };
            for (other, p) in &self.of {
                if other != key && profile.relations.contains(&p.name) && out.insert(other.clone()) {
                    queue.push(other.clone());
                }
            }
        }
        out
    }
}

fn is_association(property: &str) -> bool {
    piton_dev::associations::PROPERTIES.iter().any(|(name, _)| *name == property)
}

/// One part of a cited file.
#[derive(Debug, Clone)]
pub struct Region {
    pub path: String,
    /// The symbol, or None for a line of a file.
    pub symbol: Option<String>,
    pub is_test: bool,
    /// The text of the region, with the comments directly above a symbol.
    text: String,
    /// The words of the symbol, or of the key and the section of a line.
    title: BTreeSet<String>,
    /// All words of the code, without its comments.
    body: BTreeSet<String>,
}

impl Region {
    pub fn describe(&self) -> String {
        match &self.symbol {
            Some(symbol) => format!("{} `{symbol}`", self.path),
            None => self.path.clone(),
        }
    }
}

fn comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "#", "/*", "*", "--", ";;", "<!--", "\"\"\""].iter().any(|m| line.starts_with(m)) && !line.starts_with("#[") && !line.starts_with("#include") && !line.starts_with("#define")
}

/// The code of a text without its whole comment lines and the comments at
/// the end of a line.
fn code(text: &str) -> String {
    text.lines().filter(|l| !comment(l)).map(|l| l.split(" // ").next().unwrap_or(l)).collect::<Vec<_>>().join("\n")
}

/// The lines of a symbol with the comments directly above it.
fn symbol_lines<'a>(lines: &'a [&'a str], symbol: &Symbol) -> &'a [&'a str] {
    let mut first = symbol.line.saturating_sub(1).min(lines.len());
    while first > 0 && (comment(lines[first - 1]) || lines[first - 1].trim_start().starts_with("#[") || lines[first - 1].trim_start().starts_with('@')) {
        first -= 1;
    }
    &lines[first..symbol.end_line.min(lines.len()).max(first)]
}

/// The symbols of a text. The file itself is no symbol.
fn outline(path: &str, text: &str) -> Outline {
    let mut outline = outline_of(path, text);
    outline.symbols.retain(|s| s.kind != "file");
    outline
}

fn region_of(path: &str, lines: &[&str], symbols: &[Symbol], symbol: &Symbol) -> Region {
    // The members of a container are places of their own.
    let member = |at: usize| symbols.iter().any(|s| s.line <= at && at <= s.end_line && (s.line, s.end_line) != (symbol.line, symbol.end_line) && symbol.line <= s.line && s.end_line <= symbol.end_line);
    let own = symbol_lines(lines, symbol);
    let first = symbol.end_line.min(lines.len()) + 1 - own.len();
    let text = own.iter().enumerate().filter(|(i, _)| !member(first + i)).map(|(_, l)| *l).collect::<Vec<_>>().join("\n");
    let body = words(&code(&text)).into_iter().collect();
    Region { path: path.into(), symbol: Some(symbol.qualified()), is_test: symbol.is_test || is_test(path), title: words(&symbol.qualified()).into_iter().collect(), body, text }
}

/// True for a file that holds tests and no implementation.
pub fn is_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.split('/').rev().skip(1).any(|d| matches!(d, "test" | "tests" | "__tests__" | "spec" | "specs")) || name.starts_with("test_") || ["_test.", ".test.", ".spec.", "_spec."].iter().any(|m| name.contains(m))
}

/// The key and the section of a line of a configuration or a document.
fn line_region(path: &str, lines: &[&str], at: usize) -> Region {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let line = lines[at];
    // The section is the nearest header above, or the nearest line with less
    // indentation.
    let section = lines[..at]
        .iter()
        .rev()
        .find(|l| {
            let t = l.trim();
            !t.is_empty() && (t.starts_with('[') && t.ends_with(']') || t.starts_with('#') && path.ends_with(".md") || indent(l) < indent(line))
        })
        .copied()
        .unwrap_or("");
    let key = line.split([':', '=', '{']).next().unwrap_or(line);
    let key = if key.len() == line.len() && !path.ends_with(".md") { "" } else { key };
    let above: Vec<&str> = lines[..at].iter().rev().take_while(|l| comment(l)).copied().collect();
    let text = format!("{}\n{section}\n{line}", above.join("\n"));
    Region { path: path.into(), symbol: None, is_test: is_test(path), title: words(&format!("{section} {key}")).into_iter().filter(|w| !KEYWORDS.contains(&w.as_str())).collect(), body: words(&format!("{section} {line}")).into_iter().collect(), text }
}

/// The smallest symbol around a line, or the top-level one for a container
/// that holds only this one.
fn around<'a>(symbols: &'a [Symbol], line: usize) -> Option<&'a Symbol> {
    symbols.iter().filter(|s| s.line <= line && line <= s.end_line).min_by_key(|s| s.end_line - s.line)
}

/// The regions of a changed file. With the earlier text only the parts that
/// differ from it count, and also the symbols that are gone.
// piton: ImplementationLifecycle.grounding
pub fn changed_regions(path: &str, before: Option<&Option<String>>, after: Option<&str>) -> Vec<Region> {
    let old = before.and_then(|b| b.as_deref()).unwrap_or("");
    let new = after.unwrap_or("");
    let (old_lines, new_lines): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let (old_outline, new_outline) = (outline(path, old), outline(path, new));
    let known = before.is_some();
    let text_of = |lines: &[&str], s: &Symbol| symbol_lines(lines, s).join("\n");
    let earlier: BTreeMap<String, String> = old_outline.symbols.iter().map(|s| (s.qualified(), text_of(&old_lines, s))).collect();
    let mut out: Vec<Region> = new_outline.symbols.iter().filter(|s| !known || earlier.get(&s.qualified()) != Some(&text_of(&new_lines, s))).map(|s| region_of(path, &new_lines, &new_outline.symbols, s)).collect();
    // A container that changed only inside its members is no place of its own.
    let parents: BTreeSet<String> = new_outline.symbols.iter().filter_map(|s| s.parent.clone()).collect();
    if known {
        out.retain(|r| r.symbol.as_ref().is_none_or(|s| !parents.contains(s) || !earlier.contains_key(s)));
    }
    let names: BTreeSet<String> = new_outline.symbols.iter().map(Symbol::qualified).collect();
    out.extend(old_outline.symbols.iter().filter(|s| !names.contains(&s.qualified())).map(|s| region_of(path, &old_lines, &old_outline.symbols, s)));
    // The lines outside each symbol.
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    old_lines.iter().for_each(|l| *left.entry(l.trim()).or_default() += 1);
    for (at, line) in new_lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(count) = left.get_mut(line.trim()).filter(|n| **n > 0 && known) {
            *count -= 1;
            continue;
        }
        if around(&new_outline.symbols, at + 1).is_none() && (!comment(line) || line.contains("piton:")) {
            out.push(line_region(path, &new_lines, at));
        }
    }
    out
}

/// The region of a text in a file, or of a symbol with that name.
pub fn cited_regions(path: &str, text: &str, cited: &str) -> Vec<Region> {
    let lines: Vec<&str> = text.lines().collect();
    let outline = outline(path, text);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (at, _) in text.match_indices(cited) {
        // The cited text can start with line ends.
        let at = at + cited.len() - cited.trim_start().len();
        let line = text[..at].matches('\n').count();
        // A comment above a symbol belongs to the symbol.
        let holder = around(&outline.symbols, line + 1).or_else(|| {
            let next = (line..lines.len()).find(|i| !comment(lines[*i]) && !lines[*i].trim_start().starts_with("#["))?;
            comment(lines[line]).then(|| outline.symbols.iter().find(|s| s.line == next + 1)).flatten()
        });
        match holder {
            Some(s) if seen.insert(s.line) => {
                let mut region = region_of(path, &lines, &outline.symbols, s);
                // A large symbol is no place. The lines near the text are.
                if s.end_line - s.line > LARGE {
                    let near = &lines[line.saturating_sub(NEAR)..(line + NEAR).min(lines.len())];
                    region.text = near.join("\n");
                    region.body = words(&code(&region.text)).into_iter().collect();
                }
                out.push(region);
            }
            Some(_) => {}
            None => {
                if line < lines.len() && seen.insert(line + 1) {
                    out.push(line_region(path, &lines, line));
                }
            }
        }
        if out.len() >= 12 {
            break;
        }
    }
    out
}

/// The regions of a symbol that the report names.
pub fn symbol_regions(path: &str, text: &str, name: &str) -> Vec<Region> {
    let lines: Vec<&str> = text.lines().collect();
    let outline = outline(path, text);
    outline.find(name.trim().trim_end_matches("()")).into_iter().map(|s| region_of(path, &lines, &outline.symbols, s)).collect()
}

/// The size of a symbol that is a place by itself, and the lines around a
/// cited text in a larger one.
const LARGE: usize = 120;
const NEAR: usize = 20;

/// True when a text has a value that is no part of a longer word.
pub fn holds_value(text: &str, value: &str) -> bool {
    let (text, value) = (text.to_lowercase(), value.to_lowercase());
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    !value.is_empty()
        && text.match_indices(&value).any(|(at, _)| {
            let starts = word(value.chars().next()) && word(text[..at].chars().next_back());
            let ends = word(value.chars().next_back()) && word(text[at + value.len()..].chars().next());
            !starts && !ends
        })
}

/// A value that says by itself which property it is, such as a sentence or
/// an exact colour. A number, a plain word and a flag do not.
fn telling(value: &str) -> bool {
    let letters = value.chars().filter(|c| c.is_alphabetic()).count();
    let parts = words(value).into_iter().filter(|w| !ordinary(w)).count();
    let code = value.starts_with('#') && value.len() >= 4 || value.contains("://");
    code || value.len() <= 160 && parts >= 2 && letters >= 8
}

impl Profile {
    /// The landmarks of the region name the declaration.
    fn landmark(&self, region: &Region) -> bool {
        region.text.lines().filter(|l| l.contains("piton:")).any(|line| {
            let names = line.split_once("piton:").map(|(_, rest)| rest).unwrap_or("");
            names.split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '#' | '/' | '-'))).any(|n| n.rsplit('#').next().unwrap_or(n).split('.').next() == Some(self.name.as_str()))
        })
    }

    fn terms_in(&self, region: &Region) -> Vec<String> {
        self.terms.iter().filter(|t| holds(&region.body, t)).cloned().collect()
    }

    /// The connection of the declaration with a region, in words.
    // piton: ImplementationLifecycle.grounding
    fn connects(&self, region: &Region) -> Option<String> {
        if self.landmark(region) {
            return Some("a landmark".into());
        }
        let same = |symbol: &str| region.symbol.as_deref().is_some_and(|s| s == symbol.replace('.', "::") || s.rsplit("::").next() == Some(symbol));
        if self.associated.iter().any(|(path, symbol)| *path == region.path && symbol.as_deref().is_none_or(same)) {
            return Some("its association".into());
        }
        // The path can give a part of the name, such as title.rs.
        let path: BTreeSet<String> = words(region.path.rsplit_once('.').map(|(p, _)| p).unwrap_or(&region.path)).into_iter().collect();
        let hit = |w: &String| holds(&region.title, w) || holds(&path, w);
        let found = self.named.iter().filter(|w| hit(w)).count();
        let needed = if self.named.len() >= 3 { self.named.len() - 1 } else { self.named.len() };
        if !self.named.is_empty() && found >= needed {
            return Some("its name".into());
        }
        let symbol: Vec<String> = region.symbol.as_deref().map(|s| words(s.rsplit("::").next().unwrap_or(s))).unwrap_or_default();
        if !symbol.is_empty() && symbol == self.whole && !self.whole.iter().all(|w| ordinary(w)) {
            return Some("its name".into());
        }
        for (property, value) in &self.values {
            if !holds_value(&code(&region.text), value) {
                continue;
            }
            let beside = words(property).iter().chain(&self.named).any(|w| w.chars().count() >= 2 && (!ordinary(w) || words(property).contains(w)) && region.text.lines().any(|l| holds_value(l, value) && holds(&words(&l.to_string()).into_iter().collect(), w)));
            if telling(value) || beside && !ordinary(property) {
                return Some(format!("the value of {property}"));
            }
        }
        let terms = self.terms_in(region);
        let lines = region.text.lines().count();
        let needed = if lines > LARGE { 6 } else if lines > 2 * NEAR { 4 } else { 3 };
        (terms.len() >= needed).then(|| format!("the terms {}", terms.join(", ")))
    }

    /// A weaker connection, for a member of a group whose mechanism serves
    /// another member.
    fn leans(&self, region: &Region, server: &Profile, related: bool) -> Option<String> {
        // The words of the name of the other member show only that member.
        let terms: Vec<String> = self.terms_in(region).into_iter().filter(|t| !server.named.iter().any(|w| alike(w, t))).collect();
        let more = self.named.len() >= 2 || terms.iter().any(|t| !self.named.iter().any(|w| alike(w, t)));
        if !self.named.is_empty() && more && self.named.iter().all(|w| !ordinary(w) && holds(&region.body, w)) {
            return Some("the words of its name".into());
        }
        let part = self.named.iter().filter(|w| holds(&region.title, w)).count();
        if part * 2 >= self.named.len().max(1) && part > 0 {
            return Some("a part of its name".into());
        }
        if related && self.shared.iter().any(|v| holds_value(&code(&region.text), v)) {
            return Some("a value that it gets from there".into());
        }
        (terms.len() >= 2 || related && !terms.is_empty()).then(|| format!("the terms {}", terms.join(", ")))
    }
}

/// The connection of one declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub place: String,
    pub by: String,
}

/// The connections of the declarations of one claim with the regions that it
/// cites. One mechanism can serve a group.
// piton: ImplementationLifecycle.grounding
pub fn connect(profiles: &Profiles, keys: &[String], regions: &[Region]) -> BTreeMap<String, Found> {
    let mut out: BTreeMap<String, Found> = BTreeMap::new();
    let mut serving: Vec<(usize, &String)> = Vec::new();
    for key in keys {
        let Some(profile) = profiles.of.get(key) else { continue };
        for (index, region) in regions.iter().enumerate() {
            if let Some(by) = profile.connects(region) {
                serving.push((index, key));
                out.entry(key.clone()).or_insert_with(|| Found { place: region.describe(), by });
            }
        }
    }
    for key in keys {
        if out.contains_key(key) {
            continue;
        }
        let Some(profile) = profiles.of.get(key) else { continue };
        let leaned = serving.iter().find_map(|(index, server)| {
            let region = &regions[*index];
            // A container of many symbols is no one mechanism.
            let related = profiles.related(key, server);
            ((region.symbol.is_some() || related) && region.text.lines().count() <= LARGE).then(|| profiles.of.get(*server).and_then(|s| profile.leans(region, s, related))).flatten().map(|by| Found { place: region.describe(), by: format!("{by}, in the mechanism of {}", short(server)) })
        });
        if let Some(found) = leaned {
            out.insert(key.clone(), found);
        }
    }
    out
}

/// True when a text has the distinctive words of the name of a declaration.
pub fn names(profiles: &Profiles, key: &str, text: &str) -> bool {
    let text: BTreeSet<String> = words(text).into_iter().collect();
    profiles.of.get(key).is_some_and(|p| if p.named.is_empty() { p.whole.iter().all(|w| holds(&text, w)) } else { p.named.iter().any(|w| holds(&text, w)) })
}

/// What is missing, for a declaration without a connection.
pub fn missing(key: &str, regions: &[Region], places: &[String]) -> String {
    let mut looked: Vec<String> = regions.iter().map(Region::describe).collect();
    looked.dedup();
    let more = looked.len().saturating_sub(4);
    looked.truncate(4);
    let looked = match (looked.is_empty(), more) {
        (true, _) => places.join(", "),
        (false, 0) => looked.join(", "),
        (false, n) => format!("{} and {n} more", looked.join(", ")),
    };
    format!("no connection between {} and {looked}: no landmark, association, name, value or group of terms of it is there. Cite the exact symbol or property that carries it, or state it open", short(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_their_forms() {
        assert_eq!(words("parseDate_v2 HTTPServer"), ["parse", "date", "v2", "http", "server"]);
        assert!(alike("parsing", "parse") && alike("formatter", "formatting") && alike("title", "titles") && alike("retry", "retries"));
        assert!(!alike("date", "data") && !alike("main", "maintain") && !alike("port", "portal") && !alike("tag", "tagged"));
    }

    #[test]
    fn only_the_changed_part_of_a_file_is_a_place() {
        let old = "fn title() { 1 }\nfn tags() { 1 }\n";
        let new = "fn title() { 2 }\nfn tags() { 1 }\nconst LIMIT: u8 = 3;\n";
        let names: Vec<_> = changed_regions("src/a.rs", Some(&Some(old.into())), Some(new)).into_iter().filter_map(|r| r.symbol).collect();
        assert!(names.contains(&"title".into()) && !names.contains(&"tags".into()), "{names:?}");
        let gone = changed_regions("src/a.rs", Some(&Some(old.into())), Some("fn title() { 1 }\n"));
        assert!(gone.iter().any(|r| r.symbol.as_deref() == Some("tags")), "a removed symbol is a place");
        assert!(changed_regions("src/a.rs", None, Some(new)).len() >= 2, "without the earlier text the whole file counts");
    }
}
