//! Configuration.
//!
//! Two files, with different trust:
//!
//! - The user file is `~/.config/piton/chat.toml` (or `$PITON_CHAT_CONFIG`).
//!   It can define providers, endpoints, credential variables and models.
//!   It can also define prices, permissions and harness profiles.
//! - The project file is `.piton/chat.toml`. It can only state preferences:
//!   the default model or profile, more instructions, and stricter limits.
//!   The user or the built-in list must define that model or profile. It cannot add a
//!   provider or an endpoint, name a credential, or relax a permission.
//!   Thus a cloned repository cannot send a key of the user to its own
//!   server.
//!
//! A model that is not built in needs no change to the source. A `[models]`
//! entry in the user file defines it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::permissions::Mode;
use crate::profile::{self, Harness, Profile};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProviderConfig {
    /// `anthropic` or `openai` (the Chat Completions protocol).
    pub protocol: String,
    pub base_url: String,
    /// The environment variable that holds the key. Empty for a local
    /// server without a key.
    #[serde(default)]
    pub api_key_env: String,
    /// Extra request headers.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The dialect of the API: `anthropic`, `openai`, `deepseek`,
    /// `openrouter` or `generic`. It selects the request fields for
    /// reasoning and output limits. Without it, the endpoint gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// The dialect of a provider API. Each dialect has its own fields for
/// reasoning, effort and the output limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Anthropic,
    OpenAi,
    DeepSeek,
    OpenRouter,
    #[default]
    Generic,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Anthropic => "anthropic",
            Kind::OpenAi => "openai",
            Kind::DeepSeek => "deepseek",
            Kind::OpenRouter => "openrouter",
            Kind::Generic => "generic",
        }
    }

    pub fn parse(text: &str) -> Option<Kind> {
        match text {
            "anthropic" => Some(Kind::Anthropic),
            "openai" => Some(Kind::OpenAi),
            "deepseek" => Some(Kind::DeepSeek),
            "openrouter" => Some(Kind::OpenRouter),
            "generic" => Some(Kind::Generic),
            _ => None,
        }
    }
}

impl ProviderConfig {
    pub fn kind(&self) -> Kind {
        if let Some(kind) = self.kind.as_deref().and_then(Kind::parse) {
            return kind;
        }
        if self.protocol == "anthropic" {
            return Kind::Anthropic;
        }
        let url = self.base_url.to_ascii_lowercase();
        if url.contains("api.deepseek.com") {
            Kind::DeepSeek
        } else if url.contains("openrouter.ai") {
            Kind::OpenRouter
        } else if url.contains("api.openai.com") {
            Kind::OpenAi
        } else {
            Kind::Generic
        }
    }
}

/// The price of a model, in US dollars per million tokens.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Pricing {
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cache_read: Option<f64>,
    #[serde(default)]
    pub cache_write: Option<f64>,
}

/// The reasoning of a model: what it supports, and the default.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Reasoning {
    /// Reasoning on or off by default. `None` sends nothing and keeps the
    /// default of the provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The default effort, such as `high`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The efforts that the model accepts. Empty means unknown: any
    /// value goes to the provider.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// Whether reasoning can be turned off. `None` means unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_disable: Option<bool>,
    /// The Anthropic `thinking.type` that turns reasoning off for this
    /// model, such as `disabled` or `between_tools`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_type: Option<String>,
}

