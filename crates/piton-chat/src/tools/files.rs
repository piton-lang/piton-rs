//! Tools that navigate and change files.

use std::path::Path;

use serde_json::{json, Value};

use super::{arg, arg_bool, arg_u64, Tool, ToolContext, ToolOutput};
use crate::permissions::{is_sensitive, Action};
use crate::provider::{BoxFuture, ToolSpec};
use piton_source::edit::{self, ChangeSet, Op};
use piton_source::process::Cancel;

fn spec(name: &str, description: &str, schema: Value) -> ToolSpec {
    ToolSpec { name: name.into(), description: description.into(), schema }
}

fn read_action(ctx: &ToolContext, input: &Value, key: &str) -> Result<Option<Action>, String> {
    let Some(path) = arg(input, key) else { return Ok(None) };
    let resolved = ctx.resolve(path)?;
    if ctx.is_denied(&resolved) {
        return Err(format!("{path} is in the deny_read list of the configuration"));
    }
    let outside = ctx.is_outside(&resolved);
    let sensitive = is_sensitive(&resolved.to_string_lossy());
    Ok((outside || sensitive).then(|| Action::Read { path: ctx.display(&resolved), sensitive, outside }))
}

pub struct List;

impl Tool for List {
    fn spec(&self) -> ToolSpec {
        spec(
            "list",
            "List the entries of one directory, or with `glob` the matching files below it. Ignored files and build or dependency directories (target, node_modules, .git) are skipped. Use search to find text in files.",
            json!({"type": "object", "properties": {
                "path": {"type": "string", "description": "A directory, relative to the project root. Default: the root."},
                "glob": {"type": "string", "description": "Match files below `path` recursively, such as `src/**/*.rs` or `**/*test*`."},
                "limit": {"type": "integer", "default": 300, "description": "The most entries to show."}}}),
        )
    }

    fn read_only(&self) -> bool {
        true
    }

    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        read_action(ctx, input, "path")
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let limit = arg_u64(input, "limit").unwrap_or(300) as usize;
            let directory = match ctx.resolve(arg(input, "path").unwrap_or(".")) {
                Ok(path) => path,
                Err(error) => return ToolOutput::error("list", error),
            };
            if let Some(glob) = arg(input, "glob") {
                let found = piton_source::walk::Walk::new(&directory).glob(Some(glob)).limit(limit).files();
                let shown: Vec<String> = found.files.iter().map(|f| ctx.display(f)).filter(|f| !ctx.hides(f)).collect();
                let hidden = found.files.len() - shown.len();
                let mut text: String = shown.iter().map(|f| format!("{f}\n")).collect();
                if hidden > 0 {
                    text.push_str(&format!("[{hidden} files are hidden by the deny_read list]\n"));
                }
                if found.truncated {
                    text.push_str(&format!("[more than {limit} files; narrow the glob]\n"));
                }
                if found.files.is_empty() {
                    text = format!("No files match `{glob}`.");
                }
                return ToolOutput::ok(format!("list {glob} ({} files)", found.files.len()), text);
            }
            let (entries, truncated) = piton_source::walk::list(&ctx.root, &directory, limit);
            let base = ctx.display(&directory);
            let entries: Vec<String> = entries
                .into_iter()
                .filter(|entry| {
                    let name = entry.split(" (").next().unwrap_or(entry).trim_end_matches('/');
                    let relative = if base == "." { name.to_string() } else { format!("{base}/{name}") };
                    !ctx.hides(&relative)
                })
                .collect();
            let mut text = entries.join("\n");
            if truncated {
                text.push_str(&format!("\n[more than {limit} entries]"));
            }
            ToolOutput::ok(format!("list {}", ctx.display(&directory)), text)
        })
    }
}

pub struct Search;

