//! The grammars that are not native code: the catalogue, the ones that the
//! user has, and the parse with them.
//!
//! piton: SourceGrammars
//!
//! A grammar is a WebAssembly module. tree-sitter links it only with its own
//! functions, so it reaches no file, no network and no program.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use sha2::{Digest, Sha256};
use tree_sitter::{wasmtime::Engine, Language, Parser, Query, Tree, WasmStore};

use crate::index::Lang;

/// A grammar that Piton can download.
#[derive(Debug)]
pub struct Entry {
    /// The name in the module, and the name of its directory.
    pub name: &'static str,
    pub title: &'static str,
    pub extensions: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub tags: &'static str,
}

pub const CATALOGUE: &[Entry] = &[
    Entry { name: "java", title: "Java", extensions: "java", url: "https://github.com/tree-sitter/tree-sitter-java/releases/download/v0.23.5/tree-sitter-java.wasm", sha256: "4fdeac4ca6ca089f06c6f7e562abcac1733cd465728cc7031ebb73c2019122c4", tags: include_str!("../grammars/java.scm") },
    Entry { name: "ruby", title: "Ruby", extensions: "rb", url: "https://github.com/tree-sitter/tree-sitter-ruby/releases/download/v0.23.1/tree-sitter-ruby.wasm", sha256: "09a96427d7c72f0613ed470cd9812223fc4a91d6a9c025c0235cc6bd59ff96f4", tags: include_str!("../grammars/ruby.scm") },
    Entry { name: "php", title: "PHP", extensions: "php", url: "https://github.com/tree-sitter/tree-sitter-php/releases/download/v0.25.2/tree-sitter-php.wasm", sha256: "481279390e8643a5072d86662c393961102ee97f69feaedf34082a3a88f223ec", tags: include_str!("../grammars/php.scm") },
    Entry { name: "c_sharp", title: "C#", extensions: "cs", url: "https://github.com/tree-sitter/tree-sitter-c-sharp/releases/download/v0.25.0/tree-sitter-c_sharp.wasm", sha256: "4be20411b807f72245e339ffafb8cfb9ffcc1e870221ed83f15bd1402c93b2b5", tags: include_str!("../grammars/c_sharp.scm") },
    Entry { name: "c", title: "C", extensions: "c h", url: "https://github.com/tree-sitter/tree-sitter-c/releases/download/v0.24.2/tree-sitter-c.wasm", sha256: "83e8d7902b9d7f8c7c5cd4bd9acb5c7eb5faf42c09f85546b183964d3b5f48f9", tags: include_str!("../grammars/c.scm") },
    Entry { name: "cpp", title: "C++", extensions: "cc cpp cxx hpp hh", url: "https://github.com/tree-sitter/tree-sitter-cpp/releases/download/v0.23.4/tree-sitter-cpp.wasm", sha256: "174eb0deb75b2ec7881bcacda9f995648d8e683956e5c2267e69ab6dc503fcbf", tags: include_str!("../grammars/cpp.scm") },
    Entry { name: "kotlin", title: "Kotlin", extensions: "kt kts", url: "https://github.com/fwcd/tree-sitter-kotlin/releases/download/0.3.8/tree-sitter-kotlin.wasm", sha256: "c624e7443b371c28adc5d81674e73067564c12555ebe3ed96a6c8db814b7602d", tags: include_str!("../grammars/kotlin.scm") },
    Entry { name: "swift", title: "Swift", extensions: "swift", url: "https://github.com/alex-pinkus/tree-sitter-swift/releases/download/0.7.3/tree-sitter-swift.wasm", sha256: "0258a7ef17303a8079ffe0748b3583d59656b5c3e8653fca7b6451b3e6689eb2", tags: include_str!("../grammars/swift.scm") },
    Entry { name: "scala", title: "Scala", extensions: "scala", url: "https://github.com/tree-sitter/tree-sitter-scala/releases/download/v0.26.15/tree-sitter-scala.wasm", sha256: "25c4c27e5bf60ccfae0b4dc7a986b3f18de59ebfb809259583f9fb7ca348669d", tags: include_str!("../grammars/scala.scm") },
    Entry { name: "bash", title: "Shell", extensions: "sh bash", url: "https://github.com/tree-sitter/tree-sitter-bash/releases/download/v0.25.1/tree-sitter-bash.wasm", sha256: "8292919c88a0f7d3fb31d0cd0253ca5a9531bc1ede82b0537f2c63dd8abe6a7a", tags: include_str!("../grammars/bash.scm") },
    Entry { name: "lua", title: "Lua", extensions: "lua", url: "https://github.com/tree-sitter-grammars/tree-sitter-lua/releases/download/v0.5.0/tree-sitter-lua.wasm", sha256: "df08a1704e504c70b8dba4a3e6f8e0c99a4fb94e1b1693d2969f53141d09f0d4", tags: include_str!("../grammars/lua.scm") },
];

