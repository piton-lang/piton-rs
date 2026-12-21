//! The slash commands and the results of the overlays.

use super::overlay::{self, Outcome, Overlay, Purpose};
use super::transcript::{Body, Level, Search, ToolState};
use super::{clipboard, inspector, panels, terminal, views, App, Background, Snapshot};
use piton_chat_core::agent::provider_for;
use piton_chat_core::permissions::Mode;
use piton_chat_core::setup;

impl App {
    // piton: Chat.interface
    pub async fn command(&mut self, line: &str) {
        let (name, rest) = match line.split_once(' ') {
            Some((name, rest)) => (name, rest.trim()),
            None => (line, ""),
        };
        let name = match name {
            "/resume" if rest.is_empty() => "/sessions",
            "/resume" => "/resume",
            "/cost" => "/usage",
            "/effort" | "/think" => "/reasoning",
            "/exit" => "/quit",
            other => other,
        };
        // piton: SpecificationOnlyMode.availability
        if !views::available(name) {
            self.error(piton_chat_core::workflow::UNAVAILABLE);
            return;
        }
        let full = views::commands().map(|(n, _, _)| *n).filter(|n| n.starts_with(name)).collect::<Vec<_>>();
        let name = match full.as_slice() {
            _ if name == "/resume" => name,
            _ if views::commands().any(|(n, _, _)| *n == name) => name,
            [one] => *one,
            [] => {
                self.error(format!("Unknown command {name}. /help lists the commands."));
                return;
            }
            many => {
                self.error(format!("{name} is ambiguous: {}", many.join(", ")));
                return;
            }
        };
        // The commands that need no agent.
        match name {
            // piton: ContextInspector.interaction
            "/inspector" => {
                match rest {
                    "library" => self.open_guidance(inspector::Mode::Library),
                    "context" => self.open_guidance(inspector::Mode::Context),
                    _ => self.toggle_inspector(),
                }
                return;
            }
            "/help" => {
                self.dialogs.overlay = Some(views::help(&self.look.theme));
                return;
            }
            "/config" => {
                self.requests.edit = Some(self.shared.config.user_path.clone());
                return;
            }
            "/continue" => {
                if self.turn.busy.is_some() {
                    if let Ok(mut queue) = self.shared.steer.lock() {
                        queue.push("Continue.".into());
                    }
                } else {
                    self.start_turn("Continue.".into());
                }
                return;
            }
            // piton: ImplementationLifecycle.completionBoundary
            "/report" if self.shared.snapshot.spec_only => {
                self.error("Spec-only mode is on, and the report needs an implementation context. /spec-only off turns the mode off.");
                return;
            }
            // piton: RequestBrief.choice
            "/before-writing" => {
                use piton_chat_core::understand::Choice;
                if rest.is_empty() {
                    self.dialogs.overlay = Some(views::before_writing(self.shared.config.before_writing));
                    return;
                }
                let Some((choice, key, label, _)) = Choice::ALL.into_iter().find(|c| c.1 == rest) else {
                    self.error("Use /before-writing [auto|no-research|off].");
                    return;
                };
                if choice == self.shared.config.before_writing {
                    return;
                }
                // The default needs no line in the file.
                let setting = if choice == Choice::default() { piton_chat_core::settings::Setting::Unset } else { piton_chat_core::settings::Setting::Text(key.into()) };
                if let Err(error) = piton_chat_core::settings::set(&self.shared.config.user_path, "before_writing", setting) {
                    self.error(format!("The choice was not saved: {error}"));
                    return;
                }
                self.apply_config().await;
                self.info(format!("Before writing: {label}. It applies to your next message."));
                return;
            }
            // piton: SpecificationOnlyMode.control
            "/spec-only" => {
                let on = match rest {
                    "" => !self.shared.snapshot.spec_only,
                    "on" => true,
                    "off" => false,
                    _ => {
                        self.error("Use /spec-only [on|off].");
                        return;
                    }
                };
                if on && !self.shared.config.harness.spec_first {
                    self.error("This profile has no specification-first workflow, so spec-only mode does not apply.");
                    return;
                }
                let agent = self.agent.clone();
                let result = match agent.try_lock() {
                    Ok(mut agent) => agent.set_spec_only(on),
                    Err(_) => {
                        self.shared.queue_change(piton_chat_core::live::Change::SpecOnly(on));
                        Ok(())
                    }
                };
                match result {
                    Ok(()) => {
                        self.shared.snapshot.spec_only = on;
                        if on {
                            self.info("Spec-only mode is on. The model changes only the specification, and nothing is implemented. /spec-only off ends it.");
                        } else {
                            self.info("Spec-only mode is off. The changes of the specification wait for implementation; ask to build them, or see /outstanding.");
                        }
                    }
                    Err(why) => self.error(why),
                }
                return;
            }
            "/report" => {
                if self.turn.busy.is_some() {
                    self.shared.queue_change(piton_chat_core::live::Change::Report);
                    self.info("The work ends at the next call. Only the report follows.");
                } else {
                    let agent = self.agent.clone();
                    agent.lock().await.end_work();
                    self.start_turn(piton_chat_core::brief::REPORT.into());
                }
                return;
            }
            "/quit" => {
                self.ask_quit();
                return;
            }
            "/suspend" => {
                self.requests.suspend = true;
                return;
            }
            "/mouse" => {
                self.layout.mouse = !self.layout.mouse;
                terminal::set_mouse(self.layout.mouse);
                if self.layout.mouse {
                    self.info("The interface has the mouse: the wheel scrolls, a drag selects and copies. /mouse gives it to the terminal.");
                } else {
                    self.info("The terminal has the mouse: its own selection works, and the wheel scrolls its history. /mouse takes it back.");
                }
                return;
            }
            "/copy" => {
                self.copy_command(rest);
                return;
            }
            "/search" => {
                self.transcript.search = Some(Search { query: rest.to_string(), ..Default::default() });
                self.transcript.find();
                self.jump_to_match();
                return;
            }
            "/sessions" => {
                self.toggle_panel(panels::Kind::Sessions, true);
                return;
            }
            "/build" => {
                self.build_command(rest);
                return;
            }
            "/test" => {
                self.test_command(rest);
                return;
            }
            "/import" => {
                self.import_command(rest);
                return;
            }
            "/diff" => {
                self.git_diff().await;
                return;
            }
            "/providers" => {
                self.open_providers();
                return;
            }
            "/judge" => {
                self.judge_command(rest);
                return;
            }
            "/web" => {
                self.web_command(rest).await;
                return;
            }
            "/models" => {
                self.open_models();
                return;
            }
            "/changes" => {
                self.toggle_panel(panels::Kind::Changes, true);
                return;
            }
            "/undo" => {
                match rest {
                    "" => self.undo_request(),
                    "edit" => self.undo_edit().await,
                    _ => self.error("Use /undo or /undo edit."),
                }
                return;
            }
            "/spec" if rest != "context" => {
                self.spec_command(rest);
                return;
            }
            _ => {}
        }
        // piton: Chat.interface
        // The settings change during a turn: the change waits in a queue
        // for the next step, and the views show the published state.
        if self.agent.try_lock().is_err() && self.live_command(name, rest) {
            return;
        }
        let agent = self.agent.clone();
        let Ok(mut agent) = agent.try_lock() else {
            self.error(format!("{name} waits for the turn to end; Esc interrupts it."));
            return;
        };
        match name {
            "/model" => {
                if rest.is_empty() {
                    let mut recent = Vec::new();
                    for s in self.panels.project_sessions().iter().take(30) {
                        if !recent.contains(&s.model) {
                            recent.push(s.model.clone());
                        }
                    }
                    self.dialogs.overlay = Some(views::models(&agent, &recent));
                    return;
                }
                let name = agent.config.models.keys().find(|k| *k == rest).cloned().or_else(|| agent.config.models.iter().find(|(_, m)| m.id == rest).map(|(k, _)| k.clone()));
                let Some(name) = name else {
                    drop(agent);
                    self.error(format!("Unknown model {rest}. /model lists them."));
                    return;
                };
                let result = agent.config.model(&name).cloned().and_then(|model| provider_for(&agent.config, &model)).and_then(|provider| agent.set_model(&name, provider));
                let snapshot = Snapshot::of(&agent);
                drop(agent);
                match result {
                    Ok(notices) => {
                        self.shared.snapshot = snapshot;
                        self.info(format!("Model: {} ({}) · {}.", self.shared.snapshot.model, self.shared.snapshot.model_id, self.shared.snapshot.reasoning));
                        for notice in notices {
                            self.say(notice, Level::Warning);
                        }
                    }
                    Err(error) => self.error(error),
                }
            }
            "/reasoning" => {
                if rest.is_empty() {
                    self.dialogs.overlay = Some(views::reasoning(&agent.published_state()));
                    return;
                }
                let choice = match rest {
                    "default" => piton_chat_core::profile::ReasoningChoice::default(),
                    "off" | "none" => piton_chat_core::profile::ReasoningChoice { enabled: Some(false), effort: None },
                    "on" => piton_chat_core::profile::ReasoningChoice { enabled: Some(true), effort: None },
                    effort => piton_chat_core::profile::ReasoningChoice { enabled: Some(true), effort: Some(effort.to_string()) },
                };
                let warnings = agent.set_reasoning(choice);
                self.shared.snapshot = Snapshot::of(&agent);
                drop(agent);
                self.info(format!("Reasoning: {}. It applies from the next request.", self.shared.snapshot.reasoning));
                for warning in warnings {
                    self.say(warning, Level::Warning);
                }
            }
            "/profile" => {
                if rest.is_empty() {
                    self.dialogs.overlay = Some(views::profiles(&agent));
                    return;
                }
                let mut options = self.shared.options.clone();
                options.profile = Some(rest.to_string());
                options.resume = agent.session.as_ref().map(|s| s.id.clone());
                // A profile with a model of its own switches to it.
                let base = agent.config.user_path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let profile_model = piton_chat_core::profile::resolve(rest, &agent.config.user_profiles, &base).ok().and_then(|h| h.model);
                options.model = Some(profile_model.unwrap_or_else(|| agent.model_name.clone()));
                options.mode = Some(agent.policy.mode);
                options.force = true;
                drop(agent);
                self.replace_agent(options, true, false).await;
            }
            "/reload" => {
                let mut options = self.shared.options.clone();
                options.profile = Some(agent.config.harness.name.clone());
                options.resume = agent.session.as_ref().map(|s| s.id.clone());
                options.model = Some(agent.model_name.clone());
                options.mode = Some(agent.policy.mode);
                options.force = true;
                drop(agent);
                self.replace_agent(options, true, false).await;
            }
            "/settings" => {
                drop(agent);
                self.open_settings();
            }
            "/context" => self.dialogs.overlay = Some(views::context(&agent, &self.look.theme)),
            "/usage" => self.dialogs.overlay = Some(views::usage(&agent.published_state(), &self.shared.ledger, self.turn.last_ledger, &self.look.theme)),
            "/prompt" => self.dialogs.overlay = Some(views::prompt(&agent, rest, &self.look.theme)),
            // piton: InstructionLibrary.inspection
            // piton: InstructionLibrary.inspection
            "/guidance" if rest.starts_with("why ") => {
                let name = rest["why ".len()..].trim();
                let inspector = agent.inspector.clone();
                drop(agent);
                let inspector = inspector.lock().unwrap();
                let roles: Vec<String> = ["author", "implementer", "reviewer"].iter().filter(|r| inspector.selections.contains_key(**r)).map(|r| r.to_string()).collect();
                let text = if roles.is_empty() { inspector.why("author", name) } else { roles.iter().map(|r| format!("{r}: {}", inspector.why(r, name))).collect::<Vec<_>>().join("\n\n") };
                drop(inspector);
                self.info(&text);
            }
            "/guidance" => self.dialogs.overlay = Some(views::guidance(&agent, &self.look.theme)),
            // piton: ExecutionBrief.interface
            "/budget" => {
                let state = agent.published_state();
                drop(agent);
                self.budget_command(rest, &state);
            }
            "/brief" => {
                if rest == "clear" {
                    agent.set_brief(None);
                    drop(agent);
                    self.info("The execution brief is cleared.");
                    return;
                }
                let text = match &agent.workflow.brief {
                    Some(brief) => format!("Execution brief (set by the specification author from your instructions): {}.\n{}", brief.summary(), brief.text()),
                    None => "No execution brief. The author sets one when you give instructions about the operation, such as to skip tests.".to_string(),
                };
                drop(agent);
                self.info(text);
            }
            // piton: IndependentReview.modes
            "/review" => {
                let mut words = rest.split_whitespace();
                match (words.next(), words.next()) {
                    (None, _) => self.dialogs.overlay = Some(views::review(&agent.published_state(), &self.look.theme)),
                    (Some("next"), mode) => match piton_chat_core::review::Mode::parse(mode.unwrap_or("always")) {
                        Some(mode) => {
                            agent.workflow.review_next = Some(mode);
                            drop(agent);
                            self.info(format!("The next handoff has review mode {}.", mode.as_str()));
                        }
                        None => {
                            drop(agent);
                            self.error("Use /review next [off|auto|always|explicit|adversarial].");
                        }
                    },
                    (Some(mode), _) => match piton_chat_core::review::Mode::parse(mode) {
                        Some(mode) => {
                            agent.config.harness.review.mode = Some(mode);
                            agent.write_manifest();
                            drop(agent);
                            self.info(format!("Review mode {} for this session. review.mode in the user file keeps it.", mode.as_str()));
                        }
                        None => {
                            drop(agent);
                            self.error("Use /review [off|auto|always|explicit|adversarial|next [mode]].");
                        }
                    },
                }
            }
            // piton: Chat.specificationFirst.roles
            "/roles" => {
                let mut words = rest.split_whitespace();
                match (words.next(), words.next()) {
                    (None, _) => {
                        let mut text = String::from("Role models (the providers and keys are those of the session):");
                        for role in [piton_chat_core::guidance::Role::Author, piton_chat_core::guidance::Role::Implementer, piton_chat_core::guidance::Role::Reviewer] {
                            let (name, model) = agent.role_model(role);
                            let own = if agent.role_models.contains_key(role.as_str()) { "" } else { ", the session model" };
                            text.push_str(&format!("\n  {}: {name} ({}{own})", role.as_str(), model.id));
                        }
                        drop(agent);
                        self.info(text);
                    }
                    (Some(role_name), Some(model_name)) => {
                        let Some(role) = piton_chat_core::guidance::Role::parse(role_name) else {
                            drop(agent);
                            self.error("The roles are author, implementer and reviewer.");
                            return;
                        };
                        let result = if model_name == "default" {
                            let session = agent.model_name.clone();
                            agent.set_role_model(role, &session, None)
                        } else {
                            let name = agent.config.models.keys().find(|k| *k == model_name).cloned().or_else(|| agent.config.models.iter().find(|(_, m)| m.id == model_name).map(|(k, _)| k.clone()));
                            match name {
                                Some(name) => agent.config.model(&name).cloned().and_then(|model| provider_for(&agent.config, &model)).and_then(|provider| agent.set_role_model(role, &name, Some(provider))),
                                None => Err(format!("Unknown model {model_name}. /models lists them.")),
                            }
                        };
                        drop(agent);
                        match result {
                            Ok(()) => self.info(format!("The {} uses {model_name} from its next context.", role.as_str())),
                            Err(error) => self.error(error),
                        }
                    }
                    _ => {
                        drop(agent);
                        self.error("Use /roles, or /roles <author|implementer|reviewer> <model|default>.");
                    }
                }
            }
            "/request" => self.dialogs.overlay = Some(views::request(&agent)),
            "/permissions" => self.dialogs.overlay = Some(views::permissions(&agent.published_state(), &self.look.theme)),
            "/tools" => self.dialogs.overlay = Some(views::tools(&agent, &self.look.theme)),
            "/rename" => {
                let Some(session) = &agent.session else {
                    drop(agent);
                    self.info("This session is not saved.");
                    return;
                };
                let path = session.path.clone();
                drop(agent);
                if rest.is_empty() {
                    self.dialogs.overlay = Some(rename_input(path));
                    return;
                }
                match piton_chat_core::session::rename(&path, rest) {
                    Ok(()) => self.info(format!("Session title: {rest}")),
                    Err(error) => self.error(error),
                }
            }
            // piton: ContextRenewal.interface
            "/renew" => {
                agent.renew_requested = true;
                drop(agent);
                self.info("The working context renews before the next request; the operation, its memory and the results stay.");
            }
            "/compact" => {
                let report = agent.compact("requested with /compact", true);
                self.shared.snapshot = Snapshot::of(&agent);
                drop(agent);
                match report {
                    Some(report) => self.info(report.describe()),
                    None => self.info("Nothing to compact."),
                }
            }
            "/status" => {
                let text = status_text(&agent);
                drop(agent);
                self.markdown_block(&text);
            }
            "/mode" => match Mode::parse(rest) {
                Some(mode) => {
                    agent.set_mode(mode);
                    self.shared.snapshot.mode = mode.as_str().into();
                    drop(agent);
                    self.info(format!("Permission mode: {}. The model learns it with your next message.", mode.as_str()));
                }
                None if rest.is_empty() => {
                    let (mode, commands) = (agent.policy.mode.as_str().to_string(), !agent.spec_first());
                    drop(agent);
                    self.dialogs.overlay = Some(views::modes(&mode, commands));
                }
                None => {
                    drop(agent);
                    self.error(format!("Unknown mode {rest}. The modes are read-only, ask, auto and full."));
                }
            },
            // piton: ImplementationLifecycle.state
            "/outstanding" => {
                let root = agent.ctx.root.clone();
                let Some(tools) = agent.ctx.piton.clone() else {
                    drop(agent);
                    self.info("This directory has no Piton specification, so nothing is outstanding.");
                    return;
                };
                drop(agent);
                let mut ledger = match piton_chat_core::ledger::Ledger::load(&root) {
                    Ok(Some(ledger)) => ledger,
                    Ok(None) => {
                        self.info("No implementation ledger yet: it starts with the first message of a session.");
                        return;
                    }
                    Err(fault) => {
                        self.error(fault);
                        return;
                    }
                };
                let (current, health) = tools.health();
                // piton: Build.entry
                if let Some(why) = health.missing_entry.clone() {
                    self.error(why);
                    return;
                }
                if let Some(target) = rest.strip_prefix("drop").map(str::trim).filter(|t| !t.is_empty()) {
                    let key = ledger.obligations(&current).into_iter().map(|o| o.key).chain(ledger.unconfirmed(&current)).find(|k| k == target || piton_chat_core::ledger::short(k) == target);
                    match key {
                        Some(key) => match ledger.drop_obligation(&key, &current, &health).and_then(|_| ledger.save()) {
                            Ok(()) => self.info(format!("{} is dropped: its current form counts as implemented.", piton_chat_core::ledger::short(&key))),
                            Err(error) => self.error(format!("The ledger was not saved: {error}")),
                        },
                        _ => self.error(format!("{target} has no open obligation. /outstanding lists them.")),
                    }
                    return;
                }
                let state = piton_chat_core::ledger::Standing::of(&ledger, &current, &health);
                if state.is_clean() {
                    self.info(piton_chat_core::ledger::listing(&state));
                    return;
                }
                let mut text = piton_chat_core::ledger::listing(&state);
                text.push_str("\n`/outstanding drop <name>` drops one: its current form then counts as implemented.");
                self.markdown_block(&text);
            }
            "/spec" => {
                // The task of the last handoff, as the implementer got it.
                let text = match (&agent.workflow.active, &agent.workflow.last) {
                    (Some(active), _) => format!("*The task of the implementation that runs now, as the implementer got it.*\n\n{}", active.handoff.task),
                    (None, Some(last)) => format!("*The task of the last handoff, as the implementer got it.*\n\n{}", last.task),
                    _ => String::new(),
                };
                drop(agent);
                if text.is_empty() {
                    self.info("No handoff yet: nothing went to an implementation in this session.");
                } else {
                    self.markdown_block(&text);
                }
            }
            "/session" => {
                let text = match &agent.session {
                    Some(session) => format!("Session {} · {} · {} messages", session.id, session.path.display(), agent.conversation.messages.len()),
                    None => "This session is not saved.".into(),
                };
                drop(agent);
                self.info(text);
            }
            "/resume" => {
                let mut options = self.shared.options.clone();
                options.resume = Some(rest.to_string());
                options.model = None;
                options.mode = Some(agent.policy.mode);
                agent.ctx.processes.stop_all();
                drop(agent);
                self.replace_agent(options, false, false).await;
            }
            "/new" => {
                let mut options = self.shared.options.clone();
                options.resume = None;
                options.model = Some(agent.model_name.clone());
                options.mode = Some(agent.policy.mode);
                options.profile = Some(agent.config.harness.name.clone());
                // piton: SpecificationOnlyMode.control
                options.spec_only = agent.spec_first().then_some(agent.spec_only);
                agent.ctx.processes.stop_all();
                drop(agent);
                self.replace_agent(options, false, false).await;
            }
            "/clear" => {
                agent.clear();
                self.shared.snapshot = Snapshot::of(&agent);
                drop(agent);
                self.transcript.clear();
                self.layout.selected = None;
                self.info("Cleared the conversation. The session file keeps the history.");
            }
            _ => {}
        }
    }