impl Tool for Search {
    fn spec(&self) -> ToolSpec {
        spec(
            "search",
            "Search the text of files, like ripgrep, and show each matching line as file:line. The pattern is literal text unless `regex` is true. Ignored files and build or dependency directories are skipped. To find a definition by name, find_symbol is more precise.",
            json!({"type": "object", "properties": {
                "pattern": {"type": "string", "description": "The text to find, or a regular expression when `regex` is true."},
                "regex": {"type": "boolean", "default": false, "description": "Read `pattern` as a Rust regular expression, such as `fn (parse|lex)_`."},
                "case_sensitive": {"type": "boolean", "default": false},
                "path": {"type": "string", "description": "A directory or file to search. Default: the project root."},
                "glob": {"type": "string", "description": "Search only files whose path matches, such as `*.rs` or `src/**/*.ts`."},
                "context": {"type": "integer", "default": 0, "description": "Lines to show before and after each match, at most 10."},
                "max": {"type": "integer", "default": 100, "description": "The most matches to show."}},
                "required": ["pattern"]}),
        )
    }

    fn read_only(&self) -> bool {
        true
    }

    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        read_action(ctx, input, "path")
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(pattern) = arg(input, "pattern") else { return ToolOutput::error("search", "`pattern` is required") };
            let base = match ctx.resolve(arg(input, "path").unwrap_or(".")) {
                Ok(path) => path,
                Err(error) => return ToolOutput::error("search", error),
            };
            // piton: Chat.tools
            let mut search = piton_source::search::Search {
                regex: arg_bool(input, "regex").unwrap_or(false),
                case_sensitive: arg_bool(input, "case_sensitive").unwrap_or(false),
                glob: arg(input, "glob").map(str::to_string),
                context: arg_u64(input, "context").unwrap_or(0).min(10) as usize,
                max_matches: arg_u64(input, "max").unwrap_or(100).min(1000) as usize,
                ..piton_source::search::Search::literal(pattern)
            };
            let root = ctx.root.clone();
            let found = tokio::task::spawn_blocking(move || {
                let found = search.run(&base, &root)?;
                // A model often writes `a|b` and does not set `regex`.
                if found.matches.is_empty() && !search.regex && search.pattern.contains('|') {
                    search.regex = true;
                    if let Ok(second) = search.run(&base, &root) {
                        if !second.matches.is_empty() {
                            return Ok((second, true));
                        }
                    }
                }
                Ok::<_, String>((found, false))
            })
            .await;
            let (found, as_regex) = match found {
                Ok(Ok(found)) => found,
                Ok(Err(error)) => return ToolOutput::error(format!("search {pattern}"), error),
                Err(error) => return ToolOutput::error(format!("search {pattern}"), error.to_string()),
            };
            let mut text = String::new();
            if as_regex {
                text.push_str("[no literal match; the pattern was read as a regular expression]\n");
            }
            let before = found.matches.len();
            let matches: Vec<_> = found.matches.iter().filter(|m| !ctx.hides(&m.file)).collect();
            let hidden = before - matches.len();
            for item in &matches {
                for (line, context) in item.context.iter().filter(|(line, _)| *line < item.line) {
                    text.push_str(&format!("{}-{line}- {context}\n", item.file));
                }
                text.push_str(&format!("{}:{}: {}\n", item.file, item.line, item.text));
                for (line, context) in item.context.iter().filter(|(line, _)| *line > item.line) {
                    text.push_str(&format!("{}-{line}- {context}\n", item.file));
                }
            }
            if matches.is_empty() {
                text = format!("No matches in {} files.", found.files_searched);
            }
            if hidden > 0 {
                text.push_str(&format!("[{hidden} matches in files of the deny_read list are not shown]\n"));
            }
            if found.truncated {
                text.push_str("[more matches; narrow the search or raise max]\n");
            }
            ToolOutput::ok(format!("search `{pattern}` ({} matches)", matches.len()), ctx.finish_text(&text))
        })
    }
}

pub struct Read;

