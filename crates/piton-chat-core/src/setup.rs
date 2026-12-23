//! The start of a session, which the terminal interface and the headless
//! run share.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::agent::{provider_for, Agent};
use crate::config::Config;
use crate::permissions::Mode;
use crate::provider::Provider;
use crate::session;
use crate::tools::ToolContext;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub root: PathBuf,
    pub model: Option<String>,
    pub mode: Option<Mode>,
    /// A session id, an id prefix, or `last`.
    pub resume: Option<String>,
    /// Resume a session of another directory.
    pub force: bool,
    /// Write no session file.
    pub ephemeral: bool,
    /// Use the offline demo provider. It sends nothing to a model.
    pub demo: bool,
    /// The harness profile. `None` uses the profile of the configuration.
    pub profile: Option<String>,
    /// Use and keep the permission mode of the directory. Only the interface
    /// does this.
    pub remember_mode: bool,
}

/// The file with the last permission mode that the user chose in a directory.
// piton: Chat.permissions
fn mode_file(root: &Path) -> PathBuf {
    session::project_dir(root).join("mode")
}

fn remembered_mode(root: &Path) -> Option<Mode> {
    Mode::parse(std::fs::read_to_string(mode_file(root)).ok()?.trim())
}

/// The project root: the git top level or the directory of
/// `piton.config.pi` above `start`, else `start`.
pub fn project_root(start: &Path) -> PathBuf {
    let start = piton_compile::paths::canonicalize(&start).unwrap_or_else(|_| start.to_path_buf());
    for dir in start.ancestors() {
        if dir.join(".git").exists() || dir.join("piton.config.pi").is_file() {
            return dir.to_path_buf();
        }
    }
    start
}

pub fn tool_context(root: &Path, config: &Config) -> ToolContext {
    let mut ctx = ToolContext::new(root);
    let configured = config.providers.values().map(|p| p.api_key_env.clone());
    // The keys of the search providers never go to commands either.
    let search = crate::web::Provider::ALL.into_iter().filter_map(|p| p.key_env()).map(str::to_string);
    let names = crate::secrets::credential_vars(configured.chain(search).chain(config.judge.key_env()).chain(["ANTHROPIC_AUTH_TOKEN".to_string()]));
    ctx.secret_values = crate::secrets::credential_values(&names);
    // Stored keys are not in the environment, but output can still hold
    // them, so they are redacted too.
    for key in crate::credentials::values(config) {
        if !ctx.secret_values.contains(&key) {
            ctx.secret_values.push(key);
        }
    }
    ctx.env_remove = names;
    ctx.output_limit = config.limits.tool_output;
    ctx.command_timeout = config.limits.command_timeout;
    ctx.deny_read = config.deny_read.clone();
    ctx.checks = config.checks.clone();
    let harness = &config.harness;
    ctx.instructions = crate::instructions::Instructions::discover(&ctx.root, harness.scoped_instructions);
    ctx.scoped_instructions = harness.scoped_instructions;
    ctx.edit_context = harness.edit_context;
    ctx.command_digest = harness.command_digest;
    ctx.web = Arc::new(crate::web::Research::new(config.web.clone(), crate::web::store::Store::open(config.web.cache_bytes)));
    // piton: InstructionLibrary.extension
    // The user and the profile choose the library. The project cannot.
    let library = match crate::guidance::Library::load(&harness.guidance) {
        Ok(library) => library,
        Err(error) => {
            let mut library = crate::guidance::Library::bundled().unwrap_or_else(crate::guidance::Library::empty);
            library.warnings.push(format!("the guidance library of the profile was not used: {error}"));
            library
        }
    };
    ctx.guidance_base = Arc::new(library);
    ctx.reload_guidance();
    ctx
}

/// The note of a start outside a git repository.
pub const NO_REPOSITORY: &str = "This directory is not in a git repository. Piton Chat keeps its work in git, so until a repository exists it answers questions and writes nothing.";