    /// `/copy`: the selection or the last answer; `/copy code` copies its
    /// last code block.
    fn copy_command(&mut self, rest: &str) {
        let index = self.layout.selected.or_else(|| self.transcript.entries.iter().rposition(|e| matches!(e.body, Body::Assistant { .. })));
        let Some(index) = index else {
            self.info("Nothing to copy yet.");
            return;
        };
        let entry = &self.transcript.entries[index];
        let text = if rest == "code" { entry.code_blocks().pop() } else { Some(entry.copy_text()) };
        match text {
            Some(text) if !text.is_empty() => {
                clipboard::copy(&text);
                self.info(format!("Copied {} to the clipboard of the terminal.", text::plural(text.lines().count().max(1), "line")));
            }
            _ => self.info("That entry has no code block."),
        }
    }

    /// `/spec`: outstanding work, the changes, or a declaration, from a
    /// blocking task.
    fn spec_command(&mut self, rest: &str) {
        if rest == "compare" {
            self.compare_command();
            return;
        }
        if self.spec_tool(rest) {
            return;
        }
        let Some(tools) = self.shared.ctx.piton.clone() else {
            self.info("This project has no Piton specifications.");
            return;
        };
        let rest = rest.to_string();
        let sender = self.channels.background.clone();
        tokio::task::spawn_blocking(move || {
            let (title, result) = if rest == "changes" || rest == "diff" {
                ("Changes since the last commit".to_string(), tools.call("piton_diff", &serde_json::json!({"from": "HEAD", "to": "working"})))
            } else if rest.is_empty() {
                match tools.call("piton_outstanding", &serde_json::json!({})) {
                    // Without a baseline the report shows the changes.
                    Ok(text) if text.contains("no implementation baseline") => {
                        ("Specification changes".to_string(), tools.call("piton_diff", &serde_json::json!({"from": "HEAD", "to": "working"})))
                    }
                    result => ("Outstanding work".to_string(), result),
                }
            } else {
                (rest.clone(), tools.call("piton_query", &serde_json::json!({"target": rest})))
            };
            let _ = sender.send(Background::Text(title, result));
        });
    }

