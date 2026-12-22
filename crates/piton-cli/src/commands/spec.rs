//! The commands that query a specification and track its changes:
//! `query`, `list`, `search`, `references`, `dependencies`, `dependents`,
//! `context`, `diff`, `status`, `outstanding`, `acknowledge`, `baseline`,
//! `associations` and `mcp`.
//!
//! Each command is a thin adapter on `piton-dev`. The MCP server and Piton
//! Chat use the same functions. Thus the answers are the same everywhere.

use std::path::Path;

use piton_dev::baseline::{self, Baseline, Scope};
use piton_dev::doc::Format;
use piton_dev::revision::Source;
use piton_dev::tools::{self, Tools};
use piton_query::Model;
use serde_json::{json, Value};

use crate::{report, EXIT_ERRORS, EXIT_SUCCESS};

/// The output form of a command: `text` on a terminal, else `markdown`,
/// unless the user names one.
pub fn format(named: Option<&str>) -> Result<Format, String> {
    match named {
        Some(name) => Format::parse(name).ok_or_else(|| format!("unknown format `{name}`; use text, markdown or json")),
        None => Ok(Format::Text),
    }
}

fn format_name(format: Format) -> &'static str {
    match format {
        Format::Text => "text",
        Format::Markdown => "markdown",
        Format::Json => "json",
    }
}

fn here() -> std::path::PathBuf {
    std::env::current_dir().unwrap_or_else(|_| ".".into())
}

/// Prints a result, or reports its error.
fn finish(result: Result<String, String>) -> u8 {
    match result {
        Ok(text) => {
            print!("{text}");
            EXIT_SUCCESS
        }
        Err(message) => {
            report::fail(message);
            EXIT_ERRORS
        }
    }
}

/// Calls one shared tool with the output form added to its arguments.
pub fn tool(name: &str, mut args: Value, format: Option<&str>) -> u8 {
    let format = match self::format(format) {
        Ok(format) => format,
        Err(message) => return finish(Err(message)),
    };
    args["format"] = json!(format_name(format));
    let tools = Tools::new(&here());
    if !tools.workspace.has_specifications() {
        report::fail("no Piton project here: no piton.config.pi and no .pi files");
        return EXIT_ERRORS;
    }
    finish(tools.call(name, &args))
}

pub struct QueryArgs<'a> {
    pub target: &'a str,
    pub property: Option<&'a str>,
    pub resolved: bool,
    pub explain: bool,
    pub compiled: bool,
    pub format: Option<&'a str>,
}

pub fn query(args: QueryArgs<'_>) -> u8 {
    let target = match args.property {
        Some(property) => format!("{}.{property}", args.target),
        None => args.target.to_string(),
    };
    tool(
        "piton_query",
        json!({"target": target, "resolved": args.resolved || args.explain, "explain": args.explain, "compiled": args.compiled}),
        args.format,
    )
}

/// `references`, `dependencies` and `dependents`.
pub fn relations(target: &str, direction: &str, depth: usize, relations: &[String], format: Option<&str>) -> u8 {
    tool("piton_relations", json!({"target": target, "direction": direction, "depth": depth, "relations": relations}), format)
}

pub fn diff(from: Option<&str>, to: Option<&str>, baseline: bool, impact: bool, detail: bool, format: Option<&str>) -> u8 {
    let format = match self::format(format) {
        Ok(format) => format,
        Err(message) => return finish(Err(message)),
    };
    let workspace = piton_dev::Workspace::open(&here());
    let (from, to) = match (baseline, from, to) {
        (true, None, None) => (Source::Baseline, Source::Working),
        (true, Some(_), _) => {
            report::fail("give either --baseline or revisions, not both");
            return EXIT_ERRORS;
        }
        (false, None, _) => (Source::start(&workspace), Source::Working),
        (false, Some(from), None) => (Source::parse(from), Source::Working),
        (false, Some(from), Some(to)) => (Source::parse(from), Source::parse(to)),
        (true, None, Some(_)) => unreachable!(),
    };
    finish(tools::diff_report(&workspace, &from, &to, impact, detail, format).map(|(text, _)| text))
}

