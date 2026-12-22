//! The agent loop. It is one simple loop:
//!
//! 1. send the conversation to the model, and stream the answer;
//! 2. if the answer calls tools, check the permission of each call, run
//!    the calls, and add the results;
//! 3. repeat until the model ends its turn, the user cancels, or a limit
//!    stops it.
//!
//! The parts are separate. They are the provider ([`crate::provider`]), the
//! tools ([`crate::tools`]) and the permissions ([`crate::permissions`]).
//! They are also the context ([`crate::context`]), the usage
//! ([`crate::usage`]) and the session file ([`crate::session`]). The display is a listener of
//! [`AgentEvent`]s, and the approver of questions.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use std::collections::BTreeMap;

use crate::config::{Config, ModelConfig};
use crate::inference::Settings;
use crate::profile::ReasoningChoice;
use crate::context::{CompactionReport, Conversation};
use crate::permissions::{Action, Answer, Decision, Mode, Policy};
use crate::provider::{Block, Event, Message, Provider, ProviderError, Request, Role, Stop, Usage};
use crate::session::{Entry, Writer};
use crate::tools::{Registry, ToolContext, ToolOutput};
use crate::usage::{self, Ledger, Outcome, Record};
use piton_source::process::Cancel;

/// The turns of an import. They use the private parts of the agent.
#[path = "import/turn.rs"]
mod import_turn;

/// The brief of a message and the research of its topics.
#[path = "agent/understand.rs"]
mod understand;

mod compaction;
mod dispatch;
mod handoff;
mod implementation;
mod knowledge;
mod live;
mod models;
mod permission;
mod renewal;
mod review;
mod session;
mod specification;
mod strategies;
mod turn;

use specification::error_list;

/// What the display sees.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    Text(String),
    Thinking(String),
    /// The model started a tool call. The input still streams.
    ToolStreaming { id: String, name: String },
    ToolInputBytes { id: String, bytes: usize },
    /// A call starts to run.
    ToolRunning { id: String, name: String, input: Value },
    CommandLine(String),
    ToolDone { id: String, name: String, output: ToolOutput },
    Retry { attempt: u32, wait_ms: u64, reason: String },
    Usage(Record),
    Compacted(CompactionReport),
    /// The context renewed its conversation.
    Renewed(crate::renewal::RenewalReport),
    Notice(String),
    /// The context or the check that runs now: specification,
    /// implementation or verification.
    Phase(String),
    /// A line of the workflow for the transcript: a handoff and its
    /// outcome.
    Workflow(String),
    /// The status of the user message, from facts.
    Status(String),
    /// A handoff starts: its kind, its scope and its summary.
    Handoff(HandoffScope),
    /// A handoff ended with the status that the harness decided.
    HandoffDone(HandoffResult),
    /// Queued messages of the user reached the model with tool results.
    Steered(Vec<String>),
    /// The harness formatted specification files.
    Formatted(Vec<piton_source::edit::FileChange>),
    /// The state of the context inspector changed.
    Context,
}

/// The scope of a handoff, for the display.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct HandoffScope {
    /// `changes`, `outstanding` or `repair`.
    pub kind: String,
    /// The changed declarations, with their change.
    pub changed: Vec<(String, String)>,
    pub affected: Vec<String>,
    pub governing: Vec<String>,
    pub summary: String,
}

/// The outcome of a handoff, for the display.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct HandoffResult {
    pub status: String,
    /// True when the status is completed.
    pub completed: bool,
    /// True when the status is a failure.
    pub failed: bool,
    pub files: Vec<String>,
    pub checks: Vec<(String, bool)>,
    /// The counts of the checks, from their records.
    pub tally: crate::checks::Tally,
}

/// The implementation state with the specification that it is compared to.
struct WorkState {
    ledger: crate::ledger::Ledger,
    current: piton_query::snapshot::SpecSnapshot,
    health: piton_dev::baseline::Health,
}

impl WorkState {
    fn standing(&self) -> crate::ledger::Standing {
        crate::ledger::Standing::of(&self.ledger, &self.current, &self.health)
    }
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnEnd {
    Done,
    Cancelled,
    /// The model ran out of output tokens or turns. The text says which.
    Limit(String),
    Refused,
    /// The request failed. The user message is returned, so that the
    /// display can give it back to the composer.
    Failed { error: String, message: String },
}

/// Answers permission questions. The display implements it.
pub trait Approver: Send + Sync {
    /// Asks the user about an action. `reason` tells why auto mode asks.
    fn ask<'a>(&'a self, action: &'a Action, reason: Option<&'a str>) -> crate::provider::BoxFuture<'a, Answer>;
}