    /// Acts on the result of a key in an overlay.
    pub async fn on_outcome(&mut self, outcome: Outcome) {
        let Some(outcome) = self.manage_outcome(outcome).await else { return };
        let Some(outcome) = self.import_outcome(outcome).await else { return };
        let Some(outcome) = self.build_outcome(outcome).await else { return };
        let Some(outcome) = self.spec_outcome(outcome) else { return };
        let Some(outcome) = self.test_outcome(outcome).await else { return };
        match outcome {
            Outcome::Stay => {}
            Outcome::Close => self.dialogs.overlay = None,
            Outcome::Chosen(purpose, key) => {
                self.dialogs.overlay = None;
                match purpose {
                    Purpose::Palette => {
                        let needs_argument = views::commands().any(|(n, a, _)| *n == key && a.starts_with('<'));
                        if needs_argument {
                            self.composer.set(&format!("{key} "));
                        } else {
                            self.command(&key).await;
                        }
                    }
                    Purpose::Model => match key.as_str() {
                        "@add-model" => self.open_models(),
                        // The current model needs no change.
                        name if name == self.shared.snapshot.model => {}
                        name => {
                            let provider = self.shared.config.models.get(name).map(|m| m.provider.clone()).unwrap_or_default();
                            if self.shared.config.models.contains_key(name) && !self.shared.config.has_credential(&provider) {
                                self.resolve_model(name);
                            } else {
                                self.command(&format!("/model {name}")).await;
                            }
                        }
                    },
                    Purpose::Profile => self.command(&format!("/profile {key}")).await,
                    Purpose::Reasoning => self.command(&format!("/reasoning {key}")).await,
                    Purpose::BeforeWriting => self.command(&format!("/before-writing {key}")).await,
                    Purpose::AccessMode => self.command(&format!("/mode {key}")).await,
                    Purpose::Sessions => {
                        let path = std::path::PathBuf::from(&key);
                        let id = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        self.command(&format!("/resume {id}")).await;
                    }
                    Purpose::EditFile(path) => self.requests.edit = Some(path),
                    Purpose::Follow => self.select_declaration(&key),
                    _ => {}
                }
            }
            Outcome::Extra(Purpose::Sessions, 'r', key) => self.dialogs.overlay = Some(rename_input(key.into())),
            Outcome::Extra(Purpose::Sessions, 'd', key) => self.confirm_delete(&key, None),
            Outcome::Settings(act) => self.settings_act(act).await,
            Outcome::Extra(..) => {}
            Outcome::Submitted(Purpose::Rename(path), value) => match piton_chat_core::session::rename(&path, &value) {
                Ok(()) => {
                    self.dialogs.overlay = None;
                    self.info(format!("Session title: {}", value.trim()));
                    self.load_sessions(true);
                }
                Err(error) => self.input_error(error),
            },
            Outcome::Submitted(..) => self.dialogs.overlay = None,
            // piton: Workstation.interaction
            Outcome::Confirmed(Purpose::StopTurn) => {
                self.dialogs.overlay = None;
                self.interrupt();
            }
            Outcome::Confirmed(Purpose::Quit) => {
                self.dialogs.overlay = None;
                self.requests.quit = true;
            }
            Outcome::Confirmed(Purpose::Delete(path)) => {
                self.dialogs.overlay = None;
                match piton_chat_core::session::delete(&path) {
                    Ok(()) => {
                        self.info(format!("Deleted {}.", path.display()));
                        self.load_sessions(true);
                    }
                    Err(error) => self.error(error),
                }
            }
            Outcome::Confirmed(Purpose::Undo(calls)) => {
                self.dialogs.overlay = None;
                self.revert(&calls).await;
            }
            Outcome::Confirmed(_) => self.dialogs.overlay = None,
            Outcome::Saved(..) => self.dialogs.overlay = None,
            // piton: Workstation.views
            // Models and Providers are two tabs of one dialog. Each tab keeps
            // its search and its selection.
            Outcome::Tab(purpose, _) => {
                self.dialogs.remember_tab();
                match purpose {
                    Purpose::Model => self.open_providers(),
                    Purpose::Providers => self.command("/model").await,
                    _ => {}
                }
                self.dialogs.restore_tab();
            }
        }
    }

