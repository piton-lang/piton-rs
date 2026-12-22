//! The Piton tools. They are the same tools that the MCP server offers;
//! this adapter only runs them off the async thread.

use serde_json::Value;

use super::{Tool, ToolContext, ToolOutput};
use crate::permissions::Action;
use crate::provider::{BoxFuture, ToolSpec};
use piton_source::process::Cancel;

pub struct PitonTool {
    pub definition: piton_dev::tools::ToolDef,
}

impl Tool for PitonTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.definition.name.into(),
            description: self.definition.description.into(),
            schema: self.definition.schema.clone(),
        }
    }

    fn read_only(&self) -> bool {
        self.definition.read_only
    }

    fn action(&self, _ctx: &ToolContext, _input: &Value) -> Result<Option<Action>, String> {
        Ok((!self.definition.read_only).then_some(Action::Acknowledge))
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let Some(tools) = ctx.piton.clone() else {
                return ToolOutput::error(self.definition.name, "this project has no Piton specifications");
            };
            let name = self.definition.name;
            let mut input = input.clone();
            let summary = summary(name, &input);
            let mut notes = String::new();
            // Source excerpts would pass around the deny_read filter.
            if name == "piton_context" && !ctx.deny_read.is_empty() && input.get("source").and_then(Value::as_bool) == Some(true) {
                input["source"] = Value::Bool(false);
                notes.push_str("\n[Source excerpts are off because the configuration has a deny_read list; read the files with read.]");
            }
            let targets: Vec<String> = match name {
                "piton_query" | "piton_relations" | "piton_associations" => input.get("target").and_then(Value::as_str).map(|t| vec![t.to_string()]).unwrap_or_default(),
                "piton_context" => input.get("targets").and_then(Value::as_array).map(|t| t.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
                _ => Vec::new(),
            };
            let result = tokio::task::spawn_blocking(move || tools.call(name, &input)).await;
            match result {
                Ok(Ok(text)) => {
                    let mut text = text;
                    if matches!(name, "piton_query" | "piton_context") {
                        text.push_str(&landmarks(ctx, &targets));
                    }
                    text.push_str(&notes);
                    ToolOutput::ok(summary, ctx.finish_text(&text))
                }
                Ok(Err(text)) => ToolOutput::error(summary, text),
                Err(error) => ToolOutput::error(summary, error.to_string()),
            }
        })
    }
}

/// A tool that the harness handles itself, such as `note`. The
/// type gives only the definition.
pub struct Harnessed(pub fn() -> ToolSpec);

impl Tool for Harnessed {
    fn spec(&self) -> ToolSpec {
        (self.0)()
    }

    fn read_only(&self) -> bool {
        false
    }

    fn run<'a>(&'a self, _ctx: &'a ToolContext, _input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move { ToolOutput::error(self.spec().name, "the specification-driven workflow is off in this profile") })
    }
}

fn summary(name: &str, input: &Value) -> String {
    let detail = ["target", "query", "file", "from"]
        .iter()
        .find_map(|key| input.get(*key).and_then(Value::as_str))
        .map(str::to_string)
        .or_else(|| input.get("targets").and_then(Value::as_array).map(|t| t.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")))
        .unwrap_or_default();
    format!("{name} {detail}").trim().to_string()
}

/// The landmarks of declarations: comments such as
/// `// piton: GlassMaterial.Refraction` in the code. A plain search finds
/// them; no index keeps them. They are hints, not bindings.
pub fn landmarks(ctx: &ToolContext, targets: &[String]) -> String {
    let names: Vec<String> = targets
        .iter()
        .map(|t| t.rsplit('#').next().unwrap_or(t))
        .map(|t| t.split('.').next().unwrap_or(t).to_string())
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
        .take(6)
        .collect();
    if names.is_empty() {
        return String::new();
    }
    let alternatives = names.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|");
    let search = piton_source::search::Search {
        pattern: format!(r"piton:\s*(?:{alternatives})\b"),
        regex: true,
        case_sensitive: true,
        glob: None,
        context: 0,
        max_matches: 20,
        max_per_file: 5,
    };
    let Ok(found) = search.run(&ctx.root, &ctx.root) else { return String::new() };
    let hits: Vec<_> = found.matches.iter().filter(|m| !m.file.ends_with(".pi") && !ctx.hides(&m.file)).collect();
    if hits.is_empty() {
        return format!("\n\nNo code landmarks (`piton: {}`) found.", names.join("`, `piton: "));
    }
    let mut out = String::from("\n\nCode landmarks (comments that name the declaration; read the code around each):\n");
    for hit in hits {
        out.push_str(&format!("{}:{}: {}\n", hit.file, hit.line, hit.text.trim()));
    }
    out
}
