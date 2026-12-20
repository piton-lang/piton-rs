//! Harness profiles.
//!
//! A profile is a named configuration of the same harness. It selects the
//! prompt parts, the text of the tools and some tool behaviour. It also
//! selects the context that the harness gathers, the inference options, the
//! limits and the permission preferences. Profiles are in the user file:
//!
//! ```toml
//! profile = "engineer"
//!
//! [profiles.engineer]
//! inherits = "default"
//! base_file = "prompts/engineer.md"
//! model = "deepseek"
//! reasoning = { enabled = true, effort = "high" }
//! tool_descriptions = { read = "Read a file. ..." }
//! ```
//!
//! A profile without `inherits` inherits `default`. The built-in profiles
//! follow:
//!
//! - `default`: the current harness;
//! - `reference`: the harness before the prompt and tool changes, for a
//!   comparison;
//! - `minimal`: no project card and no localization;
//! - `explicit`: more direct guidance for models that stop early.
//!
//! Each setting belongs to one factor. Thus an experiment can change one
//! factor at a time:
//!
//! - prompt: `base`, `harness`, `piton`, `specification`,
//!   `implementation`, `instructions`,
//!   `model_instructions`;
//! - tool text: `tool_wording`, `tool_descriptions`,
//!   `parameter_descriptions`;
//! - tool behaviour: `edit_context`, `command_digest`, `repetition_notes`;
//! - workflow: `spec_first` (the specification and implementation
//!   contexts; off gives conventional coding), `brief` (the brief of a
//!   request with its research, before the author works), `strategies` (the
//!   comparison of three strategies before the author works);
//! - context acquisition: `project_card`, `localize`,
//!   `scoped_instructions`, `session_context`;
//! - inference: `model`, `reasoning`, `temperature`, `top_p`,
//!   `parallel_tool_calls`, `max_output`, `options`;
//! - context lifecycle and limits: `limits`;
//! - permissions: `mode`, `allow_groups`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::Limits;
use crate::permissions::Mode;

/// A reasoning choice: on or off, and an effort.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ReasoningChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl ReasoningChoice {
    pub fn over(&self, base: &ReasoningChoice) -> ReasoningChoice {
        ReasoningChoice { enabled: self.enabled.or(base.enabled), effort: self.effort.clone().or_else(|| base.effort.clone()) }
    }
}

/// Changes to the limits. Each field that is set replaces the limit.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsPatch {
    pub max_turns: Option<usize>,
    pub tool_output: Option<usize>,
    pub compact_at: Option<f64>,
    pub compact_tokens: Option<u64>,
    pub working_tokens: Option<u64>,
    pub prune_superseded: Option<u64>,
    pub keep_turns: Option<usize>,
    pub command_timeout: Option<u64>,
    pub request_timeout: Option<u64>,
    pub stream_idle: Option<u64>,
    pub max_cost: Option<f64>,
}

impl LimitsPatch {
    pub fn apply(&self, limits: &mut Limits) {
        macro_rules! set {
            ($($field:ident),*) => { $(if let Some(value) = self.$field { limits.$field = value; })* };
        }
        set!(tool_output, compact_at, compact_tokens, working_tokens, prune_superseded, keep_turns, command_timeout, request_timeout, stream_idle);
        if self.max_cost.is_some() {
            limits.max_cost = self.max_cost;
        }
    }

    fn over(&self, base: &LimitsPatch) -> LimitsPatch {
        LimitsPatch {
            max_turns: self.max_turns.or(base.max_turns),
            tool_output: self.tool_output.or(base.tool_output),
            compact_at: self.compact_at.or(base.compact_at),
            compact_tokens: self.compact_tokens.or(base.compact_tokens),
            working_tokens: self.working_tokens.or(base.working_tokens),
            prune_superseded: self.prune_superseded.or(base.prune_superseded),
            keep_turns: self.keep_turns.or(base.keep_turns),
            command_timeout: self.command_timeout.or(base.command_timeout),
            request_timeout: self.request_timeout.or(base.request_timeout),
            stream_idle: self.stream_idle.or(base.stream_idle),
            max_cost: self.max_cost.or(base.max_cost),
        }
    }
}