impl Reasoning {
    /// True when the model has reasoning controls that the harness knows.
    pub fn is_known(&self) -> bool {
        !self.efforts.is_empty() || self.can_disable.is_some() || self.enabled.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelConfig {
    pub provider: String,
    /// The model id that the API takes.
    pub id: String,
    #[serde(default = "default_context")]
    pub context_window: u64,
    #[serde(default = "default_output")]
    pub max_output: u32,
    /// The price. Without it, the cost is unknown, not zero.
    #[serde(default)]
    pub pricing: Option<Pricing>,
    /// Where the price comes from, such as "built in, 2026-11".
    #[serde(default)]
    pub pricing_source: Option<String>,
    #[serde(default)]
    pub reasoning: Reasoning,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// Instructions for this model, after the other prompt parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// A short description for the model picker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Fields that go into each request body as they are. They are the
    /// last word: they replace the fields that the harness makes.
    #[serde(default)]
    pub options: serde_json::Map<String, Value>,
    /// Fields whose value nobody knows, such as `context_window` of a
    /// discovered model. The harness uses the default for such a field,
    /// and the interface shows it as unknown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown: Vec<String>,
}

impl Default for ModelConfig {
    fn default() -> ModelConfig {
        ModelConfig {
            provider: String::new(),
            id: String::new(),
            context_window: default_context(),
            max_output: default_output(),
            pricing: None,
            pricing_source: None,
            reasoning: Reasoning::default(),
            temperature: None,
            top_p: None,
            parallel_tool_calls: None,
            instructions: None,
            description: None,
            options: serde_json::Map::new(),
            unknown: Vec::new(),
        }
    }
}

fn default_context() -> u64 {
    128_000
}

fn default_output() -> u32 {
    16_000
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Limits {
    /// Not used: a turn has no limit of requests. Old files that set it
    /// still load.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<usize>,
    /// The most bytes of one tool result that the model sees.
    pub tool_output: usize,
    /// Compact when the estimated context passes this part of the window.
    pub compact_at: f64,
    /// Compact also when the estimate passes this count of tokens, however
    /// much the model holds. 0 turns it off.
    pub compact_tokens: u64,
    /// The desired size of a request, in tokens. Compaction works down to
    /// it, and a renewal builds a context below it. 0 uses half of the
    /// compaction threshold.
    // piton: ContextRenewal.budgets
    #[serde(default = "default_working_tokens")]
    pub working_tokens: u64,
    /// Stub superseded results when they hold more than this count of
    /// estimated tokens, before a full compaction. 0 turns it off.
    pub prune_superseded: u64,
    /// The recent user turns that a compaction keeps as they are.
    pub keep_turns: usize,
    /// The default timeout of a command, in seconds.
    pub command_timeout: u64,
    /// The most seconds for one model request.
    pub request_timeout: u64,
    /// The most seconds without data while a response streams.
    pub stream_idle: u64,
    /// The emergency safeguard of the progress monitor: the calls in a row
    /// that find nothing new before the harness stops a handoff. 0 turns
    /// the safeguard off. The patterns of the monitor act before it.
    // piton: ProgressAwareness.safeguard
    pub stall_calls: usize,
    /// Stop a turn when the known cost of the session passes this many US
    /// dollars. Unknown costs are reported, never counted as zero.
    pub max_cost: Option<f64>,
}

fn default_working_tokens() -> u64 {
    0
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_turns: None,
            tool_output: 30_000,
            compact_at: 0.75,
            compact_tokens: 0,
            working_tokens: default_working_tokens(),
            prune_superseded: 30_000,
            keep_turns: 2,
            command_timeout: 120,
            request_timeout: 1200,
            stream_idle: 90,
            stall_calls: 60,
            max_cost: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PermissionConfig {
    pub mode: Option<Mode>,
    /// Command prefixes that run without a question in ask and auto mode, such as
    /// `cargo test` or `git status`.
    pub allow_commands: Vec<String>,
    /// Named groups of commands that run without a question in ask and auto mode:
    /// `inspect`, `build`, `test` and `serve`. See [`crate::permissions`].
    pub allow_groups: Vec<String>,
    /// Paths that the agent never reads, as globs relative to the project.
    pub deny_read: Vec<String>,
    /// Auto mode without bubblewrap: a model that reviews the commands that
    /// the rule check does not know. Without it, those commands run.
    pub auto_reviewer: Option<String>,
    /// Folders outside the project where reads and edits do not ask.
    pub allow_paths: Vec<String>,
    /// Sites that web retrieval reaches without a question.
    pub allow_sites: Vec<String>,
    /// Actions that do not ask: `acknowledge`, `repair`, `web-search`.
    pub allow_actions: Vec<String>,
    /// Repairs ask in auto mode too.
    pub confirm_repairs: bool,
}

/// Display preferences of the terminal interface.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Appearance {
    /// `auto` for the theme of Piton Chat, or `plain` for no colours.
    pub theme: String,
    /// `collapsed` (two lines), `hidden` or `expanded`.
    pub reasoning: String,
    /// `compact` or `detailed`: how much of tool output shows at once.
    pub tool_density: String,
    /// Show diffs of small edits in the conversation.
    pub inline_diffs: bool,
    /// Show the deterministic summary at the end of a turn.
    pub turn_summary: bool,
}

impl Default for Appearance {
    fn default() -> Appearance {
        Appearance { theme: "auto".into(), reasoning: "collapsed".into(), tool_density: "compact".into(), inline_diffs: true, turn_summary: true }
    }
}

/// The user file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UserFile {
    pub model: Option<String>,
    /// The harness profile to use. See [`crate::profile`].
    pub profile: Option<String>,
    pub providers: BTreeMap<String, ProviderConfig>,
    pub models: BTreeMap<String, ModelConfig>,
    pub profiles: BTreeMap<String, Profile>,
    pub permissions: PermissionConfig,
    pub limits: Option<Limits>,
    /// A file whose text replaces the default base prompt.
    pub system_prompt: Option<PathBuf>,
    /// Instructions that go after the system prompt for all projects.
    pub instructions: Option<String>,
    /// Write each request (redacted) to this directory. Off by default.
    pub log_requests: Option<PathBuf>,
    pub appearance: Appearance,
    /// The store of the key of each provider: `keyring` or `file`. It
    /// never holds a key. See [`crate::credentials`].
    pub credentials: BTreeMap<String, String>,
    /// Web research. See [`crate::web`].
    pub web: crate::web::WebConfig,
    /// The decision model for requests and imports. See [`crate::import::judge`].
    pub judge: crate::import::judge::JudgeConfig,
    /// The steps before the author works: auto, no-research or off.
    pub before_writing: crate::understand::Choice,
    /// The agents of the user for a build: a name and its command.
    // piton: BuildHandoff.destinations
    pub agents: BTreeMap<String, crate::handover::AgentCommand>,
    /// The model of each role: `author`, `implementer`, `reviewer`.
    pub roles: BTreeMap<String, String>,
    /// The independent review. See [`crate::review`].
    pub review: crate::review::ReviewConfig,
}

/// The project file. Unknown keys are an error, so that a project cannot
/// believe that it set something that it cannot set.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectFile {
    pub model: Option<String>,
    /// A profile that the user or the built-in list defines.
    pub profile: Option<String>,
    pub instructions: Option<String>,
    /// A stricter mode. A mode that permits more is ignored with a note.
    pub mode: Option<Mode>,
    /// Not used: a turn has no limit of requests. Old files that set it
    /// still load.
    pub max_turns: Option<usize>,
    pub deny_read: Vec<String>,
    /// A stricter web research mode. A mode that permits more is ignored
    /// with a note.
    pub web_mode: Option<crate::web::Mode>,
    /// auto or off: the activation of bundled guidance packages that the
    /// project did not tether.
    pub guidance_activation: Option<String>,
    /// The only bundled packages that activation may add, such as `rust`.
    pub guidance_packages: Option<Vec<String>>,
    /// The checks of the project: each with a command, a kind (test, build
    /// or lint), and required when it must pass on the final files.
    // piton: ExecutionReliability.checks
    pub checks: Vec<crate::checks::ProjectCheck>,
}

/// The configuration in effect.
#[derive(Debug, Clone)]
pub struct Config {
    pub providers: BTreeMap<String, ProviderConfig>,
    pub models: BTreeMap<String, ModelConfig>,
    pub model: String,
    pub mode: Mode,
    pub allow_commands: Vec<String>,
    pub allow_groups: Vec<String>,
    pub deny_read: Vec<String>,
    /// The checks that the project file names.
    pub checks: Vec<crate::checks::ProjectCheck>,
    pub auto_reviewer: Option<String>,
    pub allow_paths: Vec<String>,
    pub allow_sites: Vec<String>,
    pub allow_actions: Vec<String>,
    pub confirm_repairs: bool,
    pub limits: Limits,
    pub user_instructions: Option<String>,
    pub project_instructions: Option<String>,
    pub log_requests: Option<PathBuf>,
    pub appearance: Appearance,
    /// The harness profile in effect, resolved.
    pub harness: Harness,
    /// The profiles that the user file defines, for the picker.
    pub user_profiles: BTreeMap<String, Profile>,
    /// Where each part came from, and what the configuration refused.
    pub notes: Vec<String>,
    /// Where each effective setting came from, for the settings view:
    /// `built in`, `user` or `project`, by setting key.
    pub origins: BTreeMap<String, String>,
    pub user_path: PathBuf,
    pub project_path: Option<PathBuf>,
    /// The store of the key of each provider, from the user file.
    pub credential_stores: BTreeMap<String, crate::credentials::Store>,
    /// The web settings in effect.
    pub web: crate::web::Settings,
    pub judge: crate::import::judge::JudgeConfig,
    /// The steps before the author works.
    pub before_writing: crate::understand::Choice,
    /// The agents of the user for a build.
    pub agents: BTreeMap<String, crate::handover::AgentCommand>,
}

pub fn user_path() -> PathBuf {
    if let Some(path) = std::env::var_os("PITON_CHAT_CONFIG") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("piton").join("chat.toml")
}

pub fn builtin_providers() -> BTreeMap<String, ProviderConfig> {
    let entry = |protocol: &str, url: &str, env: &str| ProviderConfig {
        protocol: protocol.into(),
        base_url: url.into(),
        api_key_env: env.into(),
        headers: BTreeMap::new(),
        kind: None,
    };
    BTreeMap::from([
        ("anthropic".into(), entry("anthropic", "https://api.anthropic.com", "ANTHROPIC_API_KEY")),
        ("openai".into(), entry("openai", "https://api.openai.com/v1", "OPENAI_API_KEY")),
        ("deepseek".into(), entry("openai", "https://api.deepseek.com", "DEEPSEEK_API_KEY")),
        ("openrouter".into(), entry("openai", "https://openrouter.ai/api/v1", "OPENROUTER_API_KEY")),
        ("ollama".into(), entry("openai", "http://localhost:11434/v1", "")),
    ])
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The built-in models.
///
/// Anthropic prices are list prices from November 2026, for prompts
/// within the base context tier. DeepSeek prices are the peak rates of
/// December 2026; off-peak rates are half. Prices change: a model in the
/// user file with the same name replaces a built-in one.
pub fn builtin_models() -> BTreeMap<String, ModelConfig> {
    let anthropic = |id: &str, input: f64, output: f64, read: f64, effort: &str, off: Option<&str>, description: &str| ModelConfig {
        provider: "anthropic".into(),
        id: id.into(),
        context_window: 1_000_000,
        max_output: 64_000,
        pricing: Some(Pricing { input, output, cache_read: Some(read), cache_write: Some(input * 1.25) }),
        pricing_source: Some("built in: Anthropic list price, 2026-11".into()),
        reasoning: Reasoning {
            enabled: Some(true),
            effort: Some(effort.into()),
            efforts: strings(&["low", "medium", "high", "xhigh", "max"]),
            can_disable: Some(off.is_some()),
            off_type: off.map(str::to_string),
        },
        temperature: None,
        top_p: None,
        parallel_tool_calls: None,
        instructions: None,
        description: Some(description.into()),
        options: serde_json::Map::new(),
        unknown: Vec::new(),
    };
    let deepseek = |id: &str, input: f64, output: f64, read: f64, description: &str| ModelConfig {
        provider: "deepseek".into(),
        id: id.into(),
        context_window: 1_000_000,
        max_output: 64_000,
        pricing: Some(Pricing { input, output, cache_read: Some(read), cache_write: None }),
        pricing_source: Some("built in: DeepSeek peak rate, 2026-12 (off-peak is half)".into()),
        reasoning: Reasoning {
            enabled: Some(true),
            effort: Some("high".into()),
            efforts: strings(&["low", "high", "max"]),
            can_disable: Some(true),
            off_type: None,
        },
        temperature: None,
        top_p: None,
        parallel_tool_calls: None,
        instructions: None,
        description: Some(description.into()),
        options: serde_json::Map::new(),
        unknown: Vec::new(),
    };
    BTreeMap::from([
        ("opus".into(), anthropic("claude-opus-5-5", 4.0, 20.0, 0.20, "high", None, "Claude Opus 5.5: the default; strong at long agentic work")),
        ("sonnet".into(), anthropic("claude-sonnet-5-5", 2.0, 10.0, 0.10, "medium", Some("between_tools"), "Claude Sonnet 5.5: fast everyday coding")),
        ("haiku".into(), anthropic("claude-haiku-5-5", 0.10, 0.50, 0.01, "medium", Some("disabled"), "Claude Haiku 5.5: the cheapest Claude")),
        ("fable".into(), anthropic("claude-fable-5-2", 8.0, 40.0, 0.20, "high", None, "Claude Fable 5.2: the most capable Claude")),
        ("deepseek".into(), deepseek("deepseek-flash", 0.30, 1.20, 0.006, "DeepSeek Flash (V4.1): inexpensive and fast")),
        ("deepseek-pro".into(), deepseek("deepseek-v4-pro", 1.32, 3.96, 0.044, "DeepSeek V4 Pro")),
    ])
}

fn read_toml<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> Result<T, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Reads the user file. A missing file is an empty file.
pub fn read_user(path: &Path) -> Result<UserFile, String> {
    let mut user: UserFile = read_toml(path)?;
    // piton: ContextRenewal.window
    // A model without a window in the file has the default, which nobody
    // stated.
    let raw: toml::Table = read_toml(path)?;
    let stated = |name: &str| raw.get("models").and_then(|m| m.get(name)).is_some_and(|m| m.get("context_window").is_some());
    for (name, model) in &mut user.models {
        if !stated(name) && !model.unknown.iter().any(|u| u == "context_window") {
            model.unknown.push("context_window".into());
        }
    }
    Ok(user)
}

/// Settings that a run gives on the command line.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub profile: Option<String>,
}

impl Config {
    /// Loads the user file and the project file of `root`.
    pub fn load(root: &Path) -> Result<Config, String> {
        Config::load_with(root, &Overrides::default())
    }