/// The largest module that a download can have.
pub const LARGEST: usize = 16 * 1024 * 1024;

/// A grammar that a parser can use now.
pub struct Loaded {
    pub language: Language,
    /// The definitions and the calls. A grammar for markup has none.
    pub query: Option<Query>,
}

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(Engine::default)
}

/// The directory of the user with one directory for each grammar.
pub fn directory() -> PathBuf {
    if let Some(path) = std::env::var_os("PITON_GRAMMARS") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    base.unwrap_or_else(|| PathBuf::from(".")).join("piton/grammars")
}

/// The extensions and the names of the added grammars, and the ones that a
/// parser used. `None` means that the module does not load.
#[derive(Default)]
struct Registry {
    names: Option<HashMap<String, &'static str>>,
    loaded: HashMap<&'static str, Option<&'static Loaded>>,
}

fn registry() -> &'static RwLock<Registry> {
    static REGISTRY: OnceLock<RwLock<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

fn entry(name: &str) -> Option<&'static Entry> {
    CATALOGUE.iter().find(|e| e.name == name)
}

/// Reads the directory of the user. A grammar of the catalogue needs only its
/// module. Another one also has `extensions` and `tags.scm`.
fn scan() -> HashMap<String, &'static str> {
    let mut out = HashMap::new();
    for found in std::fs::read_dir(directory()).into_iter().flatten().flatten() {
        let path = found.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if !path.join("grammar.wasm").is_file() {
            continue;
        }
        let (name, extensions) = match entry(name) {
            Some(e) => (e.name, e.extensions.to_string()),
            None => match std::fs::read_to_string(path.join("extensions")) {
                Ok(text) => (&*Box::leak(name.to_string().into_boxed_str()), text),
                Err(_) => continue,
            },
        };
        out.extend(extensions.split_whitespace().map(|e| (e.trim_start_matches('.').to_string(), name)));
    }
    out
}

/// The name of the added grammar for a file extension.
pub fn for_extension(extension: &str) -> Option<&'static str> {
    if let Some(names) = &registry().read().ok()?.names {
        return names.get(extension).copied();
    }
    registry().write().ok()?.names.get_or_insert_with(scan).get(extension).copied()
}

/// The stack for the compiler of WebAssembly.
const COMPILER_STACK: usize = 32 << 20;

/// Runs a step that compiles WebAssembly on a thread with a large stack. The
/// compiler goes deep for some modules, and a worker thread has too little
/// stack for it. An overflow there ends the whole process.
fn compiling<T: Send>(step: impl FnOnce() -> Option<T> + Send) -> Option<T> {
    std::thread::scope(|scope| std::thread::Builder::new().name("grammar compiler".into()).stack_size(COMPILER_STACK).spawn_scoped(scope, step).ok()?.join().ok()?)
}

/// A new store. It compiles the library that the grammars share.
fn store() -> Option<WasmStore> {
    compiling(|| WasmStore::new(engine()).ok())
}

fn compile(name: &str, module: &[u8], tags: &str) -> Option<Loaded> {
    let language = compiling(|| WasmStore::new(engine()).ok()?.load_language(name, module).ok())?;
    let query = if tags.trim().is_empty() { None } else { Some(Query::new(&language, tags).ok()?) };
    Some(Loaded { language, query })
}