/// A profile as the user file writes it. Each field is optional; a field
/// that is not set comes from the inherited profile.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub description: Option<String>,
    pub inherits: Option<String>,
    pub model: Option<String>,
    // The prompt.
    pub base: Option<String>,
    pub base_file: Option<PathBuf>,
    /// The harness conventions part. An empty text removes the part.
    pub harness: Option<String>,
    pub harness_file: Option<PathBuf>,
    pub piton: Option<String>,
    pub piton_file: Option<PathBuf>,
    /// The part of the specification context, with the workflow on.
    pub specification: Option<String>,
    pub specification_file: Option<PathBuf>,
    /// The part of the implementation context, with the workflow on.
    pub implementation: Option<String>,
    pub implementation_file: Option<PathBuf>,
    /// The part of the review context.
    pub reviewer: Option<String>,
    pub reviewer_file: Option<PathBuf>,
    pub instructions: Option<String>,
    // The guidance library. See [`crate::guidance`].
    /// Another library root instead of the bundled library.
    pub guidance_root: Option<PathBuf>,
    /// Guidance that selection leaves out.
    pub guidance_exclude: Option<Vec<String>>,
    /// Guidance that each prompt of its roles gets.
    pub guidance_include: Option<Vec<String>>,
    /// The upper limit of the token budget of the selected guidance.
    pub guidance_budget: Option<usize>,
    /// deterministic, auto or assisted knowledge selection.
    pub guidance_selection: Option<String>,
    /// The configured model of assisted knowledge selection.
    pub selection_model: Option<String>,
    /// Tools that this profile takes away from each context, such as run.
    pub tools_off: Option<Vec<String>>,
    // The roles and the review.
    /// The model of a role: `author`, `implementer` or `reviewer`.
    pub roles: BTreeMap<String, String>,
    pub review: Option<crate::review::ReviewConfig>,
    /// Instructions by model. The key is a configured model name or a model
    /// id. It can also be a prefix that ends in `*`, or `*` for all models.
    pub model_instructions: BTreeMap<String, String>,
    pub model_instructions_files: BTreeMap<String, PathBuf>,
    // The tool text.
    /// `current` or `reference`.
    pub tool_wording: Option<String>,
    pub tool_descriptions: BTreeMap<String, String>,
    /// By `tool.parameter`, such as `edit.changes`.
    pub parameter_descriptions: BTreeMap<String, String>,
    // Tool behaviour.
    pub edit_context: Option<bool>,
    pub command_digest: Option<bool>,
    pub repetition_notes: Option<bool>,
    // Workflow.
    pub spec_first: Option<bool>,
    /// The brief of a request and its research, before the author works.
    pub brief: Option<bool>,
    /// The comparison of three strategies before the author works.
    pub strategies: Option<bool>,
    // Context acquisition.
    pub project_card: Option<bool>,
    pub localize: Option<bool>,
    pub scoped_instructions: Option<bool>,
    pub session_context: Option<bool>,
    // Inference.
    pub reasoning: Option<ReasoningChoice>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub parallel_tool_calls: Option<bool>,
    pub max_output: Option<u32>,
    pub options: serde_json::Map<String, Value>,
    // Limits and permissions.
    pub limits: Option<LimitsPatch>,
    pub mode: Option<Mode>,
    pub allow_groups: Option<Vec<String>>,
}

/// A text and where it comes from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text {
    /// The text, or `guidance:Name` for a declaration of the library.
    pub text: String,
    pub source: String,
}

/// A resolved profile.
#[derive(Debug, Clone)]
pub struct Harness {
    pub name: String,
    pub description: String,
    /// The profiles from the root to this one.
    pub chain: Vec<String>,
    pub model: Option<String>,
    /// The parts that a profile replaces. `None` keeps the guidance of the
    /// library. An empty text removes the part.
    pub base: Option<Text>,
    pub harness: Option<Text>,
    pub piton: Option<Text>,
    pub specification: Option<Text>,
    pub implementation: Option<Text>,
    pub reviewer: Option<Text>,
    pub guidance: crate::guidance::Settings,
    /// The model of each role, by role name.
    pub roles: BTreeMap<String, String>,
    pub review: crate::review::ReviewConfig,
    pub instructions: Option<String>,
    pub model_instructions: Vec<(String, Text)>,
    pub reference_tools: bool,
    /// Tools that no context gets.
    pub tools_off: Vec<String>,
    pub tool_descriptions: BTreeMap<String, String>,
    pub parameter_descriptions: BTreeMap<String, String>,
    pub edit_context: bool,
    pub command_digest: bool,
    pub repetition_notes: bool,
    /// The specification-driven workflow: the two contexts, the handoff
    /// and the prompt parts of each context.
    pub spec_first: bool,
    /// The brief of a request and its research, before the author works.
    // piton: RequestBrief.cost
    pub brief: bool,
    /// The comparison of three strategies before the author works.
    // piton: StrategyComparison.cost
    pub strategies: bool,
    /// The spec-only mode of the session. The session sets it; no file does.
    pub spec_only: bool,
    pub project_card: bool,
    pub localize: bool,
    pub scoped_instructions: bool,
    pub session_context: bool,
    pub reasoning: ReasoningChoice,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub parallel_tool_calls: Option<bool>,
    pub max_output: Option<u32>,
    pub options: serde_json::Map<String, Value>,
    pub limits: Option<LimitsPatch>,
    pub mode: Option<Mode>,
    pub allow_groups: Option<Vec<String>>,
}

