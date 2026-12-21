//! The entry point of `piton chat`. The Piton CLI parses the arguments and
//! calls [`main`].

use std::path::PathBuf;

use piton_chat_core::permissions::Mode;
use piton_chat_core::{headless, session, setup};

#[derive(Debug, Clone, Default)]
pub struct Args {
    pub root: PathBuf,
    /// Run this prompt without the interface, and print the answer.
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub resume: Option<String>,
    pub force: bool,
    pub ephemeral: bool,
    pub demo: bool,
    /// Without the interface: permit the actions that would ask.
    pub approve: bool,
    /// Without the interface: print events as JSON lines.
    pub json: bool,
    /// List the sessions of the project.
    pub sessions: bool,
    /// Print a session as Markdown.
    pub show: Option<String>,
    /// The harness profile.
    pub profile: Option<String>,
    /// Print the request that this prompt makes, through the production
    /// serializer, and send nothing.
    pub dump_request: Option<String>,
    /// List the profiles.
    pub profiles: bool,
    /// Print the implementation state of the project. It reads only.
    pub outstanding: bool,
    /// End the work and report on it, without an edit or a command.
    pub report: bool,
    /// Print the prompt of a build, with this note. It calls no model.
    pub build: Option<String>,
    /// Write only the specification. Without a choice, a session does.
    pub spec_only: Option<bool>,
}

pub fn main(args: Args) -> i32 {
    let root = setup::project_root(&args.root);
    // piton: BuildHandoff.command
    if let Some(note) = &args.build {
        return match piton_chat_core::handover::prepare(&root) {
            Ok(handover) => {
                println!("{}", handover.with(note));
                0
            }
            Err(error) => {
                eprintln!("error: {error}");
                1
            }
        };
    }
    // piton: ImplementationLifecycle.reporting
    if args.outstanding {
        return match piton_chat_core::ledger::report(&root) {
            Ok(text) => {
                println!("{text}");
                0
            }
            Err(why) => {
                println!("{why}");
                1
            }
        };
    }
    if args.sessions {
        return list_sessions(&root);
    }
    if let Some(id) = &args.show {
        return show_session(&root, id);
    }
    if args.profiles {
        return list_profiles(&root, args.profile.as_deref());
    }
    let mode = match args.mode.as_deref().map(|m| Mode::parse(m).ok_or(m)) {
        Some(Ok(mode)) => Some(mode),
        Some(Err(name)) => {
            eprintln!("error: unknown mode `{name}`; use read-only, ask, auto or full");
            return 2;
        }
        None => None,
    };
    if !piton_chat_core::workflow::IMPLEMENTATION && (args.report || args.spec_only == Some(false)) {
        eprintln!("error: {}", piton_chat_core::workflow::UNAVAILABLE);
        return 2;
    }
    let options = setup::Options {
        root: root.clone(),
        model: args.model.clone(),
        mode,
        resume: args.resume.clone(),
        force: args.force,
        ephemeral: args.ephemeral,
        demo: args.demo,
        profile: args.profile.clone(),
        spec_only: args.spec_only.or(args.report.then_some(false)),
        remember_mode: args.prompt.is_none() && !args.report && args.dump_request.is_none(),
    };
    if let Some(prompt) = &args.dump_request {
        return dump_request(options, prompt);
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    runtime.block_on(async move {
        let (mut agent, notes) = match setup::start(&options, None) {
            Ok(started) => started,
            Err(error) => {
                eprintln!("error: {error}");
                return 1;
            }
        };
        // piton: ExecutionBrief.interface
        let prompt = args.prompt.clone().or_else(|| args.report.then(|| piton_chat_core::brief::REPORT.to_string()));
        let code = match &prompt {
            Some(prompt) => {
                for note in &notes {
                    eprintln!("note: {note}");
                }
                let prompt = if prompt == "-" {
                    let mut text = String::new();
                    if let Err(error) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text) {
                        eprintln!("error: cannot read the prompt from stdin: {error}");
                        return 1;
                    }
                    text
                } else {
                    prompt.clone()
                };
                headless::run(&mut agent, &prompt, &headless::Options { approve: args.approve, json: args.json, report: args.report }).await
            }
            None => match crate::tui::run(agent, options, notes).await {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("error: {error}");
                    1
                }
            },
        };
        code
    })
}

