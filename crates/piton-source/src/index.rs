//! A syntax-aware index of source symbols.
//!
//! tree-sitter parses each file of a language with a grammar. Some grammars
//! are in the program, and `grammars` adds more. The tags queries find the
//! definitions and the calls. Other languages use a line scan of declaration keywords and
//! braces, which came from Siv. Each outline says which method made it.
//!
//! The index is lazy. It parses a file the first time a caller asks for
//! it. It parses the file again only when its size or its modification
//! time changes. A search for a name parses only the files whose text holds that
//! name.
//!
//! Limits: calls resolve by name only. Dynamic dispatch, macros, generated
//! code and two functions with one name are not told apart. Callers and
//! callees are hints, not facts.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use serde::Serialize;
use tree_sitter::{Language, Parser, Query, QueryCursor, StreamingIterator};

use crate::search::Search;
use crate::walk::Walk;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    /// A component file. Its scripts parse as TypeScript.
    Svelte,
    Vue,
    /// A grammar that the user added. See [`crate::grammars`].
    Added(&'static str),
    /// A file without a tree-sitter grammar here.
    Other,
}

impl Serialize for Lang {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl Lang {
    pub fn of(path: &Path) -> Lang {
        match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "rs" => Lang::Rust,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Lang::JavaScript,
            "py" | "pyi" => Lang::Python,
            "go" => Lang::Go,
            "svelte" => Lang::Svelte,
            "vue" => Lang::Vue,
            other => crate::grammars::for_extension(other).map(Lang::Added).unwrap_or(Lang::Other),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::TypeScript => "typescript",
            Lang::Tsx => "tsx",
            Lang::JavaScript => "javascript",
            Lang::Python => "python",
            Lang::Go => "go",
            Lang::Svelte => "svelte",
            Lang::Vue => "vue",
            Lang::Added(name) => name,
            Lang::Other => "other",
        }
    }

    /// True for a file that is one component with markup and scripts.
    pub fn is_component(self) -> bool {
        matches!(self, Lang::Svelte | Lang::Vue)
    }