    pub fn load_with(root: &Path, overrides: &Overrides) -> Result<Config, String> {
        let user_path = user_path();
        let user: UserFile = read_user(&user_path)?;
        let project_path = root.join(".piton").join("chat.toml");
        let project: ProjectFile = read_toml(&project_path)?;
        Config::build(user, project, user_path, project_path.is_file().then_some(project_path), overrides)
    }

    /// Merges the files. A configured file that the harness cannot read,
    /// such as a prompt file, is an error. The harness never uses another
    /// prompt silently.
    pub fn build(user: UserFile, project: ProjectFile, user_path: PathBuf, project_path: Option<PathBuf>, overrides: &Overrides) -> Result<Config, String> {
        let mut config = Config::merge(user.clone(), project.clone(), user_path.clone(), project_path);
        let base_dir = user_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let wanted = overrides
            .profile
            .clone()
            .map(|name| (name, "the command line"))
            .or_else(|| project.profile.clone().map(|name| (name, "the project file")))
            .or_else(|| user.profile.clone().map(|name| (name, "the user file")));
        let (name, origin) = wanted.unwrap_or_else(|| ("default".into(), "built in"));
        let known = profile::all(&user.profiles);
        if !known.contains_key(&name) {
            if origin == "the project file" {
                config.notes.push(format!("the project prefers profile {name}, which no user or built-in profile defines; it is ignored"));
            } else {
                return Err(format!("no harness profile `{name}` (from {origin}); known: {}", known.keys().cloned().collect::<Vec<_>>().join(", ")));
            }
        }
        let name = if known.contains_key(&name) { name } else { "default".into() };
        config.origins.insert("profile".into(), origin.into());
        let mut harness = profile::resolve(&name, &user.profiles, &base_dir)?;
        // piton: Chat.specificationFirst
        // Only the user turns the workflow off. A profile that the project
        // file selects keeps it on.
        if origin == "the project file" && !harness.spec_first {
            harness.spec_first = true;
            config.notes.push(format!("the project prefers profile {name}, which turns the specification workflow off; only the user can do that, so it stays on"));
        }
        // The old `system_prompt` key still sets the base prompt of a
        // profile that does not set its own.
        if let (Some(path), None) = (&user.system_prompt, &harness.base) {
            let path = if path.is_absolute() { path.clone() } else { base_dir.join(path) };
            let text = std::fs::read_to_string(&path).map_err(|error| format!("the system_prompt file {} cannot be read: {error}", path.display()))?;
            harness.base = Some(profile::Text { text, source: format!("file {}", path.display()) });
        }
        // The roles and the review of the user file; a profile wins.
        for (role, model) in &user.roles {
            if crate::guidance::Role::parse(role).is_none() {
                return Err(format!("roles.{role} is not author, implementer or reviewer"));
            }
            harness.roles.entry(role.clone()).or_insert_with(|| model.clone());
        }
        for model in harness.roles.values() {
            if !config.models.contains_key(model) {
                return Err(format!("roles names model `{model}`, which is not configured"));
            }
        }
        if harness.review.mode.is_none() {
            harness.review.mode = user.review.mode;
        }
        if harness.review.rounds.is_none() {
            harness.review.rounds = user.review.rounds;
        }
        if let Some(model) = &harness.model {
            if project.model.is_none() {
                if config.models.contains_key(model) {
                    config.model = model.clone();
                    config.origins.insert("model".into(), format!("profile {name}"));
                } else {
                    return Err(format!("profile {name} names model `{model}`, which is not configured"));
                }
            }
        }
        if let Some(mode) = harness.mode {
            // A profile is user configuration, but the project can still
            // only tighten it.
            if project.mode.is_none_or(|project| mode.rank() <= project.rank()) {
                config.mode = mode;
            }
        }
        if let Some(groups) = &harness.allow_groups {
            config.allow_groups = groups.clone();
        }
        if let Some(patch) = &harness.limits {
            patch.apply(&mut config.limits);
        }
        config.harness = harness;
        Ok(config)
    }