/// The checksum of a module, in hexadecimal digits.
fn checksum(module: &[u8]) -> String {
    Sha256::digest(module).iter().map(|b| format!("{b:02x}")).collect()
}

/// The module and the queries of a grammar. A module of the catalogue with
/// another checksum is not used.
fn read(name: &str) -> Option<Loaded> {
    match name {
        "svelte" => return compile(name, include_bytes!("../grammars/svelte.wasm"), ""),
        "html" => return compile(name, include_bytes!("../grammars/html.wasm"), ""),
        _ => {}
    }
    let path = directory().join(name);
    let module = std::fs::read(path.join("grammar.wasm")).ok()?;
    match entry(name) {
        Some(e) => (checksum(&module) == e.sha256).then(|| compile(name, &module, e.tags)).flatten(),
        None => compile(name, &module, &std::fs::read_to_string(path.join("tags.scm")).ok()?),
    }
}

/// The grammar with this name. The first use loads it.
pub fn load(name: &'static str) -> Option<&'static Loaded> {
    if let Some(known) = registry().read().ok()?.loaded.get(name) {
        return *known;
    }
    let found: Option<&'static Loaded> = read(name).map(|l| &*Box::leak(Box::new(l)));
    *registry().write().ok()?.loaded.entry(name).or_insert(found)
}

/// Parses a text with a WebAssembly grammar.
pub fn parse(name: &'static str, text: &str) -> Option<Tree> {
    // A store belongs to one parser, and it keeps the grammars of its thread.
    thread_local!(static PARSER: RefCell<Option<Parser>> = const { RefCell::new(None) });
    let loaded = load(name)?;
    PARSER.with(|held| {
        let mut held = held.borrow_mut();
        if held.is_none() {
            let mut parser = Parser::new();
            parser.set_wasm_store(store()?).ok()?;
            *held = Some(parser);
        }
        let parser = held.as_mut()?;
        parser.reset();
        parser.set_language(&loaded.language).ok()?;
        parser.parse(text, None)
    })
}

/// The grammars of the catalogue that would read these extensions and are not
/// here.
pub fn offers<'a>(extensions: impl Iterator<Item = &'a str>) -> Vec<&'static Entry> {
    let wanted: std::collections::BTreeSet<&str> = extensions.collect();
    CATALOGUE.iter().filter(|e| e.extensions.split(' ').any(|x| wanted.contains(x) && Lang::of(&PathBuf::from(format!("a.{x}"))).grammar().is_none())).collect()
}

/// Checks a downloaded module and keeps it for each later project.
pub fn install(entry: &'static Entry, module: &[u8]) -> Result<(), String> {
    if checksum(module) != entry.sha256 {
        return Err(format!("the grammar for {} from {} has another checksum than the catalogue, so it is not used", entry.title, entry.url));
    }
    let path = directory().join(entry.name);
    let fail = |e: std::io::Error| format!("cannot keep the grammar in {}: {e}", path.display());
    std::fs::create_dir_all(&path).map_err(fail)?;
    let part = path.join(format!("grammar.{}.part", std::process::id()));
    std::fs::write(&part, module).and_then(|()| std::fs::rename(&part, path.join("grammar.wasm"))).map_err(fail)?;
    if let Ok(mut held) = registry().write() {
        held.names = None;
        held.loaded.remove(entry.name);
    }
    load(entry.name).map(|_| ()).ok_or_else(|| format!("the grammar for {} does not load", entry.title))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worker thread can have a small stack. The compiler of the grammars
    /// must not use it.
    #[test]
    fn a_grammar_compiles_from_a_thread_with_a_small_stack() {
        let parsed = std::thread::Builder::new()
            .stack_size(384 * 1024)
            .spawn(|| parse("svelte", "<button on:click={save}>Send</button>\n").is_some())
            .expect("thread")
            .join()
            .expect("no overflow");
        assert!(parsed);
    }
}