impl Tool for Read {
    fn spec(&self) -> ToolSpec {
        spec(
            "read",
            "Read a text file, with line numbers. Without `start` and `end` it shows the whole file, up to 2000 lines. The read records the revision of the file: an edit of the file needs a current read (or a find_symbol source of it), and `write` of a whole existing file needs a read of the whole file.",
            json!({"type": "object", "properties": {
                "path": {"type": "string", "description": "A file, relative to the project root."},
                "start": {"type": "integer", "description": "The first line to show, from 1."},
                "end": {"type": "integer", "description": "The last line to show, inclusive."}},
                "required": ["path"]}),
        )
    }

    fn read_only(&self) -> bool {
        true
    }

    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        read_action(ctx, input, "path")
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(path) = arg(input, "path") else { return ToolOutput::error("read", "`path` is required") };
            let resolved = match ctx.resolve(path) {
                Ok(path) => path,
                Err(error) => return ToolOutput::error(format!("read {path}"), error),
            };
            let shown = ctx.display(&resolved);
            let bytes = match std::fs::read(&resolved) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    ctx.observe(&resolved, None);
                    let near = near_files(ctx, &resolved);
                    return ToolOutput::error(format!("read {shown}"), format!("{shown} does not exist.{near}"));
                }
                Err(error) if resolved.is_dir() => {
                    let _ = error;
                    return ToolOutput::error(format!("read {shown}"), format!("{shown} is a directory; use list"));
                }
                Err(error) => return ToolOutput::error(format!("read {shown}"), error.to_string()),
            };
            // piton: ExecutionReliability.optional
            if piton_source::is_binary(&bytes) && [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".ppm"].iter().any(|e| shown.to_lowercase().ends_with(e)) {
                return ToolOutput::error(format!("read {shown}"), format!("{shown} is an image ({} bytes). The file exists, and this reader shows only text, so you have not seen the image. The capture itself did not fail.", bytes.len()));
            }
            if piton_source::is_binary(&bytes) {
                return ToolOutput::error(format!("read {shown}"), format!("{shown} is a binary file ({} bytes)", bytes.len()));
            }
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let revision = piton_source::revision(&bytes);
            let total = text.lines().count();
            let start = arg_u64(input, "start").unwrap_or(1).max(1) as usize;
            let default_end = if total > 2000 && arg_u64(input, "start").is_none() { 2000 } else { total };
            let end = (arg_u64(input, "end").map(|e| e as usize).unwrap_or(default_end)).min(total.max(1));
            if start <= 1 && end >= total {
                ctx.observe(&resolved, Some(revision.clone()));
            } else {
                ctx.observe_part(&resolved, revision.clone());
            }
            let mut out = piton_source::index::numbered(&text, start, end);
            if end < total {
                out.push_str(&format!("\n[lines {}-{total} not shown; the file has {total} lines]", end + 1));
            }
            if text.is_empty() {
                out = "(empty file)".into();
            }
            let summary = if start > 1 || end < total { format!("read {shown}:{start}-{end}") } else { format!("read {shown} ({total} lines)") };
            ToolOutput { content: ctx.finish_text(&out), summary, observed: vec![(shown, revision)], ..Default::default() }
        })
    }
}

fn near_files(ctx: &ToolContext, missing: &Path) -> String {
    let Some(name) = missing.file_name().and_then(|n| n.to_str()) else { return String::new() };
    let found = piton_source::walk::Walk::new(&ctx.root).glob(Some(&format!("**/{name}"))).limit(5).files();
    if found.files.is_empty() {
        String::new()
    } else {
        format!(" Files with that name: {}.", found.files.iter().map(|f| ctx.display(f)).collect::<Vec<_>>().join(", "))
    }
}

pub struct Outline;

impl Tool for Outline {
    fn spec(&self) -> ToolSpec {
        spec(
            "outline",
            "Show the structure of a source file: its imports, and its definitions with their line ranges. It is much smaller than the file, so use it to choose the lines to read in a large file. A parser reads Rust, TypeScript, JavaScript, Python and Go; other languages get an approximate line scan.",
            json!({"type": "object", "properties": {"path": {"type": "string", "description": "A source file, relative to the project root."}}, "required": ["path"]}),
        )
    }