    /// The tree-sitter language, when there is one.
    pub fn grammar(self) -> Option<Language> {
        Some(match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::TypeScript | Lang::Svelte | Lang::Vue => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::Added(name) => crate::grammars::load(name)?.language.clone(),
            Lang::Other => return None,
        })
    }

    fn tags(self) -> String {
        const RUST: &str = "
(impl_item type: (_) @name) @definition.impl
(const_item name: (identifier) @name) @definition.constant
(static_item name: (identifier) @name) @definition.constant
";
        const SCRIPT: &str = "
(type_alias_declaration name: (type_identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.type
";
        const TESTS: &str = "
(call_expression
  function: (identifier) @callee
  arguments: (arguments . (string (string_fragment) @name))
  (#match? @callee \"^(describe|it|test)$\")) @definition.test
";
        match self {
            Lang::Rust => format!("{}\n{RUST}", tree_sitter_rust::TAGS_QUERY),
            Lang::TypeScript | Lang::Tsx | Lang::Svelte | Lang::Vue => format!(
                "{}\n{}\n{SCRIPT}\n{TESTS}",
                tree_sitter_javascript::TAGS_QUERY,
                tree_sitter_typescript::TAGS_QUERY
            ),
            Lang::JavaScript => format!("{}\n{TESTS}", tree_sitter_javascript::TAGS_QUERY),
            Lang::Python => tree_sitter_python::TAGS_QUERY.to_string(),
            Lang::Go => tree_sitter_go::TAGS_QUERY.to_string(),
            Lang::Added(_) | Lang::Other => String::new(),
        }
    }

    fn query(self) -> Option<&'static Query> {
        if let Lang::Added(name) = self {
            return crate::grammars::load(name)?.query.as_ref();
        }
        static QUERIES: OnceLock<Mutex<HashMap<Lang, Option<&'static Query>>>> = OnceLock::new();
        let mut cache = QUERIES.get_or_init(Default::default).lock().ok()?;
        *cache.entry(self).or_insert_with(|| {
            let language = self.grammar()?;
            let query = Query::new(&language, &self.tags()).ok()?;
            Some(&*Box::leak(Box::new(query)))
        })
    }
}

/// The syntax tree of a text.
fn tree(language: Lang, text: &str) -> Option<tree_sitter::Tree> {
    if let Lang::Added(name) = language {
        return crate::grammars::parse(name, text);
    }
    let mut parser = Parser::new();
    parser.set_language(&language.grammar()?).ok()?;
    parser.parse(text, None)
}

/// One definition in a file.
#[derive(Debug, Clone, Serialize)]
pub struct Symbol {
    pub name: String,
    /// `function`, `method`, `class`, `struct`, `enum`, `union`,
    /// `interface`, `type`, `module`, `impl`, `constant`, `macro`, `test`,
    /// `component` or `file`.
    pub kind: String,
    /// The first line, 1-based.
    pub line: usize,
    /// The last line, inclusive.
    pub end_line: usize,
    /// The nearest definition that holds this one, such as a class or an
    /// `impl` block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The first line of the definition, trimmed.
    pub signature: String,
    pub is_test: bool,
}

impl Symbol {
    /// `Parent::name`, or `name`.
    pub fn qualified(&self) -> String {
        match &self.parent {
            Some(parent) => format!("{parent}::{}", self.name),
            None => self.name.clone(),
        }
    }
}

/// The index of one file.
#[derive(Debug, Clone, Serialize)]
pub struct Outline {
    pub file: String,
    pub language: Lang,
    /// True when a parser made the outline, false for the line scan.
    pub syntax_aware: bool,
    pub lines: usize,
    pub symbols: Vec<Symbol>,
    /// The import lines of the file.
    pub imports: Vec<String>,
    /// The calls in the file: line and called name.
    #[serde(skip)]
    pub calls: Vec<(usize, String)>,
    pub revision: String,
}

impl Outline {
    /// The innermost symbol that holds a line.
    pub fn enclosing(&self, line: usize) -> Option<&Symbol> {
        self.symbols
            .iter()
            .filter(|symbol| symbol.line <= line && line <= symbol.end_line && symbol.kind != "file")
            .min_by_key(|symbol| symbol.end_line - symbol.line)
    }

    pub fn find(&self, name: &str) -> Vec<&Symbol> {
        let (parent, last) = match name.rsplit_once("::").or_else(|| name.rsplit_once('.')) {
            Some((parent, last)) => (Some(parent), last),
            None => (None, name),
        };
        self.symbols
            .iter()
            .filter(|symbol| symbol.name == last)
            .filter(|symbol| match parent {
                Some(parent) => symbol.parent.as_deref().is_some_and(|p| p == parent || p.ends_with(parent)),
                None => true,
            })
            .collect()
    }
}

/// One use of a name.
#[derive(Debug, Clone, Serialize)]
pub struct Reference {
    pub file: String,
    pub line: usize,
    pub text: String,
    /// `call` when a parser found a call, else `mention`.
    pub kind: &'static str,
    /// The symbol that holds the use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

/// The index of a source tree. It is safe to share between threads.
pub struct Index {
    pub root: PathBuf,
    files: Mutex<HashMap<PathBuf, (u64, Option<SystemTime>, Arc<Outline>)>>,
}

/// The size limit for a file to parse.
const LARGEST: u64 = 1_500_000;

impl Index {
    pub fn new(root: &Path) -> Index {
        Index { root: root.to_path_buf(), files: Mutex::new(HashMap::new()) }
    }

    fn absolute(&self, file: &Path) -> PathBuf {
        if file.is_absolute() {
            file.to_path_buf()
        } else {
            self.root.join(file)
        }
    }

    /// The outline of one file. The index keeps it until the file changes.
    pub fn outline(&self, file: &Path) -> Result<Arc<Outline>, String> {
        let path = self.absolute(file);
        let meta = std::fs::metadata(&path).map_err(|error| format!("{}: {error}", file.display()))?;
        if !meta.is_file() {
            return Err(format!("{} is not a file", file.display()));
        }
        let modified = meta.modified().ok();
        if let Some((len, time, outline)) = self.files.lock().unwrap().get(&path) {
            if *len == meta.len() && *time == modified {
                return Ok(outline.clone());
            }
        }
        if meta.len() > LARGEST {
            return Err(format!("{} is larger than {} bytes; read ranges of it instead", file.display(), LARGEST));
        }
        let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
        if crate::is_binary(&bytes) {
            return Err(format!("{} is a binary file", file.display()));
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        let outline = Arc::new(outline_of(&crate::relative(&self.root, &path), &text));
        self.files.lock().unwrap().insert(path, (meta.len(), modified, outline.clone()));
        Ok(outline)
    }

    /// Forgets the outlines of files that changed. A later call parses them
    /// again. Callers can use this after an edit; the size and time check
    /// also finds most changes.
    pub fn forget(&self, file: &Path) {
        self.files.lock().unwrap().remove(&self.absolute(file));
    }

    /// The files below `scope` whose text holds `word`, in path order.
    fn files_with(&self, word: &str, scope: Option<&Path>, limit: usize) -> Vec<PathBuf> {
        let root = scope.map(|scope| self.absolute(scope)).unwrap_or_else(|| self.root.clone());
        let mut search = Search::literal(word);
        search.case_sensitive = true;
        search.max_matches = 5000;
        search.max_per_file = 1;
        let mut files: Vec<PathBuf> = search
            .run(&root, &self.root)
            .map(|found| found.matches.into_iter().map(|m| self.root.join(m.file)).collect())
            .unwrap_or_default();
        files.dedup();
        files.truncate(limit);
        files
    }

    /// The definitions of a name, `Parent::name` or `Parent.name`, below
    /// `scope`.
    pub fn find(&self, name: &str, scope: Option<&Path>, limit: usize) -> Vec<(Arc<Outline>, Symbol)> {
        let last = name.rsplit(|c| c == ':' || c == '.').next().unwrap_or(name);
        let mut out = Vec::new();
        for file in self.files_with(last, scope, 400) {
            let Ok(outline) = self.outline(&file) else { continue };
            for symbol in outline.find(name) {
                out.push((outline.clone(), symbol.clone()));
            }
            if out.len() >= limit {
                break;
            }
        }
        out.truncate(limit);
        out
    }

    /// The source of a symbol in a file, with line numbers.
    pub fn symbol_source(&self, file: &Path, name: &str) -> Result<(Symbol, String), String> {
        let outline = self.outline(file)?;
        let found = outline.find(name);
        let symbol = match found.as_slice() {
            [] => {
                let names: Vec<String> = outline.symbols.iter().take(40).map(Symbol::qualified).collect();
                return Err(format!("{} has no symbol `{name}`; it has: {}", file.display(), names.join(", ")));
            }
            [one] => (*one).clone(),
            many => {
                // A container and a member with one name: the larger one.
                (*many.iter().max_by_key(|s| s.end_line - s.line).unwrap()).clone()
            }
        };
        let text = std::fs::read_to_string(self.absolute(file)).map_err(|error| error.to_string())?;
        Ok((symbol.clone(), numbered(&text, symbol.line, symbol.end_line)))
    }

    /// The uses of a name below `scope`: calls that a parser found, and
    /// other whole-word mentions. Definitions are not uses.
    pub fn references(&self, name: &str, scope: Option<&Path>, limit: usize) -> (Vec<Reference>, bool) {
        let last = name.rsplit(|c| c == ':' || c == '.').next().unwrap_or(name);
        let Ok(word) = regex::Regex::new(&format!(r"\b{}\b", regex::escape(last))) else {
            return (Vec::new(), false);
        };
        let mut out = Vec::new();
        let mut truncated = false;
        for file in self.files_with(last, scope, 2000) {
            let outline = self.outline(&file).ok();
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            for (index, line) in text.lines().enumerate() {
                let number = index + 1;
                if !word.is_match(line) {
                    continue;
                }
                let defines = outline
                    .as_ref()
                    .is_some_and(|o| o.symbols.iter().any(|s| s.line == number && s.name == last));
                if defines {
                    continue;
                }
                if out.len() >= limit {
                    truncated = true;
                    break;
                }
                let call = outline.as_ref().is_some_and(|o| o.calls.iter().any(|(l, n)| *l == number && n == last));
                out.push(Reference {
                    file: crate::relative(&self.root, &file),
                    line: number,
                    text: crate::search::clip(line.trim()),
                    kind: if call { "call" } else { "mention" },
                    within: outline.as_ref().and_then(|o| o.enclosing(number)).map(Symbol::qualified),
                });
            }
            if truncated {
                break;
            }
        }
        (out, truncated)
    }

    /// The names that a symbol calls, in order of first call. Names only:
    /// the index does not resolve them.
    pub fn callees(&self, file: &Path, name: &str) -> Result<Vec<String>, String> {
        let outline = self.outline(file)?;
        let symbol = outline
            .find(name)
            .into_iter()
            .max_by_key(|s| s.end_line - s.line)
            .cloned()
            .ok_or_else(|| format!("{} has no symbol `{name}`", file.display()))?;
        let mut out: Vec<String> = Vec::new();
        for (line, callee) in &outline.calls {
            if *line >= symbol.line && *line <= symbol.end_line && !out.contains(callee) {
                out.push(callee.clone());
            }
        }
        Ok(out)
    }

    /// The symbols that call a name, as `file: Parent::symbol`.
    pub fn callers(&self, name: &str, scope: Option<&Path>, limit: usize) -> Vec<Reference> {
        let (references, _) = self.references(name, scope, limit * 4);
        let mut out: Vec<Reference> = Vec::new();
        for reference in references.into_iter().filter(|r| r.kind == "call") {
            if !out.iter().any(|seen| seen.file == reference.file && seen.within == reference.within) {
                out.push(reference);
            }
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    /// Tests that mention a name: test symbols whose body holds it, and
    /// symbols in test files.
    pub fn tests_for(&self, name: &str, scope: Option<&Path>, limit: usize) -> Vec<(String, Symbol)> {
        let last = name.rsplit(|c| c == ':' || c == '.').next().unwrap_or(name);
        let mut out = Vec::new();
        for file in self.files_with(last, scope, 2000) {
            let Ok(outline) = self.outline(&file) else { continue };
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let lines: Vec<&str> = text.lines().collect();
            for symbol in outline.symbols.iter().filter(|s| s.is_test && s.kind != "impl") {
                let body = lines.get(symbol.line.saturating_sub(1)..symbol.end_line.min(lines.len())).unwrap_or(&[]);
                if body.iter().any(|line| line.contains(last)) {
                    out.push((outline.file.clone(), symbol.clone()));
                }
            }
            if out.len() >= limit {
                break;
            }
        }
        out.truncate(limit);
        out
    }

    /// The source files below a directory, for an outline of a tree.
    pub fn source_files(&self, scope: &Path, limit: usize) -> (Vec<PathBuf>, bool) {
        let files = Walk::new(&self.absolute(scope)).limit(limit * 4).files();
        let mut out: Vec<PathBuf> =
            files.files.into_iter().filter(|file| Lang::of(file) != Lang::Other || is_source(file)).collect();
        let truncated = files.truncated || out.len() > limit;
        out.truncate(limit);
        (out, truncated)
    }
}

/// Lines `first..=last` of a text, each with its number.
pub fn numbered(text: &str, first: usize, last: usize) -> String {
    let width = last.to_string().len();
    text.lines()
        .enumerate()
        .skip(first.saturating_sub(1))
        .take(last + 1 - first.max(1))
        .map(|(index, line)| format!("{:>width$}  {line}\n", index + 1))
        .collect()
}

/// The outline of a text. The path gives the language.
pub fn outline_of(file: &str, text: &str) -> Outline {
    let language = Lang::of(Path::new(file));
    let lines = text.lines().count();
    let revision = crate::revision(text.as_bytes());
    if let Some(parsed) = parse(language, file, text) {
        return Outline { file: file.to_string(), language, syntax_aware: true, lines, revision, ..parsed };
    }
    let mut symbols = scan(text, language == Lang::Python || file.ends_with(".rb"));
    let test_file = is_test_path(file);
    for symbol in &mut symbols {
        symbol.is_test = test_file || symbol.name.starts_with("test");
    }
    Outline {
        file: file.to_string(),
        language,
        syntax_aware: false,
        lines,
        symbols,
        imports: text
            .lines()
            .filter(|line| {
                let line = line.trim_start();
                line.starts_with("import ") || line.starts_with("#include") || line.starts_with("require")
            })
            .map(|line| line.trim().to_string())
            .collect(),
        calls: Vec::new(),
        revision,
    }
}

fn parse(language: Lang, file: &str, text: &str) -> Option<Outline> {
    if language.is_component() {
        let component = crate::component::read(language, text)?;
        let mut outline = parse(Lang::TypeScript, file, &component.scripts)?;
        let lines = text.lines().count().max(1);
        let name = Path::new(file).file_stem().and_then(|n| n.to_str()).unwrap_or(file).to_string();
        let signature = format!("component {name}");
        outline.symbols.insert(0, Symbol { name, kind: "component".into(), line: 1, end_line: lines, parent: None, signature, is_test: is_test_path(file) });
        return Some(Outline { language, ..outline });
    }
    let query = language.query()?;
    let tree = tree(language, text)?;
    let root = tree.root_node();
    let source = text.as_bytes();
    let lines: Vec<&str> = text.lines().collect();
    let names = query.capture_names();
    let mut symbols: Vec<(usize, usize, Symbol)> = Vec::new();
    let mut calls: Vec<(usize, String)> = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, source);
    while let Some(found) = matches.next() {
        let mut name = None;
        let mut definition = None;
        let mut reference = None;
        for capture in found.captures {
            let label = names[capture.index as usize];
            if label == "name" {
                name = Some(capture.node);
            } else if let Some(kind) = label.strip_prefix("definition.") {
                definition = Some((kind, capture.node));
            } else if let Some(kind) = label.strip_prefix("reference.") {
                reference = Some(kind);
            }
        }
        let Some(name_node) = name else { continue };
        let Ok(name_text) = name_node.utf8_text(source) else { continue };
        let name_text = name_text.trim_matches(|c| c == '"' || c == '\'').to_string();
        if let Some((kind, node)) = definition {
            let (start, end) = (node.start_byte(), node.end_byte());
            // Two patterns can match one node, for example a Rust method and
            // a function. The first pattern wins.
            if symbols.iter().any(|(s, e, symbol)| *s == start && *e == end && symbol.name == name_text) {
                continue;
            }
            let line = node.start_position().row + 1;
            // The upstream Rust query tags structs, enums and unions as
            // classes. The node kind gives the true kind.
            let kind = match node.kind() {
                "struct_item" => "struct",
                "enum_item" => "enum",
                "union_item" => "union",
                _ => kind,
            };
            symbols.push((
                start,
                end,
                Symbol {
                    name: name_text,
                    kind: kind.to_string(),
                    line,
                    end_line: node.end_position().row + 1,
                    parent: None,
                    signature: lines.get(line - 1).map(|l| crate::search::clip(l.trim())).unwrap_or_default(),
                    is_test: kind == "test" || rust_test(language, node, source),
                },
            ));
        } else if reference == Some("call") {
            calls.push((name_node.start_position().row + 1, name_text));
        }
    }
    symbols.sort_by_key(|(start, end, _)| (*start, std::cmp::Reverse(*end)));
    // The parent is the innermost container that holds a definition.
    let containers: Vec<(usize, usize, String)> = symbols
        .iter()
        .filter(|(_, _, symbol)| {
            matches!(symbol.kind.as_str(), "class" | "struct" | "enum" | "impl" | "interface" | "module" | "test")
        })
        .map(|(start, end, symbol)| (*start, *end, symbol.name.clone()))
        .collect();
    let test_file = is_test_path(file);
    let mut out: Vec<Symbol> = Vec::new();
    for (start, end, mut symbol) in symbols {
        symbol.parent = containers
            .iter()
            .filter(|(s, e, _)| *s <= start && end <= *e && !(*s == start && *e == end))
            .min_by_key(|(s, e, _)| e - s)
            .map(|(_, _, name)| name.clone());
        let in_tests = symbol.parent.as_deref() == Some("tests");
        symbol.is_test = symbol.is_test
            || in_tests
            || (test_file && matches!(symbol.kind.as_str(), "function" | "method" | "class" | "struct"))
            || (language == Lang::Go && symbol.name.starts_with("Test") && file.ends_with("_test.go"))
            || (language == Lang::Python && symbol.name.starts_with("test"));
        out.push(symbol);
    }
    calls.sort();
    let imports = imports(language, root, source);
    Some(Outline {
        file: String::new(),
        language,
        syntax_aware: true,
        lines: 0,
        symbols: out,
        imports,
        calls,
        revision: String::new(),
    })
}

/// True for a Rust function with a test attribute just before it.
fn rust_test(language: Lang, node: tree_sitter::Node<'_>, source: &[u8]) -> bool {
    if language != Lang::Rust {
        return false;
    }
    let mut previous = node.prev_sibling();
    while let Some(sibling) = previous {
        if sibling.kind() != "attribute_item" {
            break;
        }
        let text = sibling.utf8_text(source).unwrap_or("");
        if text.contains("test") {
            return true;
        }
        previous = sibling.prev_sibling();
    }
    false
}

fn imports(language: Lang, root: tree_sitter::Node<'_>, source: &[u8]) -> Vec<String> {
    let kinds: &[&str] = match language {
        Lang::Rust => &["use_declaration", "extern_crate_declaration"],
        Lang::Python => &["import_statement", "import_from_statement"],
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Svelte | Lang::Vue => &["import_statement"],
        Lang::Go => &["import_declaration"],
        Lang::Added(_) | Lang::Other => &[],
    };
    let added = |kind: &str| matches!(language, Lang::Added(_)) && is_import(kind);
    let mut out = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if kinds.contains(&child.kind()) || added(child.kind()) {
            if let Ok(text) = child.utf8_text(source) {
                out.push(text.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
    }
    out
}

/// True for a node that names another file or module, in each grammar.
fn is_import(kind: &str) -> bool {
    ["import", "preproc_include", "using_directive", "namespace_use", "package"].iter().any(|p| kind.starts_with(p))
}

fn is_test_path(file: &str) -> bool {
    let name = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or("");
    file.starts_with("tests/")
        || file.contains("/tests/")
        || file.contains("/__tests__/")
        || name.starts_with("test_")
        || name.ends_with("_test.go")
        || name.ends_with("_test.py")
        || file.contains("src/test/")
        || ["_spec.rb", "_test.rb", "Test.java", "Tests.java", "Test.kt", "Tests.cs", "Test.php", "Tests.swift"].iter().any(|e| name.ends_with(e))
        || name.contains(".test.")
        || name.contains(".spec.")
}

const SOURCE_EXTENSIONS: &[&str] = &[
    "c", "h", "cc", "cpp", "hpp", "java", "kt", "swift", "cs", "lua", "rb", "zig", "sh", "php", "scala", "ex", "exs",
    "wgsl", "glsl", "vue", "svelte",
];

/// The literals of a source file: the kind, the text and the line. The kind
/// is `text`, `number`, or `shown` for a text of the markup that a person
/// reads. One rule serves each grammar, because grammars name these nodes in
/// the same way.
// piton: ImportAnalysis.syntax
pub fn literals(path: &str, text: &str) -> Vec<(&'static str, String, usize)> {
    let mut out = Vec::new();
    let mut language = Lang::of(Path::new(path));
    let component = language.is_component().then(|| crate::component::read(language, text)).flatten();
    if let Some(component) = &component {
        out.extend(component.texts.iter().map(|(text, line)| ("shown", text.clone(), *line)));
        language = Lang::TypeScript;
    }
    let text = component.as_ref().map_or(text, |c| c.scripts.as_str());
    let Some(tree) = tree(language, text) else { return out };
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let kind = node.kind();
        let line = node.start_position().row + 1;
        let own = &text[node.byte_range()];
        if is_text(kind) {
            out.push((if is_shown(node, text) { "shown" } else { "text" }, unquoted(own), line));
            continue;
        }
        if matches!(kind, "integer" | "float" | "number") || kind.ends_with("_literal") && ["int", "float", "number", "real"].iter().any(|n| kind.contains(n)) {
            let digits: String = own.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '_' | '.')).collect();
            if !digits.is_empty() {
                out.push(("number", digits, line));
            }
            continue;
        }
        if kind == "jsx_text" {
            let shown = own.split_whitespace().collect::<Vec<_>>().join(" ");
            if shown.chars().any(char::is_alphabetic) {
                out.push(("shown", shown, line));
            }
            continue;
        }
        // The name of a module and a style class are no texts of the program.
        let style = kind == "jsx_attribute" && (own.starts_with("class") || own.starts_with("style"));
        if style || is_import(kind) || kind.contains("comment") || matches!(kind, "attribute_item" | "type_arguments") {
            continue;
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// True for the node of a whole string. The type `string` has another kind.
fn is_text(kind: &str) -> bool {
    kind == "string" || ["string_literal", "_string", "string_expression"].iter().any(|e| kind.ends_with(e))
}

/// The content of a string without its prefix and its quotes.
fn unquoted(own: &str) -> String {
    let quote = |c: char| matches!(c, '"' | '\'' | '`');
    match own.find(quote).filter(|at| *at <= 4) {
        Some(at) => own[at..].trim_end_matches('#').trim_matches(quote).to_string(),
        None => own.to_string(),
    }
}

/// The node whose value this one can be: it goes out of a choice and of
/// parentheses.
fn result(mut node: tree_sitter::Node<'_>) -> Option<tree_sitter::Node<'_>> {
    loop {
        let parent = node.parent()?;
        let passes = match parent.kind() {
            "parenthesized_expression" => true,
            "ternary_expression" => parent.child_by_field_name("condition") != Some(node),
            "binary_expression" => parent.child_by_field_name("operator").is_some_and(|o| matches!(o.kind(), "||" | "&&" | "??")),
            _ => return Some(parent),
        };
        if !passes {
            return None;
        }
        node = parent;
    }
}

/// True for a string of JSX that a person reads.
fn is_shown(node: tree_sitter::Node<'_>, text: &str) -> bool {
    let Some(mut holder) = result(node) else { return false };
    if holder.kind() == "jsx_expression" {
        match holder.parent() {
            Some(parent) => holder = parent,
            None => return false,
        }
    }
    match holder.kind() {
        "jsx_element" | "jsx_fragment" => true,
        "jsx_attribute" => crate::component::SPOKEN.iter().any(|s| text[holder.byte_range()].strip_prefix(s).is_some_and(|rest| rest.trim_start().starts_with('='))),
        _ => false,
    }
}

/// The strings that can be the value of an expression, with their lines.
pub(crate) fn shown_values(code: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let wrapped = format!("({code})");
    let Some(tree) = tree(Lang::TypeScript, &wrapped) else { return out };
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if is_text(node.kind()) {
            if result(node).is_some_and(|n| n.kind() == "expression_statement") {
                out.push((unquoted(&wrapped[node.byte_range()]), node.start_position().row + 1));
            }
            continue;
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

pub fn is_source(path: &Path) -> bool {
    Lang::of(path) != Lang::Other
        || path.extension().and_then(|e| e.to_str()).is_some_and(|e| SOURCE_EXTENSIONS.contains(&e))
}

// --- the line scan, from Siv ---------------------------------------------

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The definition that a line starts, as (kind, name).
pub fn declares(line: &str) -> Option<(&'static str, String)> {
    let mut t = line.trim_start();
    for prefix in [
        "pub(crate) ", "pub(super) ", "pub ", "export default ", "export ", "async ", "unsafe ", "static ", "private ",
        "public ", "protected ", "internal ", "open ", "final ", "abstract ",
    ] {
        while let Some(rest) = t.strip_prefix(prefix) {
            t = rest;
        }
    }
    for (keyword, kind) in [
        ("fn ", "function"),
        ("def ", "function"),
        ("function ", "function"),
        ("func ", "function"),
        ("fun ", "function"),
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("trait ", "interface"),
        ("class ", "class"),
        ("interface ", "interface"),
        ("module ", "module"),
        ("protocol ", "interface"),
    ] {
        if let Some(rest) = t.strip_prefix(keyword) {
            let name: String = rest.trim_start().chars().take_while(|c| ident_char(*c)).collect();
            if !name.is_empty() {
                return Some((kind, name));
            }
        }
    }
    None
}

/// Braces opened minus braces closed on a line, outside strings and
/// comments. Also tells if the line opened a brace.
fn brace_delta(line: &str, in_block_comment: &mut bool) -> (i64, bool) {
    let chars: Vec<char> = line.chars().collect();
    let (mut delta, mut opened, mut i) = (0i64, false, 0);
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if *in_block_comment {
            if c == '*' && chars.get(i + 1) == Some(&'/') {
                *in_block_comment = false;
                i += 1;
            }
        } else if let Some(q) = quote {
            if c == '\\' {
                i += 1;
            } else if c == q {
                quote = None;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'/') || c == '#' && i == 0 {
            break;
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            *in_block_comment = true;
            i += 1;
        } else if c == '"' || c == '`' {
            quote = Some(c);
        } else if c == '{' {
            delta += 1;
            opened = true;
        } else if c == '}' {
            delta -= 1;
        }
        i += 1;
    }
    (delta, opened)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The definitions of a text by a line scan.
fn scan(text: &str, by_indent: bool) -> Vec<Symbol> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some((kind, name)) = declares(line) else { continue };
        let mut end = i;
        if by_indent {
            let own = indent(line);
            for (j, next) in lines.iter().enumerate().skip(i + 1) {
                if next.trim().is_empty() {
                    continue;
                }
                if indent(next) <= own {
                    break;
                }
                end = j;
            }
        } else {
            let (mut depth, mut started, mut comment) = (0i64, false, false);
            for (j, next) in lines.iter().enumerate().skip(i) {
                let (delta, opened) = brace_delta(next, &mut comment);
                depth += delta;
                started |= opened;
                end = j;
                if (started && depth <= 0) || (!started && j > i + 6) {
                    break;
                }
            }
        }
        out.push(Symbol {
            name,
            kind: kind.to_string(),
            line: i + 1,
            end_line: end + 1,
            parent: None,
            signature: crate::search::clip(line.trim()),
            is_test: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_outline_has_methods_in_impls_and_tests() {
        let text = "use std::fmt;\nconst R: f32 = 2.0;\npub struct Ring;\nimpl Ring {\n    pub fn radius(&self) -> f32 { R }\n}\nfn paint() {\n    let r = Ring;\n    r.radius();\n    helper(1);\n}\nfn helper(_: i32) {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn ring_is_round() { super::paint(); }\n}\n";
        let outline = outline_of("src/ring.rs", text);
        assert!(outline.syntax_aware);
        let names: Vec<String> = outline.symbols.iter().map(Symbol::qualified).collect();
        assert!(names.contains(&"Ring::radius".to_string()), "{names:?}");
        assert!(names.contains(&"R".to_string()), "{names:?}");
        let radius = outline.find("Ring::radius")[0];
        assert_eq!(radius.kind, "method");
        assert_eq!((radius.line, radius.end_line), (5, 5));
        let test = outline.find("ring_is_round")[0];
        assert!(test.is_test);
        assert!(!outline.find("paint")[0].is_test);
        assert_eq!(outline.imports, ["use std::fmt;"]);
        assert!(outline.calls.contains(&(9, "radius".to_string())));
        assert_eq!(outline.enclosing(10).map(|s| s.name.as_str()), Some("paint"));
    }

    #[test]
    fn typescript_python_and_go_outlines() {
        let ts = "import { x } from './x';\nexport interface Task { id: number }\nexport type Priority = 'low' | 'high';\nexport class Store {\n  add(task: Task) { save(task); }\n}\nexport const render = (t: Task) => t.id;\ndescribe('Store', () => { it('adds', () => {}); });\n";
        let outline = outline_of("src/store.ts", ts);
        let names: Vec<String> = outline.symbols.iter().map(Symbol::qualified).collect();
        for expected in ["Task", "Priority", "Store", "Store::add", "render"] {
            assert!(names.contains(&expected.to_string()), "{expected} in {names:?}");
        }
        assert!(outline.symbols.iter().any(|s| s.name == "adds" && s.is_test), "{names:?}");
        assert_eq!(outline.imports.len(), 1);

        let py = "import os\n\nclass Todo:\n    def done(self):\n        return True\n\ndef test_done():\n    assert Todo().done()\n";
        let outline = outline_of("app/todo.py", py);
        let names: Vec<String> = outline.symbols.iter().map(Symbol::qualified).collect();
        assert!(names.contains(&"Todo::done".to_string()), "{names:?}");
        assert!(outline.find("test_done")[0].is_test);

        let go = "package main\n\nimport \"fmt\"\n\ntype Task struct { ID int }\n\nfunc (t Task) Show() { fmt.Println(t.ID) }\n\nfunc main() { Task{}.Show() }\n";
        let outline = outline_of("main.go", go);
        let names: Vec<&str> = outline.symbols.iter().map(|s| s.name.as_str()).collect();
        for expected in ["Task", "Show", "main"] {
            assert!(names.contains(&expected), "{expected} in {names:?}");
        }
    }

    #[test]
    fn a_component_is_one_symbol_with_parsed_scripts_and_shown_texts() {
        let text = "<script lang=\"ts\">\n  import { tick } from 'svelte';\n  export let name = '';\n  async function save(): Promise<void> {\n    if (!name) throw new Error('Name it first.');\n    store.save(name);\n  }\n</script>\n\n<!-- no text -->\n{#if name}\n  <h1 class=\"big title\" title=\"Your name\">Hello,\n    {name} there</h1>\n{/if}\n<button aria-label={`Save ${name}`} on:click={() => save()}>Save &amp; close</button>\n<style>\n  h1 { color: red; }\n</style>\n";
        {
            let file = "src/Greeting.svelte";
            let outline = outline_of(file, text);
            assert!(outline.syntax_aware);
            let names: Vec<String> = outline.symbols.iter().map(Symbol::qualified).collect();
            assert_eq!(names, ["Greeting", "save"]);
            assert_eq!((outline.symbols[0].line, outline.symbols[0].end_line), (1, 18));
            assert_eq!((outline.symbols[1].line, outline.symbols[1].end_line), (4, 7), "the lines are those of the file");
            assert!(outline.calls.contains(&(6, "save".to_string())), "{:?}", outline.calls);
            let shown: Vec<(String, usize)> = literals(file, text).into_iter().filter(|(k, ..)| *k == "shown").map(|(_, t, l)| (t, l)).collect();
            assert_eq!(shown, [("Hello, {name} there".into(), 12), ("Your name".into(), 12), ("Save & close".into(), 15), ("Save ${name}".into(), 15)]);
            assert!(literals(file, text).iter().any(|(k, t, l)| *k == "text" && t == "Name it first." && *l == 5));
            assert!(!literals(file, text).iter().any(|(_, t, _)| t == "svelte" || t.contains("big")));
        }
        let vue = "<template>\n<h1 :title=\"x ? 'Your name' : none\" alt=\"Big\">Hello, {{ a }} there</h1>\n<b @click=\"() => save()\">Save &amp; close</b>\n</template>\n<script setup lang=\"ts\">\nfunction save() { throw new Error('Not now.'); }\n</script>\n";
        assert_eq!(outline_of("a.vue", vue).symbols.iter().map(|s| (s.name.as_str(), s.line)).collect::<Vec<_>>(), [("a", 1), ("save", 6)]);
        let read: Vec<String> = literals("a.vue", vue).into_iter().map(|(_, t, _)| t).collect();
        for text in ["Your name", "Big", "Hello, {{ a }} there", "Save & close", "Not now."] {
            assert!(read.iter().any(|r| r == text), "{text}: {read:?}");
        }
        // Markup with an error does not stop the analysis.
        assert!(outline_of("a.svelte", "<p>One <b").syntax_aware);
        let choice = "<b>{busy ? 'Saving' : label(name, 'x1')}</b>";
        assert_eq!(literals("a.svelte", choice).into_iter().map(|(_, t, _)| t).collect::<Vec<_>>(), ["Saving"]);
        let shown: Vec<String> = literals("a.tsx", "const a = <p title='Your name' class='big'>{busy ? 'Saving' : t('key')} now</p>;\nthrow new Error('Too far');").into_iter().filter(|(k, ..)| *k == "shown").map(|(_, t, _)| t).collect();
        assert_eq!(shown.len(), 3, "{shown:?}");
        assert!(literals("a.rs", "const A: &str = \"error\";").iter().any(|(_, t, _)| t == "error"));
    }

    #[test]
    fn other_languages_use_the_line_scan() {
        let outline = outline_of("lib/thing.rb", "class Thing\n  def go\n    1\n  end\nend\n");
        assert!(!outline.syntax_aware);
        assert!(outline.symbols.iter().any(|s| s.name == "Thing"));
    }

    #[test]
    fn the_index_finds_definitions_references_and_tests() {
        let root = std::env::temp_dir().join(format!("piton-source-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join("src/a.rs"), "pub fn priority(level: u8) -> u8 { level }\n").unwrap();
        std::fs::write(root.join("src/b.rs"), "fn show() { let p = priority(2); }\n#[test]\nfn priority_is_kept() { let kept = priority(1); assert_eq!(kept, 1); }\n").unwrap();
        std::fs::write(root.join("target/c.rs"), "fn priority() {}\n").unwrap();
        let index = Index::new(&root);
        let found = index.find("priority", None, 10);
        assert_eq!(found.len(), 1, "the target directory is skipped");
        assert_eq!(found[0].0.file, "src/a.rs");
        let callers = index.callers("priority", None, 10);
        let within: Vec<_> = callers.iter().filter_map(|c| c.within.as_deref()).collect();
        assert_eq!(within, ["show", "priority_is_kept"]);
        // A call inside macro arguments is a mention: the parser does not
        // see into the token tree.
        std::fs::write(root.join("src/c.rs"), "fn check() { assert!(priority(3) > 0); }\n").unwrap();
        let (references, _) = index.references("priority", Some(Path::new("src/c.rs")), 10);
        assert_eq!(references[0].kind, "mention");
        let tests = index.tests_for("priority", None, 10);
        assert_eq!(tests[0].1.name, "priority_is_kept");
        let (symbol, text) = index.symbol_source(Path::new("src/a.rs"), "priority").unwrap();
        assert_eq!(symbol.line, 1);
        assert!(text.starts_with("1  pub fn priority"), "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