    /// Asks before a session is deleted. The open session cannot go.
    pub fn confirm_delete(&mut self, key: &str, label: Option<String>) {
        let current = self.shared.snapshot.session.clone();
        let path = std::path::PathBuf::from(key);
        if path.file_stem().is_some_and(|s| s.to_string_lossy() == current) {
            self.dialogs.overlay = None;
            self.error("This is the open session; /new first, then delete it.");
            return;
        }
        let label = label
            .or_else(|| match &self.dialogs.overlay {
                Some(Overlay::Picker(picker)) => picker.entries.iter().find(|e| e.key == key).map(|e| format!("“{}” ({})", e.label, e.detail)),
                _ => None,
            })
            .unwrap_or_else(|| key.to_string());
        self.dialogs.overlay = Some(Overlay::Confirm(overlay::Confirm {
            title: "Delete the session".into(),
            text: format!("Delete {label}? Its file and history go; you cannot undo this."),
            purpose: Purpose::Delete(path),
        }));
    }

    fn input_error(&mut self, error: String) {
        if let Some(Overlay::Input(input)) = &mut self.dialogs.overlay {
            input.error = Some(error);
        } else {
            self.error(error);
        }
    }

    /// The end of the external editor.
    pub async fn edited(&mut self, path: &std::path::Path, result: Result<(), String>) {
        if let Err(error) = result {
            self.error(error);
            return;
        }
        let user_path = self.shared.config.user_path.clone();
        let prompt_file = self.shared.config.harness.base.as_ref().and_then(|b| b.source.strip_prefix("file ")).map(std::path::PathBuf::from);
        if path == user_path || prompt_file.as_deref() == Some(path) {
            match piton_chat_core::config::read_user(&user_path) {
                Ok(_) => {
                    self.info(format!("Saved {}. Reading the configuration again.", path.display()));
                    self.command("/reload").await;
                }
                Err(error) => self.error(format!("{} has a problem, so this session keeps its settings: {error}", path.display())),
            }
        } else {
            self.info(format!("Edited {}.", path.display()));
            if piton_chat_core::workflow::is_specification(&path.to_string_lossy()) {
                self.load_spec();
            }
        }
    }