    fn read_only(&self) -> bool {
        true
    }

    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        read_action(ctx, input, "path")
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(path) = arg(input, "path") else { return ToolOutput::error("outline", "`path` is required") };
            let resolved = match ctx.resolve(path) {
                Ok(path) => path,
                Err(error) => return ToolOutput::error(format!("outline {path}"), error),
            };
            match ctx.index.outline(&resolved) {
                Ok(outline) => {
                    let mut text = format!(
                        "{} ({}, {} lines{})\n",
                        outline.file,
                        outline.language.name(),
                        outline.lines,
                        if outline.syntax_aware { "" } else { "; line scan, approximate" }
                    );
                    for import in outline.imports.iter().take(40) {
                        text.push_str(&format!("import {import}\n"));
                    }
                    for symbol in &outline.symbols {
                        text.push_str(&format!("{}-{} {} {}\n", symbol.line, symbol.end_line, symbol.kind, symbol.signature));
                    }
                    ToolOutput::ok(format!("outline {} ({} symbols)", outline.file, outline.symbols.len()), ctx.finish_text(&text))
                }
                Err(error) => ToolOutput::error(format!("outline {path}"), error),
            }
        })
    }
}

pub struct FindSymbol;

impl Tool for FindSymbol {
    fn spec(&self) -> ToolSpec {
        spec(
            "find_symbol",
            "Find where a function, type, method or constant is defined, by name or `Parent::name`. Options in one call: `source` shows the source of each definition with line numbers (it counts as a read of those lines, so a `replace` edit can follow without a separate read); `references` lists its uses, marked `call` when a parser found a call, else `mention` (a text match); `tests` lists the tests that mention it.",
            json!({"type": "object", "properties": {
                "name": {"type": "string", "description": "A name such as `parse_header`, `Parser::parse` or `Parser.parse`."},
                "path": {"type": "string", "description": "Search only this file or directory."},
                "source": {"type": "boolean", "default": false, "description": "Show the source of each definition."},
                "references": {"type": "boolean", "default": false, "description": "List the uses of the name."},
                "tests": {"type": "boolean", "default": false, "description": "List the tests that mention the name."}},
                "required": ["name"]}),
        )
    }