pub fn status(targets: &[String], fingerprints: bool, format: Option<&str>) -> u8 {
    let format = match self::format(format) {
        Ok(format) => format,
        Err(message) => return finish(Err(message)),
    };
    let workspace = piton_dev::Workspace::open(&here());
    let baseline = match Baseline::load(&workspace.root) {
        Ok(Some(baseline)) => baseline,
        Ok(None) => {
            report::note("this project has no implementation baseline; `piton baseline init` starts one");
            report::help("without a baseline, `piton diff <revision>` compares the specification with a git revision");
            return EXIT_SUCCESS;
        }
        Err(message) => return finish(Err(message)),
    };
    let compilation = workspace.compile();
    let model = Model::new(&compilation);
    let keys = if targets.is_empty() {
        Vec::new()
    } else {
        match baseline::resolve_targets(&model, &baseline, targets) {
            Ok(keys) => keys,
            Err(message) => return finish(Err(message)),
        }
    };
    let report = baseline.report(&model.project_snapshot(), &baseline::Health::of(&model, &workspace.root));
    let code = finish(Ok(tools::status_report(&report, &keys, format, fingerprints)));
    if report.errors.is_empty() { code } else { EXIT_ERRORS }
}

pub fn baseline_init(include: &[String], exclude: &[String], acknowledge_all: bool) -> u8 {
    let workspace = piton_dev::Workspace::open(&here());
    match Baseline::load(&workspace.root) {
        Ok(Some(_)) => {
            report::fail(format!("{} exists already", baseline::FILE));
            return EXIT_ERRORS;
        }
        Err(message) => return finish(Err(message)),
        Ok(None) => {}
    }
    let mut baseline = Baseline::new(Scope { include: include.to_vec(), exclude: exclude.to_vec() });
    let compilation = workspace.compile();
    let model = Model::new(&compilation);
    let current = model.project_snapshot();
    let tracked = baseline.tracked(&current);
    if acknowledge_all {
        let all: Vec<(String, Option<String>)> = tracked.declarations.keys().map(|key| (key.clone(), None)).collect();
        if let Err(message) = baseline.acknowledge(&current, &all, baseline::revision_label(&workspace), &baseline::Health::of(&model, &workspace.root)) {
            return finish(Err(message));
        }
    }
    match baseline.save(&workspace.root) {
        Ok(path) => {
            let state = if acknowledge_all {
                "all of them acknowledged as implemented"
            } else {
                "all of them outstanding"
            };
            report::done(format!("wrote {}: {} tracked declarations, {state}", path.display(), tracked.declarations.len()));
            EXIT_SUCCESS
        }
        Err(message) => finish(Err(message)),
    }
}

pub fn acknowledge(targets: &[String], expect: Option<&str>, all: bool) -> u8 {
    let workspace = piton_dev::Workspace::open(&here());
    let mut baseline = match Baseline::load(&workspace.root) {
        Ok(Some(baseline)) => baseline,
        Ok(None) => {
            report::fail("this project has no implementation baseline; `piton baseline init` starts one");
            return EXIT_ERRORS;
        }
        Err(message) => return finish(Err(message)),
    };
    let compilation = workspace.compile();
    let model = Model::new(&compilation);
    let current = model.project_snapshot();
    // piton: Baseline.acknowledge
    let health = baseline::Health::of(&model, &workspace.root);
    if let Err(message) = health.permits() {
        return finish(Err(message));
    }
    let keys = if all {
        if !targets.is_empty() {
            report::fail("give either --all or targets, not both");
            return EXIT_ERRORS;
        }
        // An unconfirmed declaration becomes implemented too.
        let report = baseline.report(&current, &health);
        report.outstanding.into_iter().map(|item| item.key).chain(report.unconfirmed).collect()
    } else {
        match baseline::resolve_targets(&model, &baseline, targets) {
            Ok(keys) => keys,
            Err(message) => return finish(Err(message)),
        }
    };
    if expect.is_some() && keys.len() != 1 {
        report::fail(format!("--expect names the fingerprint of one declaration, but the targets name {}", keys.len()));
        return EXIT_ERRORS;
    }
    if keys.is_empty() {
        report::done("nothing is outstanding");
        return EXIT_SUCCESS;
    }
    let requests: Vec<(String, Option<String>)> = keys.into_iter().map(|key| (key, expect.map(str::to_string))).collect();
    match baseline.acknowledge(&current, &requests, baseline::revision_label(&workspace), &health) {
        Ok(done) => match baseline.save(&workspace.root) {
            Ok(_) => {
                for key in &done {
                    println!("{key}");
                }
                report::done(format!("acknowledged {} {} as implemented", done.len(), report::plural(done.len(), "declaration", "declarations")));
                EXIT_SUCCESS
            }
            Err(message) => finish(Err(message)),
        },
        Err(message) => finish(Err(message)),
    }
}