    /// Starts a new agent. With `same`, it continues the same session; with
    /// `quiet`, it shows no notice.
    pub async fn replace_agent(&mut self, options: setup::Options, same: bool, quiet: bool) {
        match setup::start(&options, None) {
            Ok((mut agent, notes)) => {
                if same {
                    // The old agent wrote to the same file; it now stops.
                    let mut old = self.agent.lock().await;
                    if old.session.is_none() {
                        // A session without a file has no copy to resume,
                        // so the conversation moves to the new agent.
                        agent.conversation = std::mem::take(&mut old.conversation);
                        agent.ledger = old.ledger.clone();
                    }
                    old.session = None;
                    // piton: SpecificationOnlyMode.control
                    // The choice of the user is newer than the options.
                    let on = old.spec_only && agent.spec_first();
                    agent.apply_spec_only(on);
                }
                self.cache_agent(&agent);
                self.look.theme = super::Theme::named(&self.look.appearance.theme);
                self.transcript.touch_all();
                self.shared.options = options.clone();
                self.shared.options.resume = None;
                *self.agent.lock().await = agent;
                if !same {
                    self.transcript.clear();
                    self.layout.selected = None;
                    self.replay().await;
                    self.panels.reset();
                    self.scan();
                }
                if quiet {
                    return;
                }
                self.say(format!("Session {} · {} · profile {}", self.shared.snapshot.session, self.shared.snapshot.model, self.shared.snapshot.profile), Level::Accent);
                for note in notes {
                    self.info(note);
                }
            }
            Err(error) => self.error(error),
        }
    }