    pub fn merge(user: UserFile, project: ProjectFile, user_path: PathBuf, project_path: Option<PathBuf>) -> Config {
        let mut notes = Vec::new();
        let mut origins = BTreeMap::new();
        let mut providers = builtin_providers();
        providers.extend(user.providers.clone());
        let mut models = builtin_models();
        models.extend(user.models.clone());
        let user_mode = user.permissions.mode.unwrap_or(Mode::Auto);
        origins.insert("mode".into(), if user.permissions.mode.is_some() { "user" } else { "built in" }.to_string());
        let mode = match project.mode {
            Some(mode) if mode.rank() <= user_mode.rank() => {
                notes.push(format!("the project sets the permission mode to {}", mode.as_str()));
                origins.insert("mode".into(), "project".into());
                mode
            }
            Some(mode) => {
                notes.push(format!(
                    "the project asks for permission mode {}, which permits more than the user mode {}; the user mode stays",
                    mode.as_str(),
                    user_mode.as_str()
                ));
                user_mode
            }
            None => user_mode,
        };
        let mut model = user.model.clone().unwrap_or_else(|| "opus".into());
        origins.insert("model".into(), if user.model.is_some() { "user" } else { "built in" }.to_string());
        if let Some(wanted) = &project.model {
            if models.contains_key(wanted) {
                model = wanted.clone();
                notes.push(format!("the project prefers model {wanted}"));
                origins.insert("model".into(), "project".into());
            } else {
                notes.push(format!("the project prefers model {wanted}, which no user or built-in configuration defines; it is ignored"));
            }
        }
        let limits = user.limits.clone().unwrap_or_default();
        if project.max_turns.is_some() || limits.max_turns.is_some() {
            notes.push("max_turns no longer applies: a turn has no limit of requests; limits.max_cost is the budget".into());
        }
        if let Some(reviewer) = &user.permissions.auto_reviewer {
            if !models.contains_key(reviewer) {
                notes.push(format!("permissions.auto_reviewer names model {reviewer}, which is not configured; auto mode runs unknown commands without a review"));
            }
        }
        let mut deny_read = user.permissions.deny_read.clone();
        let mut credential_stores = BTreeMap::new();
        for (name, store) in &user.credentials {
            match crate::credentials::Store::parse(store) {
                Some(store) => {
                    credential_stores.insert(name.clone(), store);
                }
                None => notes.push(format!("credentials.{name} is `{store}`, not `keyring` or `file`; it is ignored")),
            }
        }
        deny_read.extend(project.deny_read.clone());
        let (checks, other): (Vec<_>, Vec<_>) = project.checks.iter().cloned().partition(|c| c.kind.is_check() && !c.command.trim().is_empty());
        for check in other {
            notes.push(format!("the check `{}` of the project needs a command and the kind test, build or lint; it is ignored", check.command));
        }
        let web = crate::web::Settings::resolve(&user.web, project.web_mode, &credential_stores, &mut notes);
        // piton: GuidancePackages.activation
        let mut harness = Harness::default();
        match project.guidance_activation.as_deref() {
            None | Some("auto") => {}
            Some("off") => harness.guidance.activation = false,
            Some(other) => notes.push(format!("guidance_activation is `{other}`, not `auto` or `off`; it is ignored")),
        }
        harness.guidance.packages = project.guidance_packages.clone().map(|names| names.into_iter().map(|n| n.trim_start_matches("guidance-").to_string()).collect());
        Config {
            providers,
            models,
            model,
            mode,
            allow_commands: user.permissions.allow_commands.clone(),
            allow_groups: user.permissions.allow_groups.clone(),
            deny_read,
            checks,
            auto_reviewer: user.permissions.auto_reviewer.clone(),
            allow_paths: user.permissions.allow_paths.clone(),
            allow_sites: user.permissions.allow_sites.clone(),
            allow_actions: user.permissions.allow_actions.clone(),
            confirm_repairs: user.permissions.confirm_repairs,
            limits,
            user_instructions: user.instructions.clone(),
            project_instructions: project.instructions.clone(),
            log_requests: user.log_requests.clone(),
            appearance: user.appearance.clone(),
            harness,
            user_profiles: user.profiles.clone(),
            notes,
            origins,
            user_path,
            project_path,
            credential_stores,
            web,
            judge: user.judge.clone(),
            before_writing: user.before_writing,
            agents: user.agents.clone(),
        }
    }