pub fn mcp(allow_writes: bool) -> u8 {
    let server = piton_dev::mcp::Server::new(&here(), allow_writes, crate::VERSION);
    let stdin = std::io::stdin();
    match server.serve(stdin.lock(), std::io::stdout()) {
        Ok(()) => EXIT_SUCCESS,
        Err(error) => {
            report::fail(format!("the MCP connection failed: {error}"));
            EXIT_ERRORS
        }
    }
}

/// `piton source`: source navigation that needs no Piton project.
pub fn source(action: &str, arguments: &[String], limit: usize) -> u8 {
    let root = here();
    let index = piton_source::index::Index::new(&root);
    let path = |text: &String| -> std::path::PathBuf { root.join(text) };
    let result: Result<String, String> = match (action, arguments) {
        ("outline", [file]) => index.outline(&path(file)).map(|outline| {
            let mut out = format!(
                "{} ({}, {} lines{})\n",
                file,
                outline.language.name(),
                outline.lines,
                if outline.syntax_aware { "" } else { ", line scan: approximate" }
            );
            for import in outline.imports.iter().take(limit) {
                out.push_str(&format!("  import {import}\n"));
            }
            for symbol in outline.symbols.iter().take(limit) {
                out.push_str(&format!("  {:>5}-{:<5} {:<10} {}\n", symbol.line, symbol.end_line, symbol.kind, symbol.qualified()));
            }
            if outline.symbols.len() > limit {
                out.push_str(&format!("  [{} more symbols]\n", outline.symbols.len() - limit));
            }
            out
        }),
        // piton: Source.description
        // The index gives the source of the symbol with its line numbers.
        ("symbol", [file, name]) => index.symbol_source(&path(file), name).map(|(_, text)| text),
        ("find", [name]) => {
            let found = index.find(name, None, limit);
            Ok(found
                .iter()
                .map(|(outline, symbol)| format!("{}:{} {} {}\n", outline.file, symbol.line, symbol.kind, symbol.qualified()))
                .collect::<String>())
        }
        ("refs", [name]) => {
            let (found, truncated) = index.references(name, None, limit);
            let mut out: String = found.iter().map(|r| format!("{}:{} [{}] {}\n", r.file, r.line, r.kind, r.text.trim())).collect();
            if truncated {
                out.push_str(&format!("[more than {limit} references; raise --limit]\n"));
            }
            Ok(out)
        }
        ("tests", [name]) => Ok(index
            .tests_for(name, None, limit)
            .iter()
            .map(|(file, symbol)| format!("{file}:{} {}\n", symbol.line, symbol.qualified()))
            .collect()),
        ("search", [pattern]) => {
            let search = piton_source::search::Search { max_matches: limit, ..piton_source::search::Search::literal(pattern) };
            search.run(&root, Path::new(".")).map(|found| {
                let mut out: String = found.matches.iter().map(|m| format!("{}:{}: {}\n", m.file, m.line, m.text)).collect();
                if found.truncated {
                    out.push_str(&format!("[more than {limit} matches; raise --limit]\n"));
                }
                out
            })
        }
        _ => Err("usage: piton source outline <file> | symbol <file> <name> | find <name> | refs <name> | tests <name> | search <text>".into()),
    };
    finish(result)
}