    fn read_only(&self) -> bool {
        true
    }

    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        read_action(ctx, input, "path")
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(name) = arg(input, "name") else { return ToolOutput::error("find_symbol", "`name` is required") };
            let name = name.replace('.', "::");
            let name = name.as_str();
            let scope = match arg(input, "path").map(|p| ctx.resolve(p)).transpose() {
                Ok(scope) => scope,
                Err(error) => return ToolOutput::error("find_symbol", error),
            };
            let found: Vec<_> = ctx.index.find(name, scope.as_deref(), 20).into_iter().filter(|(outline, _)| !ctx.hides(&outline.file)).collect();
            let mut text = String::new();
            let mut observed = Vec::new();
            let with_source = arg_bool(input, "source").unwrap_or(false);
            for (outline, symbol) in &found {
                text.push_str(&format!("{}:{}-{} {} {}\n", outline.file, symbol.line, symbol.end_line, symbol.kind, symbol.qualified()));
                if with_source {
                    // The source comes from the bytes whose revision the
                    // observation records, so the two agree.
                    let path = ctx.root.join(&outline.file);
                    let Ok(bytes) = std::fs::read(&path) else { continue };
                    let revision = piton_source::revision(&bytes);
                    let file_text = String::from_utf8_lossy(&bytes);
                    let last = file_text.lines().count();
                    if symbol.end_line > last {
                        text.push_str("[the file changed since the index read it; read the file]\n");
                        continue;
                    }
                    text.push_str(&piton_source::index::numbered(&file_text, symbol.line, symbol.end_line));
                    text.push('\n');
                    ctx.observe_part(&path, revision.clone());
                    if !observed.iter().any(|(p, _): &(String, String)| p == &outline.file) {
                        observed.push((outline.file.clone(), revision));
                    }
                }
            }
            if found.is_empty() {
                text = format!("No definition of `{name}` found. The index knows definitions in Rust, TypeScript, JavaScript, Python and Go, and a line scan elsewhere; try search.\n");
            }
            if arg_bool(input, "references").unwrap_or(false) {
                let (references, truncated) = ctx.index.references(name, scope.as_deref(), 100);
                let references: Vec<_> = references.into_iter().filter(|r| !ctx.hides(&r.file)).collect();
                text.push_str(&format!("\nUses ({}{}):\n", references.len(), if truncated { "+" } else { "" }));
                for reference in references {
                    let within = reference.within.map(|w| format!(" in {w}")).unwrap_or_default();
                    text.push_str(&format!("{}:{} [{}{within}] {}\n", reference.file, reference.line, reference.kind, reference.text.trim()));
                }
            }
            if arg_bool(input, "tests").unwrap_or(false) {
                let tests: Vec<_> = ctx.index.tests_for(name, scope.as_deref(), 30).into_iter().filter(|(file, _)| !ctx.hides(file)).collect();
                text.push_str(&format!("\nTests that mention it ({}):\n", tests.len()));
                for (file, test) in &tests {
                    text.push_str(&format!("{file}:{}-{} {}\n", test.line, test.end_line, test.qualified()));
                }
                if tests.is_empty() {
                    text.push_str("none found by the index; search the test directories if the project keeps tests apart.\n");
                }
            }
            ToolOutput { content: ctx.finish_text(&text), summary: format!("find_symbol {name} ({} found)", found.len()), observed, ..Default::default() }
        })
    }
}

/// The one tool that changes files. Each call is a change set: all its
/// operations apply, or none.
pub struct Edit;

fn ops(ctx: &ToolContext, input: &Value) -> Result<Vec<Op>, String> {
    let list = input.get("changes").and_then(Value::as_array).ok_or("`changes` must be a list of operations")?;
    if list.is_empty() {
        return Err("`changes` is empty".into());
    }
    let mut out = Vec::new();
    for change in list {
        let path = arg(change, "path").ok_or("each change needs a `path`")?;
        let path = ctx.resolve(path)?;
        let kind = arg(change, "op").unwrap_or(if change.get("old").is_some() { "replace" } else { "write" });
        out.push(match kind {
            "replace" => Op::Replace {
                path,
                old: arg(change, "old").ok_or("a replace needs `old`")?.to_string(),
                new: arg(change, "new").ok_or("a replace needs `new`")?.to_string(),
                all: arg_bool(change, "all").unwrap_or(false),
            },
            "write" => Op::Write { path, content: arg(change, "content").ok_or("a write needs `content`")?.to_string() },
            "delete" => Op::Delete { path },
            other => return Err(format!("unknown op `{other}`; use replace, write or delete")),
        });
    }
    Ok(out)
}

impl Tool for Edit {
    fn spec(&self) -> ToolSpec {
        spec(
            "edit",
            "Change files. `changes` is a list of operations on one or more files; they apply together, or nothing changes. Put all the changes of one step in one call. Operations: `replace` swaps `old` for `new` (`old` must match exactly once, or set `all`; include enough unchanged lines to make it unique); `write` gives the whole content of a new file or a full rewrite; `delete` removes a file. This is the only way to create a file; there is no write or create tool: {\"changes\": [{\"op\": \"write\", \"path\": \"src/new.rs\", \"content\": \"...\"}]}. A write can name `draft` in place of `content` to apply a draft that the harness kept from a refused call. An existing file needs a current read first (read, or find_symbol with source; `write` needs a read of the whole file). If the file changed after that read, the edit is refused. The result shows the changed lines as they are now.",
            json!({"type": "object", "properties": {"changes": {"type": "array", "items": {"type": "object", "properties": {
                "op": {"type": "string", "enum": ["replace", "write", "delete"]},
                "path": {"type": "string", "description": "The file, relative to the project root."},
                "old": {"type": "string", "description": "For replace: the exact current text, with its indentation."},
                "new": {"type": "string", "description": "For replace: the text that goes in its place."},
                "all": {"type": "boolean", "description": "For replace: replace each match, not exactly one."},
                "content": {"type": "string", "description": "For write: the whole file."},
                "draft": {"type": "string", "description": "For write, in place of content: the id of a draft that the harness kept, such as d1."}},
                "required": ["op", "path"]}}},
                "required": ["changes"]}),
        )
    }