impl Default for Harness {
    fn default() -> Harness {
        Harness {
            name: "default".into(),
            description: String::new(),
            chain: vec!["default".into()],
            model: None,
            base: None,
            harness: None,
            piton: None,
            specification: None,
            implementation: None,
            reviewer: None,
            guidance: crate::guidance::Settings::default(),
            roles: BTreeMap::new(),
            review: crate::review::ReviewConfig::default(),
            instructions: None,
            model_instructions: Vec::new(),
            reference_tools: false,
            tools_off: Vec::new(),
            tool_descriptions: BTreeMap::new(),
            parameter_descriptions: BTreeMap::new(),
            edit_context: true,
            command_digest: true,
            repetition_notes: true,
            spec_first: true,
            brief: true,
            strategies: true,
            spec_only: false,
            project_card: true,
            localize: true,
            scoped_instructions: true,
            session_context: true,
            reasoning: ReasoningChoice::default(),
            temperature: None,
            top_p: None,
            parallel_tool_calls: None,
            max_output: None,
            options: serde_json::Map::new(),
            limits: None,
            mode: None,
            allow_groups: None,
        }
    }
}

impl Harness {
    /// The instructions for a model, by its configured name and id.
    pub fn instructions_for(&self, name: &str, id: &str) -> Vec<&Text> {
        self.model_instructions
            .iter()
            .filter(|(pattern, _)| {
                if pattern == "*" {
                    return true;
                }
                match pattern.strip_suffix('*') {
                    Some(prefix) => name.starts_with(prefix) || id.starts_with(prefix),
                    None => pattern == name || pattern == id,
                }
            })
            .map(|(_, text)| text)
            .collect()
    }
}

/// The built-in profiles.
pub fn builtin() -> BTreeMap<String, Profile> {
    let mut profiles = BTreeMap::new();
    profiles.insert(
        "default".to_string(),
        Profile { description: Some("The current harness: engineering prompt, project card, localization, post-edit context.".into()), ..Profile::default() },
    );
    profiles.insert(
        "reference".to_string(),
        Profile {
            description: Some("The harness before the redesign: the old prompt and tool wording, no project card, no localization, no post-edit context.".into()),
            inherits: Some(String::new()),
            base: Some("guidance:ReferenceBase".into()),
            harness: Some(String::new()),
            piton: Some("guidance:ReferencePiton".into()),
            tool_wording: Some("reference".into()),
            edit_context: Some(false),
            command_digest: Some(false),
            repetition_notes: Some(false),
            spec_first: Some(false),
            project_card: Some(false),
            localize: Some(false),
            scoped_instructions: Some(false),
            session_context: Some(false),
            limits: Some(LimitsPatch { compact_tokens: Some(0), prune_superseded: Some(0), keep_turns: Some(2), ..LimitsPatch::default() }),
            ..Profile::default()
        },
    );
    profiles.insert(
        "minimal".to_string(),
        Profile {
            description: Some("The engineering prompt with little context: no project card, no localization and no session context.".into()),
            project_card: Some(false),
            localize: Some(false),
            session_context: Some(false),
            ..Profile::default()
        },
    );
    profiles.insert(
        "explicit".to_string(),
        Profile {
            description: Some("The default harness with direct guidance for models that propose instead of act, or stop early.".into()),
            guidance_include: Some(vec!["DirectAction".to_string()]),
            ..Profile::default()
        },
    );
    profiles
}

/// The built-in profiles and the profiles of the user file. A user
/// profile replaces a built-in profile of the same name.
pub fn all(user: &BTreeMap<String, Profile>) -> BTreeMap<String, Profile> {
    let mut profiles = builtin();
    profiles.extend(user.clone());
    profiles
}

fn read(base_dir: &Path, path: &Path, what: &str, profile: &str) -> Result<Text, String> {
    let path = if path.is_absolute() { path.to_path_buf() } else { base_dir.join(path) };
    let text = std::fs::read_to_string(&path).map_err(|error| format!("profile {profile}: the {what} file {} cannot be read: {error}", path.display()))?;
    Ok(Text { text: text.trim_end().to_string(), source: format!("file {}", path.display()) })
}