    async fn git_diff(&mut self) {
        let output = tokio::process::Command::new("git").arg("-C").arg(&self.shared.root).args(["diff", "--no-color", "--no-ext-diff"]).output().await;
        match output {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.trim().is_empty() {
                    self.info("No unstaged changes in the working tree (git diff is empty).");
                    return;
                }
                // Each file renders as a diff with its own highlighting.
                let mut lines = Vec::new();
                for part in split_git_diff(&text) {
                    let (path, body) = part;
                    let (added, removed) = super::diff::counts(&body);
                    lines.push(ratatui::text::Line::from(vec![
                        ratatui::text::Span::styled(path.clone(), if path.ends_with(".pi") { self.look.theme.specification } else { self.look.theme.heading }),
                        ratatui::text::Span::styled(format!("  +{added}"), self.look.theme.added),
                        ratatui::text::Span::styled(format!(" -{removed}"), self.look.theme.removed),
                    ]));
                    lines.extend(super::diff::render(&body, &path, self.layout.page_width(), 400, &self.look.theme));
                    lines.push(ratatui::text::Line::default());
                }
                self.transcript.push(Body::Lines(lines), false);
            }
            Ok(output) => self.error(format!("git diff failed: {}", String::from_utf8_lossy(&output.stderr).trim())),
            Err(error) => self.error(format!("cannot run git: {error}")),
        }
    }

    /// Asks before it reverts every edit of the last request that changed
    /// files.
    // piton: Chat.interface.undo
    fn undo_request(&mut self) {
        if self.turn.busy.is_some() {
            self.info("The agent still works. Esc interrupts it, and then /undo reverts the request.");
            return;
        }
        let calls = self.transcript.applied_edits();
        let Some((last, _)) = calls.last().copied() else {
            self.info("No applied edit to revert.");
            return;
        };
        let starts = |b: &Body| matches!(b, Body::User { steered: false, .. });
        let start = self.transcript.entries[..last].iter().rposition(|e| starts(&e.body)).unwrap_or(0);
        let calls: Vec<_> = calls.into_iter().filter(|(index, _)| *index >= start).collect();
        let combined = match combine(&self.transcript.changes_of(&calls)) {
            Ok(combined) => combined,
            Err(path) => {
                self.error(format!("Cannot revert the request: something else changed {path} between its edits. /undo edit reverts the last edit."));
                return;
            }
        };
        let request = match &self.transcript.entries[start].body {
            Body::User { text, .. } => text::truncate(text.lines().next().unwrap_or(""), 60, "…"),
            _ => "the last request".into(),
        };
        let mut lines = vec![request, String::new()];
        lines.extend(combined.iter().take(12).map(|c| format!("{} {}", if c.before_text.is_none() { "delete " } else { "restore" }, c.path)));
        if combined.len() > 12 {
            lines.push(format!("and {} more", combined.len() - 12));
        }
        self.dialogs.overlay = Some(Overlay::Confirm(overlay::Confirm { title: format!("Undo this request? {}", text::plural(combined.len(), "file")), text: lines.join("\n"), purpose: Purpose::Undo(calls) }));
    }

    /// Reverts the last applied edit.
    async fn undo_edit(&mut self) {
        match self.transcript.applied_edits().pop() {
            Some(call) => self.revert(&[call]).await,
            None => self.info("No applied edit to revert."),
        }
    }

    /// Reverts calls in one step, if each file still has the text that they
    /// wrote.
    async fn revert(&mut self, calls: &[(usize, usize)]) {
        let changes = match combine(&self.transcript.changes_of(calls)) {
            Ok(changes) => changes,
            Err(path) => {
                self.error(format!("Cannot revert: something else changed {path} between the edits."));
                return;
            }
        };
        let root = self.shared.root.clone();
        let mut ops = Vec::new();
        let mut expected = std::collections::BTreeMap::new();
        for change in &changes {
            let path = root.join(&change.path);
            expected.insert(path.clone(), change.after_revision.clone());
            ops.push(match &change.before_text {
                Some(before) => piton_source::edit::Op::Write { path, content: before.clone() },
                None => piton_source::edit::Op::Delete { path },
            });
        }
        let set = piton_source::edit::ChangeSet { ops, expected, require_observation: false };
        let result = piton_source::edit::plan(&root, &set).and_then(|plan| piton_source::edit::apply(&plan));
        match result {
            Ok(applied) => {
                for (index, place) in calls {
                    if let Body::Tools(tools) = &mut self.transcript.entries[*index].body {
                        tools[*place].state = ToolState::Reverted;
                    }
                    self.transcript.touch(*index);
                }
                let files: Vec<String> = applied.iter().map(|c| c.path.clone()).collect();
                for change in &applied {
                    self.shared.ctx.observe(&root.join(&change.path), change.after_revision.clone());
                }
                self.load_spec();
                let what = if calls.len() == 1 { "your last edit" } else { "every edit of that request" };
                match self.agent.clone().try_lock() {
                    Ok(mut agent) => agent.add_note(format!("Session note: the user reverted {what}, in {}. Read the files again before you change them, and do not apply the edit again unless the user asks.", files.join(", "))),
                    Err(_) => self.say("The model learns of the revert at its next read of the files.", Level::Warning),
                }
                self.info(format!("Reverted: {}.", files.join(", ")));
            }
            Err(error) => self.error(format!("Cannot revert: {error}. Nothing was changed.")),
        }
    }
}