/// True when the start can offer git init here: not in the home directory
/// and not at the root of the file system.
// piton: ImplementationLifecycle.state
pub fn offers_git_init(root: &Path) -> bool {
    root.parent().is_some() && std::env::var_os("HOME").is_none_or(|home| Path::new(&home) != root) && !crate::history::repository(root)
}

/// Starts a git repository for the session, at the request of the user.
pub fn init_repository(agent: &mut Agent) -> Result<String, String> {
    crate::history::init(&agent.ctx.root)?;
    agent.history.repository = true;
    Ok(format!("Started a git repository in {}. Each round that changes files ends with a commit.", agent.ctx.root.display()))
}

/// Builds the agent. `provider` replaces the configured provider, for tests
/// and `--mock`.
pub fn start(options: &Options, provider: Option<Arc<dyn Provider>>) -> Result<(Agent, Vec<String>), String> {
    let root = piton_compile::paths::canonicalize(&options.root).unwrap_or_else(|_| options.root.clone());
    let mut config = Config::load_with(&root, &crate::config::Overrides { profile: options.profile.clone() })?;
    let mut notes = std::mem::take(&mut config.notes);
    // piton: AuthoringWorkflow.mandatory
    // The first change writes the specbase. The start writes nothing.
    let blank = config.harness.spec_first && !options.demo && crate::workflow::new_specbase(&root).is_some();
    if blank {
        notes.push("No Piton specification here yet. It starts when you ask for something to be written.".into());
    }
    // piton: ContextRenewal.window
    // A provider that the caller gives is not the one of the configuration.
    let given = provider.is_some();
    let mut provider = provider;
    if options.demo {
        config.models.insert(
            "demo".into(),
            crate::config::ModelConfig {
                provider: "demo".into(),
                id: "offline-demo".into(),
                context_window: 200_000,
                max_output: 4096,
                pricing: Some(crate::config::Pricing { input: 0.0, output: 0.0, cache_read: Some(0.0), cache_write: Some(0.0) }),
                pricing_source: Some("offline demo: no model, no cost".into()),
                ..Default::default()
            },
        );
        config.model = "demo".into();
        config.harness.brief = false;
        provider = Some(provider.unwrap_or_else(|| Arc::new(crate::provider::mock::Demo)));
        notes.push("offline demo: no model sees your messages. Try !read <path>, !run <command> or !write <path> <text>.".into());
    }
    let mut resumed = None;
    if let Some(id) = &options.resume {
        let found = session::find(&root, id)?;
        let loaded = session::load(&found.path)?;
        if Path::new(&loaded.root) != root && !options.force {
            return Err(format!("session {} belongs to {}, not {}; use --force to resume it here", loaded.id, loaded.root, root.display()));
        }
        if loaded.damaged > 0 {
            notes.push(format!("{} damaged line(s) of the session file were skipped", loaded.damaged));
        }
        resumed = Some((found.path, loaded));
    }
    let chosen = options
        .model
        .clone()
        .filter(|_| !options.demo)
        .or_else(|| resumed.as_ref().map(|(_, loaded)| loaded.model.clone()).filter(|m| config.models.contains_key(m)));
    let mut model_name = chosen.clone().unwrap_or_else(|| config.model.clone());
    // Nobody chose the built-in default model. When its credential is not
    // set, the session starts with a model whose credential is set.
    let built_in = config.origins.get("model").is_none_or(|origin| origin == "built in");
    if provider.is_none() && chosen.is_none() && built_in {
        let missing = config.model(&model_name).map(|m| !config.has_credential(&m.provider)).unwrap_or(false);
        if let Some(other) = missing.then(|| available_model(&config)).flatten() {
            let provider = config.model(&model_name).map(|m| m.provider.clone()).unwrap_or_default();
            notes.push(format!(
                "provider {provider} has no key, so this session uses {other}. /model changes it; /providers adds a key."
            ));
            model_name = other;
        }
    }
    let remembers = options.remember_mode && !options.demo;
    if let Some(mode) = options.mode.or_else(|| remembered_mode(&root).filter(|_| remembers)) {
        config.mode = mode;
    }
    let model = config.model(&model_name)?.clone();
    // A missing credential does not stop the start. The first request
    // gives the message, and /model can choose another model.
    let provider: Arc<dyn Provider> = match provider {
        Some(provider) => provider,
        None => match provider_for(&config, &model) {
            Ok(provider) => provider,
            Err(message) => {
                notes.push(format!("{message}. Until then, no message can go to the model; choose another model with /model or --model."));
                Arc::new(crate::provider::Unavailable { message })
            }
        },
    };
    let mut ctx = tool_context(&root, &config);
    // The specification of a directory above is not the one of this project.
    // piton: AuthoringWorkflow.mandatory
    if blank {
        ctx.piton = Some(Arc::new(piton_dev::tools::Tools::of(piton_dev::Workspace::at(&root))));
    }
    let ctx = Arc::new(ctx);
    let secrets = ctx.secret_values.clone();
    let mut agent = Agent::new(provider, &model_name, config, ctx)?;
    // piton: KnowledgeTree.freshness
    if !options.demo && crate::selector::Mode::of(&agent.ctx.library().settings) != crate::selector::Mode::Deterministic {
        crate::tree::warm(&agent.ctx);
    }
    agent.spec.blank = blank;
    agent.window.asks_window = !options.demo && !given;
    agent.approval.mode_file = remembers.then(|| mode_file(&root));
    match resumed {
        Some((path, loaded)) => {
            notes.push(format!("resumed session {} ({} messages)", loaded.id, loaded.conversation.messages.len()));
            let mut writer = (!options.ephemeral).then(|| session::Writer::append(&path, secrets)).transpose()?;
            if let Some(writer) = &mut writer {
                writer.knows(&loaded.conversation.results);
            }
            notes.extend(agent.resume(loaded));
            agent.session = writer;
        }
        None if !options.ephemeral => match session::Writer::create(&root, &model_name, secrets) {
            Ok(writer) => agent.session = Some(writer),
            Err(error) => notes.push(format!("the session is not saved: {error}")),
        },
        None => {}
    }
    notes.extend(agent.settings.warnings.iter().cloned());
    notes.extend(agent.ctx.library().warnings.iter().map(|w| format!("guidance: {w}")));
    // piton: ImplementationLifecycle.state
    // The user hears about a fault of the state at the start.
    if let (Some(_), Err(fault)) = (&agent.ctx.piton, crate::ledger::Ledger::load(&agent.ctx.root)) {
        notes.push(fault);
    }
    // piton: Build.entry
    // A project without its entry is broken. The user hears it at the start.
    notes.extend(agent.ctx.piton.as_ref().filter(|_| !blank).and_then(|tools| tools.health().1.missing_entry));
    // piton: ImplementationLifecycle.state
    // Without a git repository the session answers questions and writes
    // nothing. The interface offers git init; a run without it says how.
    if !agent.history.repository {
        notes.push(NO_REPOSITORY.into());
    }
    // piton: GuidancePackages.recommendation
    // Only the inspector lists the recommended packages. The conversation
    // gets no note about them.
    agent.write_manifest();
    Ok((agent, notes))
}

/// A model whose credential is set, for a start without the default
/// credential. A provider with a key comes before a keyless local server,
/// because a local server can be absent.
fn available_model(config: &Config) -> Option<String> {
    let preferred = ["sonnet", "opus", "deepseek", "fable", "haiku", "deepseek-pro"];
    let keyed = |name: &String| {
        let model = &config.models[name];
        config.needs_key(&model.provider) && config.has_credential(&model.provider)
    };
    let mut names: Vec<&String> = config.models.keys().filter(|n| *n != "demo").collect();
    names.sort_by_key(|n| preferred.iter().position(|p| p == n).unwrap_or(preferred.len()));
    names.iter().find(|n| keyed(n)).or_else(|| names.iter().find(|n| config.has_credential(&config.models[**n].provider))).map(|n| n.to_string())
}