    fn read_only(&self) -> bool {
        false
    }

    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        let ops = ops(ctx, input)?;
        let paths: Vec<String> = ops.iter().map(|op| ctx.display(op.path())).collect();
        let outside = ops.iter().any(|op| ctx.is_outside(op.path()));
        let sensitive = ops.iter().any(|op| is_sensitive(&op.path().to_string_lossy()));
        Ok(Some(Action::Edit { paths, outside, sensitive }))
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let ops = match ops(ctx, input) {
                Ok(ops) => ops,
                Err(error) => return ToolOutput::error("edit", error),
            };
            let expected = {
                let seen = ctx.seen.lock().unwrap();
                ops.iter().filter_map(|op| seen.get(op.path()).map(|rev| (op.path().to_path_buf(), rev.clone()))).collect()
            };
            // A write replaces the whole file: a read of a part is not
            // enough for it.
            {
                let partial = ctx.partial.lock().unwrap();
                for op in &ops {
                    if let Op::Write { path, .. } = op {
                        if path.is_file() && partial.contains(path) {
                            return ToolOutput::error(
                                "edit refused",
                                format!("Nothing was changed. You saw only a part of {}; read the whole file before a `write` replaces it, or use `replace`.", ctx.display(path)),
                            );
                        }
                    }
                }
            }
            let redacted_old = ops.iter().any(|op| matches!(op, Op::Replace { old, .. } if old.contains("[REDACTED]")));
            let set = ChangeSet { ops, expected, require_observation: true };
            let plan = match edit::plan(&ctx.root, &set) {
                Ok(plan) => plan,
                Err(error) => {
                    let hint = if redacted_old {
                        " The `old` text holds [REDACTED], which the harness put in the output in place of a credential; the file has the real value. Choose `old` text without it."
                    } else {
                        ""
                    };
                    // piton: InstructionLibrary.tools
                    // A stale edit gets the facts: which read, and which
                    // lines changed since.
                    let message = error.to_string();
                    if message.contains("changed after it was last read") {
                        let stale = set.ops.iter().map(|op| op.path().to_path_buf()).find(|p| {
                            let seen = ctx.seen.lock().unwrap();
                            seen.get(p).is_some_and(|rev| *rev != std::fs::read(p).ok().map(|b| piton_source::revision(&b)))
                        });
                        if let Some(path) = stale {
                            let mut out = ToolOutput::error("edit refused", stale_report(ctx, &path));
                            out.event = Some(("stale-edit".into(), ctx.display(&path)));
                            return out;
                        }
                    }
                    return ToolOutput::error("edit refused", format!("Nothing was changed. {message}{hint}"));
                }
            };
            match edit::apply(&plan) {
                Ok(changes) => {
                    let mut text = String::new();
                    let mut observed = Vec::new();
                    for change in &changes {
                        let action = crate::render_title(change.action);
                        text.push_str(&format!("{action} {} (+{} -{}).\n", change.path, change.added, change.removed));
                        let absolute = ctx.root.join(&change.path);
                        let revision = change.after_revision.clone();
                        ctx.observe(&absolute, revision.clone());
                        observed.push((change.path.clone(), revision.unwrap_or_else(|| "deleted".into())));
                    }
                    if ctx.edit_context {
                        for change in changes.iter().filter(|c| c.action == "modified") {
                            let Ok(after) = std::fs::read_to_string(ctx.root.join(&change.path)) else { continue };
                            text.push_str(&current_source(&change.path, &change.diff, &after, changes.len() == 1));
                        }
                    }
                    if changes.is_empty() {
                        text = "No file changed.".into();
                    }
                    let summary = format!("edit {}", changes.iter().map(|c| c.path.as_str()).collect::<Vec<_>>().join(", "));
                    ToolOutput { content: ctx.finish_text(text.trim_end()), summary, observed, changes, ..Default::default() }
                }
                Err(error) => ToolOutput::error("edit failed", error.to_string()),
            }
        })
    }
}

