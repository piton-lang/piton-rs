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

/// A tool of the workflow. The agent runs it, not this type: it needs the
/// state of the turn. The type gives the definition.
pub struct Workflow {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
}

impl Workflow {
    /// The handoff of specification changes.
    pub fn transition() -> Workflow {
        Workflow {
            name: crate::workflow::TRANSITION,
            description: "Give the work to the implementation. Call it when the specification expresses the requested behaviour. The scope is the declarations that this request changed, with what they affect. Other outstanding declarations, from earlier requests, join only when you name them in `outstanding`, or give [\"all\"] when the user asks for all outstanding work. A resume of interrupted work needs no edit: name the declarations. The harness checks that the specification compiles and gives the implementer a new context whose task is that resolved specification. The implementer does not see this conversation. The result tells what the implementation did: what it implemented, the files changed, the checks and how many other declarations stay outstanding. The call is refused when the scope is empty.",
            schema: || serde_json::json!({"type": "object", "properties": {
                "outstanding": {"type": "array", "items": {"type": "string"}, "description": "Outstanding declarations from earlier work to include, by name or key, or [\"all\"] for all outstanding work. Unconfirmed declarations join by name, or with [\"unconfirmed\"]. Leave it out for only the changes of this request."},
                "constraints": {"type": "array", "description": "Each explicit durable constraint of the user, such as a platform, a language, a framework, a format or an exclusion, with the declaration that holds it. Required for the first work of a project; an empty list says that the user gave none.", "items": {"type": "object", "properties": {
                    "constraint": {"type": "string", "description": "The constraint, in the words of the user."},
                    "declaration": {"type": "string", "description": "The declaration or the property that holds it, such as Application.platform."},
                    "value": {"type": "string", "description": "The required value, in words that the resolved declaration states and does not deny, such as Rust. Required for a durable constraint."},
                    "durable": {"type": "boolean", "description": "false when a technology that the user named is no constraint of the product. A choice that the user stated explicitly stays, unless the user answered your question about it."},
                    "why": {"type": "string", "description": "With durable false: the reason in words. The user sees it."}},
                    "required": ["constraint"]}}}}),
        }
    }

    /// The repair of code against an unchanged specification.
    pub fn repair() -> Workflow {
        Workflow {
            name: crate::workflow::REPAIR,
            description: "Ask the user to approve a repair: code that contradicts the unchanged specification. Name the declarations that the code must obey, and describe the defect as the implementer must see it (what happens, and what the specification requires). The user approves each repair. Use begin_implementation instead for each change of intended behaviour.",
            schema: || serde_json::json!({"type": "object", "properties": {
                "declarations": {"type": "array", "items": {"type": "string"}, "description": "The declarations that the code contradicts: names (Task), properties (Task.priority) or keys (spec/tasks.pi#Task)."},
                "defect": {"type": "string", "description": "The defect: what the code does, and what the declarations require."}},
                "required": ["declarations", "defect"]}),
        }
    }

    /// The return of the work to the specification.
    pub fn back() -> Workflow {
        Workflow {
            name: crate::workflow::RETURN,
            description: "Stop the implementation and give the work back to the specification author. Kind problem: the specification is incomplete, contradictory or not feasible for this task. Kind improvement: the specification lacks a structure that the implementation needs, such as values that several components repeat, configuration inside prose, or data that would replace duplicated constants. Describe what to answer or structure, and what you found in the code. Changes that you made stay, and the next handoff includes the unfinished work. Do not use it for routine engineering decisions, trivial literals or private details; decide those yourself.",
            schema: || serde_json::json!({"type": "object", "properties": {
                "kind": {"type": "string", "enum": ["problem", "improvement"], "default": "problem", "description": "problem: the specification must answer or correct something. improvement: the specification should structure something that the code needs."},
                "description": {"type": "string", "description": "What the specification must answer, correct or structure, and where the code uses it."}},
                "required": ["description"]}),
        }
    }
}

impl Tool for Workflow {
    fn spec(&self) -> ToolSpec {
        ToolSpec { name: self.name.into(), description: self.description.into(), schema: (self.schema)() }
    }

    fn read_only(&self) -> bool {
        false
    }

    fn action(&self, _ctx: &ToolContext, _input: &Value) -> Result<Option<Action>, String> {
        Ok(None)
    }

    fn run<'a>(&'a self, _ctx: &'a ToolContext, _input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move { ToolOutput::error(self.name, "the specification-driven workflow is off in this profile") })
    }
}

/// A tool that the harness handles itself, such as `set_execution_brief`
/// or `submit_review`. The type gives only the definition.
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