/// One change for each file: from its first text to its last revision. An
/// error names a file that something else changed between the edits.
fn combine(changes: &[piton_source::edit::FileChange]) -> Result<Vec<piton_source::edit::FileChange>, String> {
    let mut out: Vec<piton_source::edit::FileChange> = Vec::new();
    for change in changes {
        match out.iter_mut().find(|c| c.path == change.path) {
            Some(first) if first.after_revision == change.before_revision => first.after_revision = change.after_revision.clone(),
            Some(_) => return Err(change.path.clone()),
            None => out.push(change.clone()),
        }
    }
    // A file that the request created and deleted again is as it was.
    out.retain(|c| c.before_revision != c.after_revision);
    Ok(out)
}

use super::text;

fn rename_input(path: std::path::PathBuf) -> Overlay {
    Overlay::Input(overlay::Input { title: "Rename the session".into(), purpose: Purpose::Rename(path), help: "A title for the session browser.".into(), value: String::new(), error: None })
}

fn status_text(agent: &piton_chat_core::agent::Agent) -> String {
    let last = &agent.last;
    let mut text = format!(
        "- model: **{}** (`{}`, {} protocol)\n- mode: {}\n- project: `{}`\n",
        agent.model_name,
        agent.model.id,
        agent.provider.protocol(),
        agent.policy.mode.as_str(),
        agent.ctx.root.display()
    );
    match &agent.session {
        Some(session) => text.push_str(&format!("- session: {} (`{}`)\n", session.id, session.path.display())),
        None => text.push_str("- session: not saved\n"),
    }
    if let Some(price) = &agent.model.pricing {
        text.push_str(&format!(
            "- price: ${} in / ${} out / ${} cache read per M tokens ({})\n",
            price.input,
            price.output,
            price.cache_read.map(|p| p.to_string()).unwrap_or_else(|| "?".into()),
            agent.model.pricing_source.clone().unwrap_or_else(|| "user configuration".into())
        ));
    } else {
        text.push_str("- price: unknown (/models adds prices)\n");
    }
    if last.stop.is_some() {
        text.push_str(&format!(
            "- last request: {} ms, first event after {} ms, served by {}, id {}\n",
            last.elapsed_ms,
            last.first_event_ms.map(|m| m.to_string()).unwrap_or_else(|| "?".into()),
            last.model.clone().unwrap_or_else(|| "?".into()),
            last.request_id.clone().unwrap_or_else(|| "?".into())
        ));
    }
    text.push_str(&format!("- Piton specifications: {}\n", if agent.ctx.piton.is_some() { "yes" } else { "no" }));
    text.push_str(&format!("- configuration: `{}`", agent.config.user_path.display()));
    if let Some(path) = &agent.config.project_path {
        text.push_str(&format!(" and `{}`", path.display()));
    }
    text.push('\n');
    text
}

/// The parts of a `git diff`: the path and the unified diff of each file.
fn split_git_diff(text: &str) -> Vec<(String, String)> {
    let mut parts: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.rsplit(" b/").next().unwrap_or(rest).to_string();
            parts.push((path, String::new()));
            continue;
        }
        if let Some((_, body)) = parts.last_mut() {
            if line.starts_with("index ") || line.starts_with("--- ") || line.starts_with("+++ ") {
                continue;
            }
            body.push_str(line);
            body.push('\n');
        }
    }
    parts
}