/// An approver for a run without a person: it answers each question the
/// same way.
pub struct Fixed(pub Answer);

impl Approver for Fixed {
    fn ask<'a>(&'a self, _action: &'a Action, _reason: Option<&'a str>) -> crate::provider::BoxFuture<'a, Answer> {
        Box::pin(async move { self.0 })
    }
}

/// Metadata of the last request, for `/status` and `/context`.
#[derive(Debug, Clone, Default)]
pub struct LastRequest {
    pub model: Option<String>,
    pub request_id: Option<String>,
    pub elapsed_ms: u64,
    pub first_event_ms: Option<u64>,
    pub usage: Usage,
    pub stop: Option<Stop>,
}

/// The agent of a session. It holds the state that the display reads, the
/// state that each part of the turn shares, and one part for each concern.
pub struct Agent {
    pub provider: Arc<dyn Provider>,
    pub model_name: String,
    pub model: ModelConfig,
    pub config: Config,
    pub registry: Registry,
    pub ctx: Arc<ToolContext>,
    pub policy: Policy,
    pub conversation: Conversation,
    pub ledger: Ledger,
    pub system: String,
    pub session: Option<Writer>,
    pub last: LastRequest,
    /// The inference settings of the requests.
    pub settings: Settings,
    /// The reasoning choice of this session. It wins over the profile and
    /// the model configuration.
    pub reasoning: ReasoningChoice,
    /// The last request, as the provider got it, for inspection.
    pub last_request: Option<Request>,
    /// Messages of the user for the turn that runs. The display adds
    /// them; the loop gives them to the model with the next tool results.
    pub steer: Arc<std::sync::Mutex<Vec<String>>>,
    /// Changes of settings that the interface made during a turn.
    pub live: crate::live::Queue,
    /// The state of the setting views, published at each step.
    pub published: Arc<std::sync::Mutex<Option<crate::live::Published>>>,
    /// The user and the author write only the specification.
    // piton: SpecificationOnlyMode
    pub spec_only: bool,
    /// The facts of the specification-driven workflow.
    pub workflow: crate::workflow::Workflow,
    /// The system prompt of the implementation context with the project
    /// signals alone. Each handoff assembles its own prompt.
    pub implementation_system: String,
    /// The model of a role that does not use the session model.
    // piton: Chat.specificationFirst.roles
    pub role_models: BTreeMap<String, RoleModel>,
    /// The last assembled prompt of each role, for inspection.
    pub assemblies: BTreeMap<String, crate::prompt::Assembly>,
    /// The state of the context inspector. The display reads it.
    // piton: ContextInspector
    pub inspector: crate::inspect::Handle,
    /// The notes of the agents and the requests of the user, which a
    /// renewal carries into the new conversation.
    // piton: ContextRenewal.memory
    pub memory: crate::memory::Memory,
    /// True after /renew: the context renews before the next request.
    pub renew_requested: bool,
    /// The permission state that is not in the policy.
    pub approval: permission::Approval,
    /// The window of the model, as the provider reports it.
    pub window: models::Window,
    /// The state of the specification of the project.
    pub spec: specification::SpecState,
    /// What the user asked and answered, for the brief and the readiness.
    pub understanding: understand::Understanding,
    /// Repeated failures and the drafts of refused writes.
    pub reliability: dispatch::Reliability,
    /// The state of the turn loop.
    turn: turn::TurnState,
    /// The discovery of the task and the deliveries of guidance.
    knowledge: knowledge::Knowledge,
    /// The renewals and compactions of the context, and the objective of
    /// the implementer.
    renewal: renewal::RenewalState,
}

/// The model, the provider and the settings of one role.
#[derive(Clone)]
pub struct RoleModel {
    pub name: String,
    pub model: ModelConfig,
    pub provider: Arc<dyn Provider>,
    pub settings: Settings,
}

/// The fingerprint of a message, for the discovery that belongs to it.
fn task_key(text: &str) -> String {
    piton_source::revision(text.split_whitespace().collect::<Vec<_>>().join(" ").as_bytes())
}

