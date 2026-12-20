//! The delivery of tree items outside the library: declarations, files,
//! documents, skills and dependencies.
//!
//! piton: KnowledgeTree.delivery
//!
//! Each source has one form that serves a first step. The same form answers
//! guidance_query.

use std::collections::BTreeSet;

use serde_json::json;

use crate::selector::Discovery;
use crate::tools::ToolContext;
use crate::tree::{Found, Item, Source, Tree};
use crate::usage::estimate_tokens;

/// The share of a message for the chosen items, in tokens.
const SHARE: u64 = 7_000;

/// The most tokens of one item in a message.
const ITEM: u64 = 2_500;

/// The most tokens of a source file that comes whole.
const SMALL: u64 = 1_500;

/// The start of the block with the chosen items of the project.
pub const CHOSEN_ITEMS: &str = "[Harness: items of the project that the selection chose for this work.]";

/// An item in the form that its source has.
pub struct Reading {
    pub text: String,
    /// What the form is, such as `whole` or `outline`.
    pub form: &'static str,
    /// The file that the text shows whole, with its revision.
    pub file: Option<(std::path::PathBuf, String)>,
}

impl Reading {
    fn new(text: String, form: &'static str) -> Reading {
        Reading { text, form, file: None }
    }

    /// Records that the agent saw a whole file, as the read tool does.
    pub fn seen(&self, ctx: &ToolContext) {
        if let Some((path, revision)) = &self.file {
            ctx.observe(path, Some(revision.clone()));
        }
    }
}

/// The tool that reads an item.
pub fn reader(item: &Item) -> String {
    match item.source {
        Source::Knowledge => format!("guidance_query {}", item.target),
        Source::Specification => format!("piton_query {}", item.target),
        Source::Code | Source::Document => format!("read {}", item.target),
        Source::Skill => format!("load_skill {}", item.target),
        Source::Dependency => format!("docs {}", item.target),
    }
}

/// Reads an item now. A large one comes in a shorter form.
pub fn read(ctx: &ToolContext, item: &Item, limit: u64) -> Result<Reading, String> {
    let fits = |text: &str| estimate_tokens(text) <= limit;
    // The rules of the read tool decide which file an agent can see.
    let path = || ctx.resolve(&item.target);
    let file = || path().and_then(|p| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", item.target)));
    let whole = |text: &str, shown: String| -> Result<Reading, String> { Ok(Reading { text: shown, form: "whole", file: Some((path()?, piton_source::revision(text.as_bytes()))) }) };
    let reading = match item.source {
        Source::Knowledge => return Err(format!("{} is guidance", item.id)),
        Source::Specification => {
            let tools = ctx.piton.as_ref().ok_or("the project has no specification")?;
            let text = tools.call("piton_query", &json!({"target": item.target}))?;
            if fits(&text) { Reading::new(text, "whole") } else { Reading::new(item.sentence.clone(), "too large to show") }
        }
        Source::Code => {
            let source = file()?;
            let numbered = piton_source::index::numbered(&source, 1, source.lines().count().max(1));
            if estimate_tokens(&numbered) <= limit.min(SMALL) {
                return whole(&source, ctx.finish_text(&numbered));
            }
            let outline = ctx.index.outline(std::path::Path::new(&item.target))?;
            let symbols = |tests: bool| outline.symbols.iter().filter(|s| tests || !s.is_test).map(|s| format!("{}-{} {} {}\n", s.line, s.end_line, s.kind, s.signature)).collect::<String>();
            let lead = format!("{}\n{} lines of {}\n", item.sentence, outline.lines, outline.language.name());
            let mut text = format!("{lead}{}", symbols(false));
            if !fits(&text) {
                let kept: String = outline.symbols.iter().filter(|s| s.parent.is_none() && !s.is_test).take(60).map(|s| format!("{}-{} {} {}\n", s.line, s.end_line, s.kind, s.name)).collect();
                text = format!("{lead}Top definitions:\n{kept}");
            }
            Reading::new(text, "outline with line numbers")
        }
        Source::Document => {
            let text = file()?;
            if fits(&text) {
                let shown = ctx.finish_text(&text);
                return whole(&text, shown);
            } else {
                let headings: String = text.lines().enumerate().filter(|(_, l)| l.starts_with('#')).take(60).map(|(i, l)| format!("{}: {l}\n", i + 1)).collect();
                Reading::new(format!("{}\n{headings}", item.sentence), "headings with line numbers")
            }
        }
        Source::Skill => {
            let skill = ctx.skills.iter().find(|s| s.name == item.target).ok_or_else(|| format!("no skill {}", item.target))?;
            let text = std::fs::read_to_string(&skill.path).map_err(|e| e.to_string())?;
            if fits(&text) { Reading::new(text, "whole") } else { Reading::new(item.sentence.clone(), "its description only: load it before the work") }
        }
        Source::Dependency => Reading::new(crate::tools::docs::run(&ctx.root, &json!({"package": item.target}))?.1, "the place of its source and documentation"),
    };
    Ok(Reading { text: ctx.finish_text(reading.text.trim_end()), ..reading })
}

/// The block of the chosen items for a role. `skip` names declarations that
/// the work holds already.
// piton: KnowledgeTree.delivery
pub fn block(ctx: &ToolContext, tree: &Tree, found: &Discovery, skip: &BTreeSet<String>) -> Option<String> {
    let library = ctx.library();
    let mut out = String::new();
    let mut named: Vec<String> = Vec::new();
    let mut used = 0;
    for choice in &found.project {
        let Some(Found::Item(item)) = tree.get(&choice.name) else { continue };
        if skip.contains(&item.target) {
            continue;
        }
        let Ok(mut reading) = read(ctx, item, ITEM) else { continue };
        // A shorter form still shows where to read.
        if used + estimate_tokens(&reading.text) > SHARE && reading.file.is_some() {
            match read(ctx, item, 400) {
                Ok(shorter) => reading = shorter,
                Err(_) => continue,
            }
        }
        let size = estimate_tokens(&reading.text);
        if used + size > SHARE {
            named.push(format!("- {}: {} reads it. {}\n", item.id, reader(item), item.sentence));
            continue;
        }
        used += size;
        reading.seen(ctx);
        out.push_str(&format!("## {} ({})\n\n{}\n\n", item.id, reading.form, reading.text));
    }
    // The contents of a branch of the project. The library gives its own.
    for name in found.overview.iter().filter(|n| *n != crate::guidance::ALL && library.get(n).is_none()) {
        if let Some(text) = tree.contents(name) {
            out.push_str(&format!("## Contents of {text}\n"));
        }
    }
    if !named.is_empty() {
        out.push_str(&format!("## Chosen too, not shown\n\n{}", named.concat()));
    }
    if out.is_empty() {
        return None;
    }
    let rule = library.get("SelectionOutcome").and_then(|e| e.properties.iter().find(|(k, _)| k == "project")).and_then(|(_, v)| v.as_str()).unwrap_or_default().to_string();
    Some(format!("{CHOSEN_ITEMS}\n\n{}\n\n{}", rule.trim(), out.trim_end()))
}
