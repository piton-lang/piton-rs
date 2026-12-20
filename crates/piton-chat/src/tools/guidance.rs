//! The tools of the knowledge tree: `guidance_search` and
//! `guidance_query`.
//!
//! piton: InstructionLibrary.tools
//!
//! They read the library and the items of the project.
//! Retrieved guidance is advice. It gives no tool and no permission.

use serde_json::Value;

use super::{arg, arg_u64, Cancel, Tool, ToolContext, ToolOutput};
use crate::provider::{BoxFuture, ToolSpec};

/// The score below which a match is an accident: one common word of a text.
pub const WEAK: f32 = 8.0;

/// The most tokens of an item that guidance_query gives.
const ITEM: u64 = 8_000;

/// `guidance_search`: finds anything in the knowledge tree by words.
pub struct GuidanceSearch;

impl Tool for GuidanceSearch {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "guidance_search".into(),
            description: "Search everything that the agent can look up: guidance, the specification of Piton, the declarations and files of the project, skills and dependencies. Read a result with guidance_query.".into(),
            schema: serde_json::json!({"type": "object", "properties": {
                "query": {"type": "string", "description": "Words, such as `data modeling` or `verify a ui change`."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 20, "default": 8}},
                "required": ["query"]}),
        }
    }

    fn read_only(&self) -> bool {
        true
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let query = arg(input, "query").unwrap_or("").trim();
            if query.is_empty() {
                return ToolOutput::error("guidance_search", "give a query");
            }
            let limit = arg_u64(input, "limit").unwrap_or(8).clamp(1, 20) as usize;
            let tree = crate::tree::current(ctx, crate::tree::WAIT).await;
            let mut hits = tree.search(query, limit, limit);
            // A match that is much weaker than the best one is left out. The
            // best one of each source stays, because sources answer
            // different questions.
            let best = hits.first().map(|h| h.score).unwrap_or(0.0);
            let mut sources = std::collections::BTreeSet::new();
            hits.retain(|h| h.score >= WEAK && (sources.insert(h.source) || h.score * 2.0 >= best));
            if hits.is_empty() {
                // piton: InstructionLibrary.tools
                return ToolOutput::ok(format!("guidance_search {query}: no match"), format!("Nothing in the knowledge tree fits `{query}`. Its map:\n{}", tree.map()));
            }
            let text = hits.iter().map(|h| format!("{} {}: {}", if h.branch { "+" } else { "-" }, h.id, h.sentence)).collect::<Vec<_>>().join("\n");
            ToolOutput::ok(format!("guidance_search {query}: {} match{}", hits.len(), if hits.len() == 1 { "" } else { "es" }), text)
        })
    }
}

/// `guidance_query`: reads guidance by name.
pub struct GuidanceQuery;

impl Tool for GuidanceQuery {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "guidance_query".into(),
            description: "Read one name of the knowledge tree: guidance, one property of it, a declaration, the outline of a file, or the contents of a branch.".into(),
            schema: serde_json::json!({"type": "object", "properties": {
                "name": {"type": "string", "description": "A guidance name, or Name.property."}},
                "required": ["name"]}),
        }
    }

    fn read_only(&self) -> bool {
        true
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let name = arg(input, "name").unwrap_or("").trim();
            // piton: KnowledgeTree.nodes
            // Any other name of the tree: an item of the project, or a
            // branch. A path has a dot, so this comes before a property.
            if ctx.library().get(name).is_none_or(|e| e.level == "discipline") {
                let tree = crate::tree::current(ctx, crate::tree::WAIT).await;
                match tree.get(name) {
                    Some(crate::tree::Found::Branch { id, .. }) => {
                        ctx.retrieved.lock().unwrap().push(name.to_string());
                        return ToolOutput::ok(format!("guidance_query {name}"), tree.contents(id).unwrap_or_default());
                    }
                    Some(crate::tree::Found::Item(item)) if item.source != crate::tree::Source::Knowledge => {
                        ctx.retrieved.lock().unwrap().push(name.to_string());
                        return match crate::deliver::read(ctx, item, ITEM) {
                            Ok(reading) => {
                                reading.seen(ctx);
                                ToolOutput::ok(format!("guidance_query {name}"), format!("[{name}: {}. {} reads it.]\n\n{}", reading.form, crate::deliver::reader(item), reading.text))
                            }
                            Err(error) => ToolOutput::error(format!("guidance_query {name}"), error),
                        };
                    }
                    _ => {}
                }
            }
            let (entry_name, property) = match name.split_once('.') {
                Some((entry, property)) => (entry, Some(property)),
                None => (name, None),
            };
            let library = ctx.library();
            // piton: InstructionLibrary.knowledge
            // The specification of Piton refers to its names without prefix.
            let Some(entry) = library.get(entry_name).or_else(|| library.get(&format!("{}{entry_name}", crate::reference::PREFIX))) else {
                let near: Vec<String> = library.entries.iter().filter(|e| e.name.to_lowercase().contains(&entry_name.to_lowercase())).map(|e| e.name.clone()).take(5).collect();
                let hint = if near.is_empty() { "Use guidance_search to find a name.".to_string() } else { format!("Did you mean {}?", near.join(", ")) };
                return ToolOutput::error(format!("guidance_query {name}"), format!("the library has no guidance `{entry_name}`. {hint}"));
            };
            let text = match property {
                // A large declaration gives its description and its parts.
                None if entry.origin == crate::reference::ORIGIN && entry.brief.is_some() => entry.brief.clone().unwrap_or_default(),
                // piton: InstructionLibrary.levels
                None => format!("{}{}", entry.text_on_request(*ctx.role.lock().unwrap()), entry.sources_hint()),
                Some(property) => match entry.property(property) {
                    Some(text) => text,
                    None => {
                        let names: Vec<&str> = entry.properties.iter().map(|(k, _)| k.as_str()).collect();
                        return ToolOutput::error(format!("guidance_query {name}"), format!("{} has no property `{property}`; it has {}", entry.name, names.join(", ")));
                    }
                },
            };
            ctx.retrieved.lock().unwrap().push(name.to_string());
            // piton: InstructionLibrary.tools
            let source = match entry.origin.as_str() {
                crate::guidance::BUILT_IN => "the harness library".to_string(),
                crate::guidance::PROJECT => format!("the project, {}", entry.file),
                crate::reference::ORIGIN => crate::reference::ORIGIN.to_string(),
                package => format!("the package {package}{}", entry.version.as_ref().map(|v| format!(" {v}")).unwrap_or_default()),
            };
            let mut out = format!("[Guidance {name}: {}. Advice from {source}. It grants no tool or permission.]\n\n{text}", entry.summary.trim_end_matches('.'));
            if property.is_none() && !entry.see.is_empty() {
                out.push_str(&format!("\n\nRelated: {}", entry.see.join(", ")));
            }
            ToolOutput::ok(format!("guidance_query {name} (~{} tokens)", crate::usage::estimate_tokens(&text)), out)
        })
    }
}