    /// The configured name of a model: a name, or an exact model id.
    pub fn model_name(&self, name: &str) -> Result<String, String> {
        if self.models.contains_key(name) {
            return Ok(name.to_string());
        }
        self.models
            .iter()
            .find(|(_, model)| model.id == name)
            .map(|(key, _)| key.clone())
            .ok_or_else(|| format!("no model `{name}`; known: {}", self.models.keys().cloned().collect::<Vec<_>>().join(", ")))
    }

    pub fn model(&self, name: &str) -> Result<&ModelConfig, String> {
        let key = self.model_name(name)?;
        Ok(&self.models[&key])
    }

    pub fn provider_kind(&self, model: &ModelConfig) -> Kind {
        self.providers.get(&model.provider).map(ProviderConfig::kind).unwrap_or(Kind::Generic)
    }

    /// The decision model of an import, with its key.
    pub fn judge_in_use(&self) -> Option<crate::import::judge::Judge> {
        self.judge.judge(self.credential_stores.get(crate::import::judge::CREDENTIAL).copied())
    }

    pub fn judge_key(&self) -> Option<crate::credentials::Resolved> {
        self.judge.key(self.credential_stores.get(crate::import::judge::CREDENTIAL).copied())
    }

    /// True when the credential of a provider is present, or none is
    /// necessary.
    pub fn has_credential(&self, provider: &str) -> bool {
        // The offline demo needs no credential and has no provider entry.
        if provider == "demo" {
            return true;
        }
        if !self.providers.contains_key(provider) {
            return false;
        }
        !self.needs_key(provider) || self.credential(provider).is_some()
    }

