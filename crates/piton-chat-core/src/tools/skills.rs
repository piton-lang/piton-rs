//! Skills: instructions that load only when a task needs them. The system
//! prompt lists each skill with one line; the `load_skill` tool gives the
//! full text. A skill is a directory with a `SKILL.md` file below
//! `.piton/skills/`, `.claude/skills/` or `.agents/skills/` of the project,
//! or below `~/.config/piton/skills/`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::{arg, Tool, ToolContext, ToolOutput};
use crate::provider::{BoxFuture, ToolSpec};
use piton_source::process::Cancel;

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

fn frontmatter(text: &str, key: &str) -> Option<String> {
    let body = text.strip_prefix("---")?;
    let end = body.find("\n---")?;
    body[..end].lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
    })
}

pub fn discover(root: &Path) -> Vec<Skill> {
    let mut dirs = vec![root.join(".piton/skills"), root.join(".claude/skills"), root.join(".agents/skills")];
    if let Some(config) = crate::config::user_path().parent() {
        dirs.push(config.join("skills"));
    }
    let mut out: Vec<Skill> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            let file = entry.join("SKILL.md");
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let name = frontmatter(&text, "name").unwrap_or_else(|| entry.file_name().unwrap_or_default().to_string_lossy().into_owned());
            // piton: InstructionLibrary.knowledge
            // The knowledge list holds the specification of Piton itself.
            if name == "piton-fluency" || out.iter().any(|skill| skill.name == name) {
                continue;
            }
            let description = frontmatter(&text, "description").unwrap_or_default();
            let description: String = description.chars().take(200).collect();
            out.push(Skill { name, description, path: file });
        }
    }
    out
}

pub struct LoadSkill;

impl Tool for LoadSkill {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "load_skill".into(),
            description: "Load the full instructions of a skill that the system prompt lists, when the task needs it.".into(),
            schema: json!({"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}),
        }
    }

    fn read_only(&self) -> bool {
        true
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let name = arg(input, "name").unwrap_or("");
            match ctx.skills.iter().find(|skill| skill.name == name) {
                Some(skill) => match std::fs::read_to_string(&skill.path) {
                    Ok(text) => ToolOutput::ok(format!("load_skill {name}"), ctx.finish_text(&text)),
                    Err(error) => ToolOutput::error(format!("load_skill {name}"), error.to_string()),
                },
                None => ToolOutput::error(
                    format!("load_skill {name}"),
                    format!("no skill `{name}`; skills: {}", ctx.skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")),
                ),
            }
        })
    }
}
