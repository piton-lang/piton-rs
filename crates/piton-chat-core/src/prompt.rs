//! The system prompt.
//!
//! The text comes from the guidance library (see [`crate::guidance`]). Rust
//! holds only the assembly. A prompt has parts with names and sources, in
//! this order:
//!
//! 1. the core guidance of the role, in four parts that a profile can
//!    replace: `base`, `How this harness works`, `Piton` and the role (the
//!    author, the implementer or the reviewer);
//! 2. `Project`: the project card (see [`crate::card`]), or a short
//!    environment part when the profile turns the card off;
//! 3. `Guidance for this work`: the selected guidance and the catalogue;
//! 4. `Skills`: the skills that `load_skill` can load;
//! 5. project instructions: the root `AGENTS.md`, `CLAUDE.md` and
//!    `.piton/chat.md` (each text once), and the `instructions` of the
//!    project file;
//! 6. model instructions, user instructions and profile instructions;
//! 7. `Execution brief`, for the implementer and the reviewer.
//!
//! The author prompt is the same for each request of a session, so that the
//! provider can cache it. The prompts of the implementer and the reviewer
//! are assembled at each handoff and each review, and then stay the same.

use crate::config::{Config, ModelConfig};
use crate::guidance::{Library, Role, Selection, Signals};
use crate::profile::Text;
use crate::tools::ToolContext;

// piton: ChatLimits.prompt
/// The most skills that the system prompt lists. The knowledge tree has
/// each one.
const SKILLS: usize = crate::limits::PROMPT_SKILLS;

/// One part of the system prompt.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The heading, such as `Project instructions (AGENTS.md)`. The base
    /// part has no heading.
    pub name: String,
    /// Where the text comes from.
    pub source: String,
    pub text: String,
}

fn part(name: &str, source: impl Into<String>, text: impl Into<String>) -> Part {
    Part { name: name.to_string(), source: source.into(), text: text.into() }
}

/// An assembled prompt: its parts and the guidance that selection chose.
#[derive(Debug, Clone)]
pub struct Assembly {
    pub role: Role,
    pub parts: Vec<Part>,
    pub selection: Selection,
}

impl Assembly {
    pub fn text(&self) -> String {
        join(&self.parts)
    }
}

fn environment(ctx: &ToolContext) -> String {
    let mut text = format!("Project: {}\nPlatform: {} {}", ctx.root.display(), std::env::consts::OS, std::env::consts::ARCH);
    if let Some(shell) = std::env::var_os("SHELL") {
        text.push_str(&format!("\nShell for commands: sh (user shell {})", shell.to_string_lossy()));
    }
    if ctx.root.join(".git").exists() {
        text.push_str("\nThe project is a git repository.");
    }
    text
}

/// The text of a profile part. `guidance:Name` reads a declaration of the
/// library.
fn resolve(text: &Text, library: &Library) -> (String, String) {
    match text.text.trim().strip_prefix("guidance:") {
        Some(name) => match library.get(name.trim()) {
            Some(entry) => (entry.text.clone(), format!("{}, guidance {}", text.source, entry.name)),
            None => (String::new(), format!("{}: guidance {name} is not in the library", text.source)),
        },
        None => (text.text.trim_end().to_string(), text.source.clone()),
    }
}

/// The role of a context.
pub fn role_of(context: crate::workflow::Context) -> Role {
    match context {
        crate::workflow::Context::Specification => Role::Author,
        crate::workflow::Context::Implementation => Role::Implementer,
        crate::workflow::Context::Review => Role::Reviewer,
    }
}