impl Agent {
    pub fn new(provider: Arc<dyn Provider>, model_name: &str, config: Config, ctx: Arc<ToolContext>) -> Result<Agent, String> {
        let model = config.model(model_name)?.clone();
        let registry = Registry::builtin(&ctx);
        crate::tools::overrides::validate(&registry, &config.harness)?;
        let author = crate::prompt::assemble(&config, &ctx, model_name, &model, crate::guidance::Role::Author, None, None);
        let system = author.text();
        let implementer = crate::prompt::assemble(&config, &ctx, model_name, &model, crate::guidance::Role::Implementer, None, None);
        let implementation_system = implementer.text();
        let assemblies = BTreeMap::from([("author".to_string(), author), ("implementer".to_string(), implementer)]);
        let mut role_models = BTreeMap::new();
        let mut role_notes = Vec::new();
        for (role, name) in &config.harness.roles {
            if name == model_name {
                continue;
            }
            let model = config.model(name)?.clone();
            match provider_for(&config, &model) {
                Ok(provider) => {
                    let settings = crate::inference::resolve(&config, &model, &ReasoningChoice::default());
                    role_models.insert(role.clone(), RoleModel { name: name.clone(), model, provider, settings });
                }
                // The session model serves the role. The user sees why.
                Err(error) => role_notes.push(format!("roles.{role} names {name}, which cannot start ({error}); the {role} uses {model_name}")),
            }
        }
        let protected = protection(&ctx, &config);
        let mut policy = Policy::new(config.mode, config.allow_commands.clone());
        policy.groups = config.allow_groups.clone();
        policy.deny_read = config.deny_read.clone();
        *ctx.import.hidden.lock().unwrap() = config.deny_read.clone();
        *ctx.import.judge.lock().unwrap() = config.judge_in_use();
        policy.root = ctx.root.clone();
        policy.allow_paths = config.allow_paths.clone();
        policy.allow_sites = config.allow_sites.clone();
        policy.allow_actions = config.allow_actions.clone();
        policy.confirm_repairs = config.confirm_repairs;
        let mut notes = vec![format!("Session note: the permission mode is {}. {}", config.mode.as_str(), mode_text(config.mode, config.harness.spec_first))];
        if config.harness.session_context {
            if let Some(facts) = crate::card::session_facts(&ctx.root) {
                notes.push(format!("Session note: {facts}."));
            }
        }
        let reasoning = ReasoningChoice::default();
        let mut settings = crate::inference::resolve(&config, &model, &reasoning);
        settings.warnings.extend(role_notes);
        let mut agent = Agent {
            provider,
            model_name: model_name.to_string(),
            model,
            config,
            registry,
            ctx,
            policy,
            conversation: Conversation::default(),
            ledger: Ledger::default(),
            system,
            session: None,
            last: LastRequest::default(),
            settings,
            reasoning,
            last_request: None,
            steer: Arc::default(),
            live: Arc::default(),
            published: Arc::default(),
            spec_only: false,
            workflow: crate::workflow::Workflow::default(),
            implementation_system,
            role_models,
            assemblies,
            inspector: Default::default(),
            memory: Default::default(),
            renew_requested: false,
            approval: permission::Approval::default(),
            window: models::Window::default(),
            spec: specification::SpecState::new(protected),
            understanding: understand::Understanding::default(),
            reliability: dispatch::Reliability::default(),
            turn: turn::TurnState::new(notes),
            knowledge: knowledge::Knowledge::default(),
            renewal: renewal::RenewalState::default(),
        };
        // The prompts know the tools of each context.
        agent.rebuild_prompts();
        Ok(agent)
    }

    fn save(&mut self, entry: Entry) {
        // The implementation context is not a part of the conversation
        // with the user. Its entries are events, so that a resume never
        // loads them into that conversation.
        let entry = match entry {
            Entry::Message { .. } | Entry::Result { .. } | Entry::Compaction { .. } | Entry::Renewal { .. } if self.workflow.implementing() => {
                let mut detail = serde_json::to_value(&entry).unwrap_or(Value::Null);
                // piton: Chat.sessions
                // The messages and the results are in the file already, and
                // a snapshot for each compaction makes the file very large.
                if let Some(detail) = detail.as_object_mut() {
                    detail.remove("snapshot");
                }
                Entry::Event { at: crate::session::now(), kind: "implementation".into(), detail }
            }
            entry => entry,
        };
        if let Some(writer) = &mut self.session {
            if let Err(error) = writer.write(&entry) {
                eprintln!("piton chat: {error}");
                self.session = None;
            }
        }
    }