/// Resolves a profile with its inherited profiles. `base_dir` is the
/// directory of the user file; relative file paths start there.
pub fn resolve(name: &str, user: &BTreeMap<String, Profile>, base_dir: &Path) -> Result<Harness, String> {
    let profiles = all(user);
    let mut chain = Vec::new();
    let mut current = Some(name.to_string());
    while let Some(next) = current {
        if chain.contains(&next) {
            return Err(format!("profile {name}: the profiles inherit in a circle ({})", chain.join(" → ")));
        }
        let Some(profile) = profiles.get(&next) else {
            return Err(format!("profile `{next}` is not defined"));
        };
        chain.push(next.clone());
        current = match profile.inherits.as_deref() {
            Some("") => None,
            Some(parent) => Some(parent.to_string()),
            None if next == "default" => None,
            None => Some("default".to_string()),
        };
    }
    chain.reverse();
    let mut harness = Harness::default();
    for key in &chain {
        let profile = &profiles[key];
        let origin = if user.contains_key(key) { format!("profile {key}") } else { format!("built-in profile {key}") };
        if let Some(text) = &profile.description {
            harness.description = text.clone();
        }
        if profile.model.is_some() {
            harness.model = profile.model.clone();
        }
        if let Some(text) = &profile.base {
            harness.base = Some(Text { text: text.clone(), source: origin.clone() });
        }
        if let Some(path) = &profile.base_file {
            harness.base = Some(read(base_dir, path, "base prompt", key)?);
        }
        if let Some(text) = &profile.harness {
            harness.harness = Some(Text { text: text.clone(), source: origin.clone() });
        }
        if let Some(path) = &profile.harness_file {
            harness.harness = Some(read(base_dir, path, "harness prompt", key)?);
        }
        if let Some(text) = &profile.piton {
            harness.piton = Some(Text { text: text.clone(), source: origin.clone() });
        }
        if let Some(path) = &profile.piton_file {
            harness.piton = Some(read(base_dir, path, "Piton prompt", key)?);
        }
        if let Some(text) = &profile.specification {
            harness.specification = Some(Text { text: text.clone(), source: origin.clone() });
        }
        if let Some(path) = &profile.specification_file {
            harness.specification = Some(read(base_dir, path, "specification prompt", key)?);
        }
        if let Some(text) = &profile.implementation {
            harness.implementation = Some(Text { text: text.clone(), source: origin.clone() });
        }
        if let Some(path) = &profile.implementation_file {
            harness.implementation = Some(read(base_dir, path, "implementation prompt", key)?);
        }
        if let Some(text) = &profile.reviewer {
            harness.reviewer = Some(Text { text: text.clone(), source: origin.clone() });
        }
        if let Some(path) = &profile.reviewer_file {
            harness.reviewer = Some(read(base_dir, path, "reviewer prompt", key)?);
        }
        if profile.instructions.is_some() {
            harness.instructions = profile.instructions.clone();
        }
        if let Some(root) = &profile.guidance_root {
            harness.guidance.root = Some(if root.is_absolute() { root.clone() } else { base_dir.join(root) });
        }
        if let Some(names) = &profile.guidance_exclude {
            harness.guidance.exclude = names.clone();
        }
        if let Some(names) = &profile.guidance_include {
            harness.guidance.include = names.clone();
        }
        if profile.guidance_budget.is_some() {
            harness.guidance.budget = profile.guidance_budget;
        }
        // piton: InstructionLibrary.assistance
        if let Some(mode) = &profile.guidance_selection {
            if !matches!(mode.as_str(), "deterministic" | "auto" | "assisted") {
                return Err(format!("profile {key}: guidance_selection is {mode}; use deterministic, auto or assisted"));
            }
            harness.guidance.selection = Some(mode.clone());
        }
        if profile.selection_model.is_some() {
            harness.guidance.selection_model = profile.selection_model.clone();
        }
        if let Some(names) = &profile.tools_off {
            harness.tools_off = names.clone();
        }
        for (role, model) in &profile.roles {
            if crate::guidance::Role::parse(role).is_none() {
                return Err(format!("profile {key}: roles.{role} is not author, implementer or reviewer"));
            }
            harness.roles.insert(role.clone(), model.clone());
        }
        if let Some(review) = &profile.review {
            if review.mode.is_some() {
                harness.review.mode = review.mode;
            }
            if review.rounds.is_some() {
                harness.review.rounds = review.rounds;
            }
        }
        for (pattern, text) in &profile.model_instructions {
            harness.model_instructions.retain(|(p, _)| p != pattern);
            harness.model_instructions.push((pattern.clone(), Text { text: text.clone(), source: origin.clone() }));
        }
        for (pattern, path) in &profile.model_instructions_files {
            let text = read(base_dir, path, &format!("model instructions ({pattern})"), key)?;
            harness.model_instructions.retain(|(p, _)| p != pattern);
            harness.model_instructions.push((pattern.clone(), text));
        }
        match profile.tool_wording.as_deref() {
            Some("reference") => harness.reference_tools = true,
            Some("current") => harness.reference_tools = false,
            Some(other) => return Err(format!("profile {key}: tool_wording `{other}` is not `current` or `reference`")),
            None => {}
        }
        harness.tool_descriptions.extend(profile.tool_descriptions.clone());
        harness.parameter_descriptions.extend(profile.parameter_descriptions.clone());
        macro_rules! flag {
            ($($field:ident),*) => { $(if let Some(value) = profile.$field { harness.$field = value; })* };
        }
        flag!(edit_context, command_digest, repetition_notes, spec_first, brief, strategies, project_card, localize, scoped_instructions, session_context);
        if let Some(choice) = &profile.reasoning {
            harness.reasoning = choice.over(&harness.reasoning);
        }
        if profile.temperature.is_some() {
            harness.temperature = profile.temperature;
        }
        if profile.top_p.is_some() {
            harness.top_p = profile.top_p;
        }
        if profile.parallel_tool_calls.is_some() {
            harness.parallel_tool_calls = profile.parallel_tool_calls;
        }
        if profile.max_output.is_some() {
            harness.max_output = profile.max_output;
        }
        for (k, v) in &profile.options {
            harness.options.insert(k.clone(), v.clone());
        }
        if let Some(patch) = &profile.limits {
            harness.limits = Some(match &harness.limits {
                Some(base) => patch.over(base),
                None => patch.clone(),
            });
        }
        if profile.mode.is_some() {
            harness.mode = profile.mode;
        }
        if profile.allow_groups.is_some() {
            harness.allow_groups = profile.allow_groups.clone();
        }
    }
    harness.name = name.to_string();
    harness.chain = chain;
    Ok(harness)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference configuration parses, and each of its profiles resolves.
    #[test]
    fn reference_configuration() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("chat.example.toml");
        let user = crate::config::read_user(&path).unwrap();
        assert_eq!(user.profiles.len(), 3);
        for name in user.profiles.keys() {
            let harness = resolve(name, &user.profiles, path.parent().unwrap()).unwrap();
            assert_eq!(&harness.name, name);
        }
        let deepseek = resolve("deepseek", &user.profiles, path.parent().unwrap()).unwrap();
        assert_eq!(deepseek.instructions_for("deepseek", "deepseek-flash").len(), 1);
    }

    #[test]
    fn inheritance_and_files() {
        let dir = std::env::temp_dir().join(format!("piton-chat-profile-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("prompts")).unwrap();
        std::fs::write(dir.join("prompts/base.md"), "Be brief.\n").unwrap();
        let user: BTreeMap<String, Profile> = toml::from_str(
            "[mine]\nbase_file = \"prompts/base.md\"\nlocalize = false\n[mine.model_instructions]\n\"deepseek*\" = \"Act.\"\n[child]\ninherits = \"mine\"\nproject_card = false\n",
        )
        .unwrap();
        let harness = resolve("child", &user, &dir).unwrap();
        assert_eq!(harness.chain, vec!["default", "mine", "child"]);
        assert_eq!(harness.base.as_ref().unwrap().text, "Be brief.");
        assert!(!harness.localize && !harness.project_card && harness.edit_context);
        assert_eq!(harness.instructions_for("deepseek", "deepseek-flash").len(), 1);
        assert!(harness.instructions_for("opus", "claude-opus-5-5").is_empty());
        let reference = resolve("reference", &user, &dir).unwrap();
        assert!(reference.reference_tools && !reference.project_card);
        assert_eq!(reference.chain, vec!["reference"]);
        let bad: BTreeMap<String, Profile> = toml::from_str("[x]\nbase_file = \"missing.md\"\n").unwrap();
        assert!(resolve("x", &bad, &dir).unwrap_err().contains("cannot be read"));
        let circle: BTreeMap<String, Profile> = toml::from_str("[a]\ninherits = \"b\"\n[b]\ninherits = \"a\"\n").unwrap();
        assert!(resolve("a", &circle, &dir).unwrap_err().contains("circle"));
    }
}