/// The facts of a stale edit: the read that the edit relied on, and the
/// lines that differ from it now.
fn stale_report(ctx: &ToolContext, path: &std::path::Path) -> String {
    let shown = ctx.display(path);
    let recall = ctx.recall.lock().unwrap();
    let read = recall.iter().filter(|(_, r)| r.paths.iter().any(|p| *p == shown)).max_by_key(|(id, _)| id.trim_start_matches('r').parse::<u64>().unwrap_or(0));
    let mut text = match read {
        Some((id, _)) => format!("Edit refused. {shown} changed after read {id}. Nothing was written."),
        None => format!("Edit refused. {shown} changed after your last read. Nothing was written."),
    };
    let Some((_, read)) = read else { return text };
    let Ok(now) = std::fs::read_to_string(path) else { return text };
    let now: Vec<&str> = now.lines().collect();
    let mut changed = Vec::new();
    for line in read.text.lines() {
        let mut trimmed = line.trim_start();
        if trimmed.starts_with("[r") {
            trimmed = trimmed.split_once("] ").map(|(_, rest)| rest).unwrap_or(trimmed);
        }
        let Some((number, rest)) = trimmed.split_once("  ") else { continue };
        let Ok(number) = number.trim().parse::<usize>() else { continue };
        if number == 0 {
            continue;
        }
        let current = now.get(number - 1).copied();
        if current != Some(rest) {
            changed.push(format!("{number}: {}", current.unwrap_or("(the file ends before this line)")));
        }
    }
    if changed.len() > 8 {
        let more = changed.len() - 8;
        changed.truncate(8);
        changed.push(format!("and {more} more lines"));
    }
    if !changed.is_empty() {
        text.push_str(&format!("\nLines that differ from that read now:\n{}", changed.join("\n")));
    }
    text
}

/// The changed lines of a file after an edit, with line numbers. They
/// come from the hunks of the diff. Thus the model sees the result
/// and does not read the file again to check it.
fn current_source(path: &str, diff: &str, after: &str, only: bool) -> String {
    let lines: Vec<&str> = after.lines().collect();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for header in diff.lines().filter(|l| l.starts_with("@@")) {
        // @@ -a,b +c,d @@
        let Some(new) = header.split_whitespace().find(|w| w.starts_with('+')) else { continue };
        let mut parts = new[1..].split(',');
        let start: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
        let count: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
        if count == 0 {
            continue;
        }
        let range = (start.max(1), (start + count - 1).min(lines.len()));
        match ranges.last_mut() {
            Some(last) if range.0 <= last.1 + 2 => last.1 = last.1.max(range.1),
            _ => ranges.push(range),
        }
    }
    let budget = if only { 80 } else { 40 };
    let mut out = String::new();
    let mut shown = 0;
    for (start, end) in ranges {
        if shown >= budget {
            out.push_str(&format!("\n[more changed lines in {path}; read the file to see them]\n"));
            break;
        }
        let end = end.min(start + (budget - shown) - 1);
        let dash = if start == end { format!("line {start}") } else { format!("lines {start}–{end}") };
        out.push_str(&format!("\nCurrent source of {path}, {dash}:\n"));
        out.push_str(&piton_source::index::numbered(after, start, end));
        out.push('\n');
        shown += end + 1 - start;
    }
    out
}