/// Prints the request for a prompt as the provider would get it. It needs
/// no credential and sends nothing.
fn dump_request(mut options: setup::Options, prompt: &str) -> i32 {
    options.ephemeral = true;
    let offline: std::sync::Arc<dyn piton_chat_core::provider::Provider> = std::sync::Arc::new(piton_chat_core::provider::mock::Mock::new(Vec::new()));
    let (mut agent, notes) = match setup::start(&options, Some(offline)) {
        Ok(started) => started,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    for note in &notes {
        eprintln!("note: {note}");
    }
    for warning in &agent.settings.warnings {
        eprintln!("warning: {warning}");
    }
    let message = agent.prepare_user_message(prompt);
    agent.conversation.push(message);
    let request = agent.request();
    let protocol = agent.config.providers.get(&agent.model.provider).map(|p| p.protocol.clone()).unwrap_or_default();
    let body = piton_chat_core::provider::serialize(&protocol, &request);
    let text = piton_chat_core::secrets::redact(&serde_json::to_string_pretty(&body).unwrap_or_default(), &agent.ctx.secret_values);
    println!("{text}");
    eprintln!(
        "{} request for {} ({}), profile {}: ~{} tokens of system prompt, {} tools. Nothing was sent.",
        protocol,
        agent.model.id,
        agent.model_name,
        agent.config.harness.name,
        piton_chat_core::usage::estimate_tokens(&request.system),
        request.tools.len()
    );
    0
}

fn list_profiles(root: &std::path::Path, selected: Option<&str>) -> i32 {
    let config = match piton_chat_core::config::Config::load_with(root, &piton_chat_core::config::Overrides { profile: selected.map(str::to_string) }) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    for (name, profile) in piton_chat_core::profile::all(&config.user_profiles) {
        let mark = if name == config.harness.name { "*" } else { " " };
        let origin = if config.user_profiles.contains_key(&name) { "user" } else { "built in" };
        println!("{mark} {name:<12} {origin:<9} {}", profile.description.unwrap_or_default());
    }
    0
}

fn list_sessions(root: &std::path::Path) -> i32 {
    let sessions = session::list(root);
    if sessions.is_empty() {
        println!("No saved sessions for {}.", root.display());
        return 0;
    }
    for s in sessions {
        println!("{}  {}  {:<10} {:>4} messages  {}", s.id, s.created, s.model, s.messages, s.label());
    }
    0
}

fn show_session(root: &std::path::Path, id: &str) -> i32 {
    let found = match session::find(root, id) {
        Ok(found) => found,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let loaded = match session::load(&found.path) {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    println!("# Session {}\n", loaded.id);
    println!("- project: {}\n- model: {}\n- file: {}\n", loaded.root, loaded.model, found.path.display());
    for message in &loaded.conversation.messages {
        for block in &message.content {
            use piton_chat_core::provider::Block;
            match block {
                Block::Text { text } if text.starts_with("[Session note") => {}
                Block::Text { text } => println!("**{:?}:** {text}\n", message.role),
                Block::ToolUse { name, input, .. } => println!("**tool call:** `{name}` `{input}`\n"),
                Block::ToolResult { content, is_error, .. } => {
                    let first: Vec<&str> = content.lines().take(6).collect();
                    let mark = if *is_error { "error" } else { "result" };
                    println!("**{mark}:**\n\n```text\n{}\n```\n", first.join("\n"));
                }
                _ => {}
            }
        }
    }
    println!("{}", loaded.ledger.totals().report());
    0
}