    fn event(&mut self, kind: &str, detail: Value) {
        self.save(Entry::Event { at: crate::session::now(), kind: kind.into(), detail });
    }

    /// Adds a note that joins the next user message.
    pub fn add_note(&mut self, note: String) {
        self.turn.notes.push(note);
    }
}

fn mode_text(mode: Mode, spec_first: bool) -> String {
    let text = match mode {
        Mode::ReadOnly => "You can read and search, but not edit files or run commands.",
        Mode::Ask => "You can edit files in the project; commands and other actions may need the approval of the user.",
        Mode::Auto => "You can edit files in the project and run commands. Pushes, discards of changes, publishes, system changes, network uploads, credentials and edits outside the project need the approval of the user. A command that the check does not know can run with the file system read-only outside the project and the temporary directory.",
        Mode::Full => "You can edit files and run commands without approval.",
    };
    if spec_first {
        format!("In this context you change only .pi specification sources; the mode applies to the implementation. {text}")
    } else {
        text.to_string()
    }
}

/// The paths that the roles must not change or read, in a project with a
/// specification.
fn protection(ctx: &ToolContext, config: &Config) -> Option<crate::workflow::Protected> {
    let tools = ctx.piton.as_ref()?;
    let mut protected = crate::workflow::Protected::new(&ctx.root, &tools.workspace.project().0.source_root);
    protected.hidden.push(crate::workflow::real(&crate::session::data_dir()));
    if let Some(log) = &config.log_requests {
        protected.hidden.push(crate::workflow::real(log));
    }
    Some(protected)
}

/// Makes the provider of a model. The key comes from the environment
/// variable that the provider configuration names.
pub fn provider_for(config: &Config, model: &ModelConfig) -> Result<Arc<dyn Provider>, String> {
    let provider = config
        .providers
        .get(&model.provider)
        .ok_or_else(|| format!("the model uses provider `{}`, which is not configured", model.provider))?;
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        // A read that waits longer than this stops the stream.
        .read_timeout(std::time::Duration::from_secs(config.limits.stream_idle.max(5)))
        .user_agent(concat!("piton-chat/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let resolved = config.credential(&model.provider);
    let missing = || {
        let how = if provider.api_key_env.is_empty() {
            "add its key with /providers".to_string()
        } else if provider.api_key_env == "ANTHROPIC_API_KEY" {
            "add its key with /providers, or set ANTHROPIC_API_KEY (or ANTHROPIC_AUTH_TOKEN)".to_string()
        } else {
            format!("add its key with /providers, or set {}", provider.api_key_env)
        };
        format!("no key for provider {}: {how} to use {}", model.provider, model.id)
    };
    if resolved.is_none() && config.needs_key(&model.provider) {
        return Err(missing());
    }
    let headers = provider.headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    match provider.protocol.as_str() {
        "anthropic" => {
            let resolved = resolved.ok_or_else(missing)?;
            let key = if resolved.bearer {
                crate::provider::anthropic::Credential::Bearer(resolved.key)
            } else {
                crate::provider::anthropic::Credential::ApiKey(resolved.key)
            };
            Ok(Arc::new(crate::provider::anthropic::Anthropic { base_url: provider.base_url.clone(), key, client, headers }))
        }
        "openai" => Ok(Arc::new(crate::provider::openai::OpenAi {
            base_url: provider.base_url.clone(),
            key: resolved.map(|r| r.key),
            client,
            headers,
        })),
        "openai-responses" => Ok(Arc::new(crate::provider::responses::Responses {
            base_url: provider.base_url.clone(),
            key: resolved.map(|r| r.key),
            client,
            headers,
        })),
        other => Err(format!("unknown protocol `{other}`; use anthropic, openai or openai-responses")),
    }
}

// piton: ExecutionReliability.checks
/// True when a later success of the same call resolves a failed command.
pub(crate) fn resolves(failure: &crate::context::ResultInfo, later: &crate::context::ResultInfo) -> bool {
    let number = |rid: &str| rid.trim_start_matches('r').parse::<u64>().unwrap_or(0);
    let call = |summary: &str| summary.split(": exit code").next().unwrap_or(summary).chars().take(60).collect::<String>();
    !later.is_error
        && later.tool == failure.tool
        && number(&later.rid) > number(&failure.rid)
        && call(&later.summary) == call(&failure.summary)
}