/// Assembles the prompt of a role. `signals` adds what the harness knows
/// about the work, such as the words of a task; without it selection uses
/// the project alone.
pub fn assemble(config: &Config, ctx: &ToolContext, model_name: &str, model: &ModelConfig, role: Role, signals: Option<Signals>, brief: Option<&crate::brief::Brief>) -> Assembly {
    let harness = &config.harness;
    let library_now = ctx.library();
    let library = &*library_now;
    // With the workflow off, the agent implements, and no role part applies.
    let role = if harness.spec_first { role } else { Role::Implementer };
    let library_source = |what: &str| format!("guidance library ({}), {what}", library.source);
    let core = |part_name: &str, over: &Option<Text>| -> Option<(String, String)> {
        match over {
            Some(text) => Some(resolve(text, library)),
            None => {
                let text = library.core_text(role, part_name, harness.spec_only);
                let names: Vec<String> = library.core_in(role, part_name, harness.spec_only).iter().map(|e| e.name.clone()).collect();
                Some((text, library_source(&names.join(", "))))
            }
        }
        .filter(|(text, _)| !text.trim().is_empty())
    };
    let mut parts = Vec::new();
    if let Some((text, source)) = core("base", &harness.base) {
        parts.push(part("base", source, text));
    }
    if let Some((text, source)) = core("harness", &harness.harness) {
        parts.push(part("How this harness works", source, text));
    }
    // piton: Chat.specificationFirst
    if harness.spec_first || ctx.piton.is_some() {
        if let Some((mut text, source)) = core("piton", &harness.piton) {
            if !harness.spec_first && harness.piton.is_none() {
                if let Some(entry) = library.get("ConventionalCoding") {
                    text.push_str("\n\n");
                    text.push_str(&entry.text);
                }
            }
            parts.push(part("Piton", source, text));
        }
    }
    if harness.spec_first {
        let (name, over) = match role {
            Role::Author => ("Your role: the specification author", &harness.specification),
            Role::Implementer => ("Your role: the implementer", &harness.implementation),
            Role::Reviewer => ("Your role: the independent reviewer", &harness.reviewer),
        };
        if let Some((text, source)) = core("role", over) {
            parts.push(part(name, source, text));
        }
    }
    if harness.project_card {
        let facts = ctx.facts();
        let text = crate::card::card(&ctx.root, facts, ctx.piton.is_some(), &ctx.instructions.summary());
        parts.push(part("Project", "generated from the repository at session start", text));
    } else {
        parts.push(part("Environment", "generated", environment(ctx)));
    }
    let mut signals = signals.unwrap_or_else(|| Signals::project(role, ctx, &model.id));
    signals.role = role;
    let selection = library.select(&signals);
    let selected = library.selected_text(&selection);
    if !selected.is_empty() {
        let names = selection.names();
        let what = if names.is_empty() { "the catalogue".to_string() } else { format!("selected {}", names.join(", ")) };
        parts.push(part("Guidance for this work", library_source(&what), selected));
    }
    if !ctx.skills.is_empty() {
        let mut text = String::from("Call load_skill to read a skill when the task needs it.\n");
        for skill in ctx.skills.iter().take(SKILLS) {
            text.push_str(&format!("- {}: {}\n", skill.name, skill.description));
        }
        // piton: KnowledgeTree.sources
        if ctx.skills.len() > SKILLS {
            text.push_str(&format!("{} more: guidance_search finds them.\n", ctx.skills.len() - SKILLS));
        }
        parts.push(part("Skills", "discovered SKILL.md files", text.trim_end()));
    }
    for file in &ctx.instructions.root {
        let name = if file.same_as.is_empty() {
            format!("Project instructions ({})", file.path)
        } else {
            format!("Project instructions ({}; the same text is in {})", file.path, file.same_as.join(", "))
        };
        parts.push(part(&name, format!("repository file {}", file.path), file.text.clone()));
    }
    if let Some(text) = &config.project_instructions {
        parts.push(part("Project instructions (.piton/chat.toml)", "project configuration", text.trim()));
    }
    let mut model_text = Vec::new();
    let mut model_sources = Vec::new();
    if let Some(text) = &model.instructions {
        model_text.push(text.trim().to_string());
        model_sources.push(format!("model {model_name}"));
    }
    for text in harness.instructions_for(model_name, &model.id) {
        model_text.push(text.text.trim().to_string());
        model_sources.push(text.source.clone());
    }
    if !model_text.is_empty() {
        parts.push(part(&format!("Guidance for this model ({})", model.id), model_sources.join(", "), model_text.join("\n\n")));
    }
    if let Some(text) = &config.user_instructions {
        parts.push(part("User instructions", "user configuration", text.trim()));
    }
    if let Some(text) = &harness.instructions {
        parts.push(part("Profile instructions", format!("profile {}", harness.name), text.trim()));
    }
    // piton: ExecutionBrief.lifecycle
    if let Some(brief) = brief.filter(|b| role != Role::Author && !b.is_empty()) {
        parts.push(part("Execution brief", "the specification author, from the user", brief.text()));
    }
    Assembly { role, parts, selection }
}

/// The parts of the author prompt, or of the prompt of conventional coding
/// when the workflow is off.
pub fn parts(config: &Config, ctx: &ToolContext, model_name: &str, model: &ModelConfig) -> Vec<Part> {
    assemble(config, ctx, model_name, model, Role::Author, None, None).parts
}

/// Joins the parts: each part after the base gets a heading.
pub fn join(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| if p.name == "base" { p.text.clone() } else { format!("# {}\n\n{}", p.name, p.text) })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn build(config: &Config, ctx: &ToolContext, model_name: &str, model: &ModelConfig) -> String {
    join(&parts(config, ctx, model_name, model))
}
