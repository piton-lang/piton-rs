//! `piton compile` — render one file, or a glob of files, through a renderer.

use std::path::{Path, PathBuf};

use piton_compile::Compilation;
use piton_emit::Adapter;

use anstream::println;

use crate::{project, render, report, EXIT_ERRORS, EXIT_SUCCESS};

pub fn run(path: &str, renderer: &str, write: bool, dependencies: bool) -> u8 {
    let renderer: Adapter = match render::parse_renderer(renderer) {
        Ok(renderer) => renderer,
        Err(message) => {
            report::fail(message);
            return EXIT_ERRORS;
        }
    };

    let is_glob = path.contains('*') || path.contains('?') || path.contains('[');
    let inputs = if is_glob {
        match project::expand_glob(path) {
            Ok(found) => found,
            Err(message) => {
                report::fail(message);
                return EXIT_ERRORS;
            }
        }
    } else {
        vec![PathBuf::from(path)]
    };

    if inputs.is_empty() {
        report::fail(format!("`{path}` matched no .pi files"));
        return EXIT_ERRORS;
    }
    if is_glob && !write {
        // Many results in one stdout stream are not usable. Thus the glob form
        // must have a destination.
        report::fail("a glob needs --write, because several results cannot share stdout");
        return EXIT_ERRORS;
    }

    let (configured, _) = project::current();
    let mut failed = false;
    let mut owned = if write { Compiled::load(&configured.root) } else { Compiled::default() };

    for input in &inputs {
        if !input.is_file() {
            report::fail(format!("`{}` does not exist", input.display()));
            failed = true;
            continue;
        }
        // The file compiles from its absolute path. Thus all modules in the
        // graph have absolute paths. All paths from `--dependencies` are also
        // absolute.
        let absolute = project::canonical_target(input);
        let project = configured.with_entry(&absolute);
        let compilation = Compilation::build(project);
        if compilation.has_errors() {
            let root = compilation.project.root.clone();
            report::diagnostics(
                &compilation.diagnostics,
                &|p| compilation.source_of(p).map(str::to_string),
                &root,
            );
            failed = true;
            continue;
        }

        let mut rendered = render(&compilation, &absolute, renderer);
        if dependencies {
            rendered = envelope(&compilation, &rendered);
        }
        if write {
            let destination = input.with_extension(renderer.extension());
            if !owned.may_replace(&destination, &rendered) {
                report::fail(format!(
                    "`{}` exists and was not written by `piton compile`",
                    destination.display()
                ));
                report::help("move it, or delete it if it is not needed");
                failed = true;
                continue;
            }
            if let Err(error) = std::fs::write(&destination, &rendered) {
                report::fail(format!("cannot write `{}`: {error}", destination.display()));
                failed = true;
                continue;
            }
            owned.insert(&destination);
            println!("{}", report::added(destination.display()));
        } else {
            print!("{rendered}");
        }
    }
    if let Err(error) = owned.save() {
        report::fail(format!("cannot write `{}`: {error}", COMPILED));
        failed = true;
    }

    if failed {
        EXIT_ERRORS
    } else {
        EXIT_SUCCESS
    }
}

/// Renders the compiled output of a file. This is an object with one key for
/// each export.
fn render(compilation: &Compilation, file: &Path, renderer: Adapter) -> String {
    let Some(module) = compilation.graph().id_for(file) else {
        return String::new();
    };
    // The result goes next to the input, or the reader uses it as if it is
    // there.
    let directory = file.parent().unwrap_or(Path::new("."));
    render::render_module(compilation, module, renderer, directory, None)
}

/// Puts a rendered result together with its source files.
///
/// A build tool that imports a `.pi` file must know the other files to watch.
/// Only the compilation knows them. Imports resolve through the module graph.
/// A package can put a file in a location that the import text does not name.
/// Thus the compiler gives the list. The build tool does not have to calculate
/// the list.
///
/// The list does not include bundled package files. They are in the binary,
/// not on disk. Thus no tool can watch them. Their contents change only when
/// the compiler changes.
fn envelope(compilation: &Compilation, rendered: &str) -> String {
    let mut paths: Vec<String> = compilation
        .graph()
        .iter()
        .map(|module| module.path.clone())
        .filter(|path| !path.to_string_lossy().starts_with('@'))
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    paths.sort();
    paths.dedup();

    let list = paths
        .iter()
        .map(|path| format!("    {}", json_string(path)))
        .collect::<Vec<_>>()
        .join(",\n");

    // The rendered output is text in the format of the adapter. Thus
    // it stays a string, and it does not go into the JSON as JSON. A Markdown
    // render is not JSON. A caller that must have the value parses it.
    format!(
        "{{\n  \"value\": {},\n  \"dependencies\": [\n{list}\n  ]\n}}\n",
        json_string(rendered.trim_end())
    )
}

/// Quotes a string as JSON.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The record of the files that `piton compile --write` wrote, relative to the
/// project root.
const COMPILED: &str = ".piton/compiled.json";

/// The files that earlier runs of `piton compile --write` wrote. A file that
/// is not in this record belongs to the user.
// piton: Compile.description
#[derive(Default)]
struct Compiled {
    root: PathBuf,
    paths: std::collections::BTreeSet<String>,
    changed: bool,
}

impl Compiled {
    fn load(root: &Path) -> Compiled {
        let paths = std::fs::read_to_string(root.join(COMPILED))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| value.get("written").and_then(|list| list.as_array()).cloned())
            .map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        Compiled { root: root.to_path_buf(), paths, changed: false }
    }

    fn key(&self, path: &Path) -> String {
        let absolute = project::canonical_target(path);
        piton_compile::module::relative_path(&self.root, &absolute)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Tells if a write can replace the file at `path`. That is true when no
    /// file is there, when the file has the same contents, or when an earlier
    /// compile wrote it.
    fn may_replace(&self, path: &Path, contents: &str) -> bool {
        if !path.exists() || self.paths.contains(&self.key(path)) {
            return true;
        }
        std::fs::read(path).is_ok_and(|existing| existing == contents.as_bytes())
    }

    fn insert(&mut self, path: &Path) {
        self.changed |= self.paths.insert(self.key(path));
    }

    fn save(&self) -> std::io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        let path = self.root.join(COMPILED);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let document = serde_json::json!({ "written": self.paths });
        std::fs::write(path, format!("{}\n", serde_json::to_string_pretty(&document).unwrap_or_default()))
    }
}