impl App {
    // piton: Chat.interface
    /// A command that changes or shows a setting while a turn runs. True
    /// when it handled the command.
    fn live_command(&mut self, name: &str, rest: &str) -> bool {
        use piton_chat_core::live::Change;
        let Some(state) = self.shared.view_state(&self.agent) else { return false };
        match name {
            "/mode" => match Mode::parse(rest) {
                Some(mode) => {
                    self.shared.queue_change(Change::Mode(mode));
                    self.shared.snapshot.mode = mode.as_str().into();
                    self.info(format!("Permission mode: {}. It decides the next action of this turn, and the model learns it with the next results.", mode.as_str()));
                }
                None if rest.is_empty() => self.dialogs.overlay = Some(views::modes(&self.shared.snapshot.mode.clone(), !self.shared.config.harness.spec_first)),
                None => self.error(format!("Unknown mode {rest}. The modes are read-only, ask, auto and full.")),
            },
            "/reasoning" => {
                if rest.is_empty() {
                    self.dialogs.overlay = Some(views::reasoning(&state));
                } else {
                    let choice = reasoning_choice(rest);
                    self.shared.queue_change(Change::Reasoning(choice));
                    self.info("Reasoning changes from the next request of this turn.");
                }
            }
            "/review" => {
                let mut words = rest.split_whitespace();
                match (words.next(), words.next()) {
                    (None, _) => self.dialogs.overlay = Some(views::review(&state, &self.look.theme)),
                    (Some("next"), mode) => match piton_chat_core::review::Mode::parse(mode.unwrap_or("always")) {
                        Some(mode) => {
                            self.shared.queue_change(Change::ReviewNext(mode));
                            self.info(format!("The next handoff has review mode {}.", mode.as_str()));
                        }
                        None => self.error("Use /review next [off|auto|always|explicit|adversarial]."),
                    },
                    (Some(mode), _) => match piton_chat_core::review::Mode::parse(mode) {
                        Some(mode) => {
                            self.shared.queue_change(Change::Review(mode));
                            self.shared.snapshot.review = mode.as_str().into();
                            self.info(format!("Review mode {} from the next step of this turn.", mode.as_str()));
                        }
                        None => self.error("Use /review [off|auto|always|explicit|adversarial|next [mode]]."),
                    },
                }
            }
            "/budget" => self.budget_command(rest, &state),
            "/brief" if rest == "clear" => {
                self.shared.queue_change(Change::ClearBrief);
                self.info("The execution brief is cleared from the next step of this turn.");
            }
            "/usage" => self.dialogs.overlay = Some(views::usage(&state, &self.shared.ledger, self.turn.last_ledger, &self.look.theme)),
            "/settings" => self.open_settings(),
            "/permissions" => self.dialogs.overlay = Some(views::permissions(&state, &self.look.theme)),
            _ => return false,
        }
        true
    }

    /// `/budget [dollars|off]`: the cost budget of the session.
    fn budget_command(&mut self, rest: &str, state: &piton_chat_core::live::Published) {
        let budget = match rest.trim().trim_start_matches('$') {
            "" => {
                let now = state.config.limits.max_cost.map(|b| format!("${b:.2}")).unwrap_or_else(|| "none".into());
                self.info(format!("Budget: {now}. /budget <dollars> sets it for this session, /budget off removes it; limits.max_cost in the user file keeps it."));
                return;
            }
            "off" | "none" => None,
            value => match value.parse::<f64>() {
                Ok(v) if v > 0.0 => Some(v),
                _ => {
                    self.error("Use /budget <dollars>, such as /budget 5, or /budget off.");
                    return;
                }
            },
        };
        let text = budget.map(|b| format!("${b:.2}")).unwrap_or_else(|| "none".into());
        match self.agent.clone().try_lock() {
            Ok(mut agent) => {
                agent.live.lock().unwrap().push(piton_chat_core::live::Change::Budget(budget));
                agent.apply_live();
            }
            Err(_) => self.shared.queue_change(piton_chat_core::live::Change::Budget(budget)),
        }
        self.info(format!("Budget for this session: {text}. It applies from the next step."));
    }
}

/// The reasoning choice of a word of /reasoning.
fn reasoning_choice(rest: &str) -> piton_chat_core::profile::ReasoningChoice {
    match rest {
        "default" => piton_chat_core::profile::ReasoningChoice::default(),
        "off" | "none" => piton_chat_core::profile::ReasoningChoice { enabled: Some(false), effort: None },
        "on" => piton_chat_core::profile::ReasoningChoice { enabled: Some(true), effort: None },
        effort => piton_chat_core::profile::ReasoningChoice { enabled: Some(true), effort: Some(effort.to_string()) },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn git_diff_splits_by_file() {
        let text = "diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/s.pi b/s.pi\n@@ -1 +1 @@\n-c\n+d\n";
        let parts = super::split_git_diff(text);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, "x.rs");
        assert!(parts[0].1.starts_with("@@"));
        assert_eq!(parts[1].0, "s.pi");
    }
}

#[cfg(test)]
mod undo_tests {
    use super::combine;
    use piton_source::edit::FileChange;

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange { path: path.into(), action: "modified", before_revision: before.map(str::to_string), after_revision: after.map(str::to_string), before_text: before.map(|b| format!("text {b}")), added: 0, removed: 0, diff: String::new() }
    }

    #[test]
    fn a_request_goes_back_to_the_first_text_of_each_file() {
        let changes = [change("a", Some("1"), Some("2")), change("b", None, Some("1")), change("a", Some("2"), Some("3")), change("c", None, Some("1")), change("c", Some("1"), None)];
        let all = combine(&changes).unwrap();
        assert_eq!(all.iter().map(|c| (c.path.as_str(), c.before_text.as_deref(), c.after_revision.as_deref())).collect::<Vec<_>>(), [("a", Some("text 1"), Some("3")), ("b", None, Some("1"))]);
    }

    #[test]
    fn a_change_from_outside_between_the_edits_refuses() {
        assert_eq!(combine(&[change("a", Some("1"), Some("2")), change("a", Some("9"), Some("3"))]).unwrap_err(), "a");
    }
}