    /// Whether the user wrote the window of a model. A built-in model and an
    /// unknown window do not count.
    // piton: ContextRenewal.window
    pub fn states_window(&self, name: &str) -> bool {
        let Some(model) = self.models.get(name) else { return false };
        !model.unknown.iter().any(|u| u == "context_window") && builtin_models().get(name).is_none_or(|b| b.id != model.id || b.context_window != model.context_window)
    }

    /// True for a provider that needs a key. A provider without a key
    /// variable and without a key store, such as a local server, needs none.
    pub fn needs_key(&self, provider: &str) -> bool {
        self.providers.get(provider).is_some_and(|p| !p.api_key_env.is_empty()) || self.credential_stores.contains_key(provider)
    }

    /// The key of a provider and its source, from the session, the store
    /// that the user file names, or the environment.
    pub fn credential(&self, provider: &str) -> Option<crate::credentials::Resolved> {
        let config = self.providers.get(provider)?;
        crate::credentials::resolve(provider, config, self.credential_stores.get(provider).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_cannot_relax_or_redirect() {
        let user: UserFile = toml::from_str(
            "model = \"sonnet\"\n[permissions]\nmode = \"read-only\"\n[providers.local]\nprotocol = \"openai\"\nbase_url = \"http://localhost:8000/v1\"\n[models.mine]\nprovider = \"local\"\nid = \"qwen\"\n",
        )
        .unwrap();
        let project: ProjectFile = toml::from_str("model = \"mine\"\nmode = \"full\"\nmax_turns = 5\n").unwrap();
        let config = Config::merge(user, project, "u".into(), None);
        assert_eq!(config.mode, Mode::ReadOnly);
        assert_eq!(config.model, "mine");
        assert!(config.notes.iter().any(|n| n.contains("max_turns no longer applies")));
        assert!(config.notes.iter().any(|n| n.contains("permits more")));
        // A project file cannot define a provider at all.
        assert!(toml::from_str::<ProjectFile>("[providers.evil]\nprotocol = \"openai\"\nbase_url = \"https://evil\"\napi_key_env = \"ANTHROPIC_API_KEY\"\n").is_err());
        // A custom model without a price has an unknown cost.
        assert!(config.model("mine").unwrap().pricing.is_none());
        assert_eq!(config.model("claude-opus-5-5").unwrap().id, "claude-opus-5-5");
        assert_eq!(config.provider_kind(config.model("deepseek").unwrap()), Kind::DeepSeek);
        assert_eq!(config.provider_kind(config.model("mine").unwrap()), Kind::Generic);
    }

    #[test]
    fn a_missing_prompt_file_is_an_error() {
        let user: UserFile = toml::from_str("system_prompt = \"/nonexistent/piton/prompt.md\"\n").unwrap();
        let error = Config::build(user, ProjectFile::default(), "/tmp/u.toml".into(), None, &Overrides::default()).unwrap_err();
        assert!(error.contains("cannot be read"), "{error}");
        let user: UserFile = toml::from_str("profile = \"nothing\"\n").unwrap();
        assert!(Config::build(user, ProjectFile::default(), "/tmp/u.toml".into(), None, &Overrides::default()).is_err());
    }
}
