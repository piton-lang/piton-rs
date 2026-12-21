//! The terminal interface.
//!
//! Events drive it. Keys, mouse events, agent events, permission questions,
//! the end of a turn and the results of background work arrive on channels.
//! The agent runs its turn in a task of its own, and slow work runs in
//! blocking tasks. Thus the keys never wait for the network, a tool, a file
//! scan or a query of the specification.
//!
//! The screen draws only after a change, at most about 60 times each
//! second. A clock ticks only while something animates, so an idle
//! interface uses no processor time.

pub mod build;
pub mod clipboard;
pub mod commands;
pub mod complete;
pub mod composer;
pub mod dialogs;
pub mod diff;
pub mod draw;
pub mod entries;
pub mod highlight;
pub mod import;
mod judge;
pub mod input;
pub mod layout;
pub mod manage;
pub mod web;
pub mod markdown;
pub mod overlay;
pub mod inspector;
pub mod menu;
pub mod palette;
pub mod question;
pub mod registry;
pub mod requests;
pub mod screens;
pub mod settings;
pub mod shared;
pub mod sheet;
pub mod spec;
pub mod widgets;
pub mod panels;
pub mod terminal;
pub mod testing;
pub mod text;
pub mod theme;
pub mod transcript;
pub mod turn;
pub mod views;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::EventStream;
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::style::Style;
use ratatui::Terminal;
use tokio::sync::{mpsc, oneshot, Mutex};

use piton_chat_core::agent::{Agent, AgentEvent, Approver, TurnEnd};
use piton_chat_core::permissions::{Action, Answer, Mode};
use piton_chat_core::provider::{Block, BoxFuture, Role};
use piton_chat_core::setup;
use composer::Composer;
use overlay::Overlay;
use theme::Theme;
use transcript::{Body, Level, Tool, ToolState, Transcript};

/// What the status line shows. The turn task sends a fresh one at its end.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub model: String,
    pub model_id: String,
    pub mode: String,
    pub tokens: u64,
    pub window: u64,
    pub session: String,
    pub profile: String,
    pub reasoning: String,
    /// The review mode, for the check of the Review menu.
    pub review: String,
    /// The session writes only the specification.
    pub spec_only: bool,
    /// The findings of the reviews of the last user message, with the round.
    pub findings: Vec<(String, piton_chat_core::review::Finding)>,
}

impl Snapshot {
    fn of(agent: &Agent) -> Snapshot {
        Snapshot {
            model: agent.model_name.clone(),
            model_id: agent.model.id.clone(),
            mode: agent.policy.mode.as_str().into(),
            tokens: agent.estimate(),
            window: agent.model.context_window,
            session: agent.session.as_ref().map(|s| s.id.clone()).unwrap_or_else(|| "not saved".into()),
            profile: agent.config.harness.name.clone(),
            reasoning: agent.settings.label(),
            review: agent.review_mode().0.as_str().to_string(),
            spec_only: agent.spec_only,
            findings: {
                let mut rounds: Vec<&piton_chat_core::review::Round> = agent.workflow.outcomes.iter().flat_map(|(_, o)| o.reviews.iter()).collect();
                if let Some(active) = &agent.workflow.active {
                    rounds.extend(active.rounds.iter());
                }
                rounds.iter().flat_map(|r| r.findings.iter().map(move |f| (format!("round {}", r.number), f.clone()))).collect()
            },
        }
    }
}

pub enum Done {
    Turn(TurnEnd, Snapshot),
    /// A connection test: its number, the provider and the models.
    Probe(u64, String, Result<Vec<piton_chat_core::probe::Discovered>, String>),
}

/// The results of work that ran in the background.
pub enum Background {
    Files(Vec<String>),
    Spec { current: piton_query::snapshot::SpecSnapshot, baseline: piton_query::snapshot::SpecSnapshot },
    SessionSearch(u64, Vec<PathBuf>),
    /// The sessions of the project, or with true those of the others.
    Sessions(Vec<piton_chat_core::session::Summary>, bool),
    Text(String, Result<String, String>),
    /// The preview of an import of a project.
    ImportPreview(PathBuf, piton_chat_core::import::Preview),
    ImportCoverage(String),
    /// The prompt of a build.
    Handover(Result<piton_chat_core::handover::Handover, String>),
    /// The record of a build: how many declarations still wait.
    Recorded(Result<usize, String>),
    Tests(Result<testing::Listing, String>),
    /// An event of a test run, with the number of the run.
    TestEvent(u64, serde_json::Value),
    TestsEnded(u64, Option<String>),
    /// A new test is in its file or not, and whether a run follows.
    TestSaved(testing::Draft, Result<piton_chat_core::test_files::Saved, String>, bool),
    TestDeleted(Result<piton_chat_core::test_files::Saved, String>),
    /// Every test, and the one that the list selects.
    TestList(Vec<piton_chat_core::test_files::Known>, Option<String>),
    Specification(spec::Report),
}

/// What a turn works on.
pub enum Work {
    Message(String),
    /// The import of the project, after a compiler index when the user chose
    /// it. With `compare`, the comparison of the code with the specification.
    Import { index: bool, compare: bool },
}

pub use layout::{Areas, Drag, Focus};
pub use turn::Busy;

/// The state of the interface. Each part owns its state; the methods of
/// `App` join the parts.
pub struct App {
    pub agent: Arc<Mutex<Agent>>,
    pub shared: shared::Shared,
    pub channels: shared::Channels,
    pub look: theme::Look,
    pub transcript: Transcript,
    pub composer: Composer,
    pub completion: complete::Completion,
    pub turn: turn::Turn,
    pub question: question::Question,
    pub dialogs: dialogs::Dialogs,
    pub panels: panels::Panels,
    /// The Guidance view: the context inspector.
    pub sidebar: inspector::Sidebar,
    pub screens: screens::Screens,
    pub layout: layout::Layout,
    pub requests: requests::Requests,
}

struct TuiApprover {
    sender: mpsc::UnboundedSender<question::Pending>,
}

impl Approver for TuiApprover {
    fn ask<'a>(&'a self, action: &'a Action, reason: Option<&'a str>) -> BoxFuture<'a, Answer> {
        Box::pin(async move {
            let (sender, receiver) = oneshot::channel();
            if self.sender.send((action.clone(), reason.map(str::to_string), sender)).is_err() {
                return Answer::Deny;
            }
            receiver.await.unwrap_or(Answer::Deny)
        })
    }
}

impl App {
    fn push(&mut self, body: Body) -> usize {
        let implementer = self.turn.implementing && !matches!(body, Body::User { .. } | Body::Summary(_));
        self.transcript.push(body, implementer)
    }

    pub fn notice(&mut self, text: impl Into<String>, style: Style) {
        let level = if style == self.look.theme.error {
            Level::Error
        } else if style == self.look.theme.warning {
            Level::Warning
        } else if style == self.look.theme.accent {
            Level::Accent
        } else {
            Level::Info
        };
        self.say(text, level);
    }

    pub fn say(&mut self, text: impl Into<String>, level: Level) {
        let text = text.into();
        let text = text.trim().to_string();
        self.push(Body::Notice { text, level });
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.say(text, Level::Info);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.say(text, Level::Error);
    }

    pub fn markdown_block(&mut self, text: &str) {
        self.push(Body::Markdown(text.to_string()));
    }

    /// The theme with the bar colour of the mode.
    pub fn shown_theme(&self) -> Theme {
        self.look.shown(self.shared.snapshot.spec_only)
    }

    /// True while something on the screen moves.
    pub fn animating(&self) -> bool {
        self.turn.busy.is_some() || self.screens.tests.is_running() || self.dialogs.overlay.as_ref().is_some_and(|o| matches!(o, Overlay::Busy(_)))
    }

    // piton: Chat.interface
    fn on_event(&mut self, event: AgentEvent) {
        let implementing = self.turn.implementing;
        match event {
            AgentEvent::Text(text) | AgentEvent::Thinking(text) if text.is_empty() => {}
            AgentEvent::Text(piece) => {
                self.turn.set_phase("writing the answer");
                self.transcript.add_text(&piece, implementing);
            }
            AgentEvent::Thinking(piece) => {
                self.turn.set_phase("thinking");
                self.transcript.add_thinking(&piece, implementing);
            }
            AgentEvent::ToolStreaming { id, name } => {
                self.transcript.close_assistant();
                self.turn.set_phase(&format!("preparing a call: {}", entries::verb(&name).to_lowercase()));
                let tool = Tool::new(id, name, serde_json::Value::Null, ToolState::Streaming { bytes: 0 });
                self.transcript.add_tool(tool, implementing);
            }
            AgentEvent::ToolInputBytes { id, bytes } => self.transcript.tool_bytes(&id, bytes),
            AgentEvent::ToolRunning { id, name, input } => {
                self.transcript.close_assistant();
                self.turn.set_phase(&entries::action(&name, &input));
                self.transcript.tool_running(id, name, input, implementing);
            }
            AgentEvent::CommandLine(line) => self.transcript.command_line(line),
            AgentEvent::ToolDone { id, output, .. } => {
                self.transcript.tool_done(&id, output);
                self.turn.set_phase("waiting for the model");
            }
            AgentEvent::Retry { attempt, wait_ms, reason } => {
                self.say(format!("retry {attempt} in {:.1}s: {reason}", wait_ms as f64 / 1000.0), Level::Warning);
            }
            AgentEvent::Usage(record) => {
                // The requests of the author show the size of the context.
                if record.usage.is_reported() && record.role.as_deref().is_none_or(|r| r == "author") {
                    self.shared.snapshot.tokens = record.usage.total_input() + record.usage.output.unwrap_or(0);
                }
                self.shared.ledger.push(record);
            }
            AgentEvent::Compacted(report) => {
                self.info(report.describe());
            }
            // piton: ContextRenewal.interface
            AgentEvent::Renewed(report) => self.info(report.describe()),
            AgentEvent::Notice(text) => self.info(text),
            AgentEvent::Phase(phase) => {
                // The steps before the author works are no implementation.
                self.turn.implementing = ![piton_chat_core::workflow::Context::Specification.label(), "knowledge selection", "strategy comparison"].contains(&phase.as_str());
                self.turn.phase = phase;
            }
            // piton: IndependentReview.flow
            // The review has no structured event; its lines show as notes.
            AgentEvent::Workflow(text) if text.contains("review") => self.info(text),
            // The structured events below show the same facts.
            AgentEvent::Workflow(_) => {}
            AgentEvent::Formatted(files) => self.transcript.formatted(files),
            AgentEvent::Status(text) => self.turn.status = Some(text),
            AgentEvent::Handoff(scope) => {
                self.transcript.close_assistant();
                self.turn.implementing = false;
                self.push(Body::Handoff { scope, result: None, started: Instant::now(), ms: None });
                self.turn.implementing = true;
            }
            AgentEvent::HandoffDone(result) => {
                self.turn.implementing = false;
                self.transcript.end_handoff(&result);
                self.push(Body::Outcome(result));
            }
            // The inspector reads its state at each frame.
            AgentEvent::Context => {}
            AgentEvent::Steered(messages) => {
                self.transcript.close_assistant();
                for text in messages {
                    self.transcript.push(Body::User { text, steered: true }, false);
                }
            }
        }
    }

    pub fn answer(&mut self, answer: Answer) {
        if let Some((action, _, reply)) = self.question.pending.take() {
            let word = match answer {
                Answer::Once => "allowed once".to_string(),
                Answer::Session => "allowed for this session".to_string(),
                Answer::Always => "allowed from now on (saved to the user configuration)".to_string(),
                Answer::Deny => "denied".to_string(),
                Answer::Mode(mode) => {
                    self.shared.snapshot.mode = mode.as_str().into();
                    format!("the session is in {} mode now; the action is decided again under it", mode.as_str())
                }
            };
            let level = if answer == Answer::Deny { Level::Warning } else { Level::Info };
            self.say(format!("{}: {word}", action.describe()), level);
            let _ = reply.send(answer);
        }
    }

    /// Shift-Tab: edit, then auto, then read-only. Full mode needs /mode
    /// full, so one key never turns off all the questions.
    pub fn cycle_mode(&mut self) {
        let agent = self.agent.clone();
        let current = Mode::parse(&self.shared.snapshot.mode).unwrap_or(Mode::Ask);
        let next = match current {
            Mode::Ask => Mode::Auto,
            Mode::Auto => Mode::ReadOnly,
            Mode::ReadOnly | Mode::Full => Mode::Ask,
        };
        // piton: Chat.interface
        // During a turn the change waits in the queue for the next step.
        match agent.try_lock() {
            Ok(mut agent) => agent.set_mode(next),
            Err(_) => self.shared.queue_change(piton_chat_core::live::Change::Mode(next)),
        }
        self.shared.snapshot.mode = next.as_str().into();
        let text = match next {
            Mode::Auto => "auto: safe commands run without a question; risky ones ask with the reason",
            Mode::ReadOnly => "read-only: no edits and no commands",
            _ => "edit: edits run; each command asks unless you allowed it",
        };
        self.info(format!("Permission mode {text}."));
    }

    pub fn interrupt(&mut self) {
        if self.question.pending.is_some() {
            self.answer(Answer::Deny);
        }
        if let Some(busy) = &self.turn.busy {
            if !busy.cancel.is_cancelled() {
                busy.cancel.cancel();
                self.turn.set_phase("stopping");
            }
        }
    }

    /// Esc during a turn: asks before the turn stops. Ctrl-C stops at once.
    // piton: Workstation.interaction
    pub fn ask_stop(&mut self) {
        if self.turn.busy.as_ref().is_some_and(|b| !b.cancel.is_cancelled()) {
            let text = "The agent stops after its current step. What it wrote so far stays. Ctrl-C stops without this question.".into();
            self.dialogs.overlay = Some(Overlay::Confirm(overlay::Confirm { title: "Stop the agent?".into(), text, purpose: overlay::Purpose::StopTurn }));
        }
    }

    /// Ctrl-Q, the menu and /quit: asks first when the exit loses a turn,
    /// a run of the tests or a draft.
    // piton: Workstation.interaction
    pub fn ask_quit(&mut self) {
        let mut lost = Vec::new();
        if self.turn.busy.is_some() {
            lost.push("the turn stops");
        }
        if self.screens.tests.is_running() {
            lost.push("the tests stop");
        }
        if !self.composer.is_empty() {
            lost.push("the draft in the composer is lost");
        }
        match quit_question(&lost) {
            None => self.requests.quit = true,
            Some(text) => self.dialogs.overlay = Some(Overlay::Confirm(overlay::Confirm { title: "Quit Piton Chat?".into(), text, purpose: overlay::Purpose::Quit })),
        }
    }

    /// Ctrl-C: interrupt, else clear, else quit on a second press.
    pub fn ctrl_c(&mut self) {
        // piton: Workstation.keys
        if self.question.pending.is_none() {
            if let Some(text) = self.composer.copy() {
                clipboard::copy(&text);
                self.info(format!("Copied {} to the clipboard of the terminal.", text::plural(text.lines().count().max(1), "line")));
                return;
            }
        }
        if self.turn.busy.is_some() || self.question.pending.is_some() {
            self.interrupt();
        } else if !self.composer.is_empty() {
            self.composer.clear();
        } else if self.requests.armed() {
            self.requests.quit = true;
        } else {
            self.requests.quit_armed = Some(Instant::now());
            self.info("Press Ctrl-C again to quit.");
            return;
        }
        self.requests.quit_armed = None;
    }

    pub async fn submit(&mut self, text: String) {
        self.composer.remember(&text);
        if text.starts_with('/') && !text.starts_with("//") {
            self.command(text.trim()).await;
            return;
        }
        if self.turn.busy.is_some() {
            if let Ok(mut queue) = self.shared.steer.lock() {
                queue.push(text);
            }
            return;
        }
        self.start_turn(text);
    }

    pub fn start_turn(&mut self, text: String) {
        self.launch(Work::Message(text));
    }

    /// Starts a turn, or the import of the menu. Both have one end, one
    /// cancel and one way to ask.
    pub fn launch(&mut self, work: Work) {
        self.turn.implementing = false;
        match &work {
            Work::Message(text) => self.transcript.push(Body::User { text: text.clone(), steered: false }, false),
            Work::Import { compare, .. } => self.transcript.push(Body::User { text: if *compare { "Implementation, Compare against spec" } else { "Project, Import" }.into(), steered: false }, false),
        };
        self.transcript.to_bottom();
        self.turn.start = (self.transcript.entries.len() - 1, self.shared.ledger.records.len(), Instant::now());
        self.turn.status = None;
        self.turn.last_end = None;
        let cancel = piton_source::process::Cancel::new();
        self.turn.busy = Some(Busy { since: Instant::now(), cancel: cancel.clone(), phase: "waiting for the model".into() });
        let agent = self.agent.clone();
        let events = self.channels.events.clone();
        let approver = TuiApprover { sender: self.channels.approvals.clone() };
        let done = self.channels.done.clone();
        let watched = self.agent.clone();
        let reported = self.channels.done.clone();
        let turn = tokio::spawn(async move {
            let mut agent = agent.lock().await;
            let end = match work {
                Work::Message(text) => agent.run(&text, &cancel, &events, &approver).await,
                Work::Import { index, compare } => {
                    if index {
                        agent.index_source(&cancel, &events).await;
                    }
                    agent.run_import(compare, &cancel, &events, &approver).await
                }
            };
            // A change that came after the last step holds for the session.
            agent.apply_live();
            let snapshot = Snapshot::of(&agent);
            drop(agent);
            let _ = done.send(Done::Turn(end, snapshot));
        });
        // piton: ExecutionReliability.waits
        // A panic of the turn ends it as failed, so the interface never
        // stays busy without a turn.
        tokio::spawn(async move {
            if let Err(error) = turn.await {
                let agent = watched.lock().await;
                let snapshot = Snapshot::of(&agent);
                drop(agent);
                let why = if error.is_panic() {
                    // piton: Chat.interface
                    // The panic hook keeps the screen and the message.
                    let message = terminal::take_panic().map(|m| format!(": {m}")).unwrap_or_default();
                    format!("an internal error of Piton Chat (a panic{message}); the session log has the work so far")
                } else {
                    "the turn task ended".into()
                };
                let _ = reported.send(Done::Turn(TurnEnd::Failed { error: why, message: String::new() }, snapshot));
            }
        });
    }

    async fn turn_ended(&mut self, end: TurnEnd, snapshot: Snapshot) {
        self.transcript.close_assistant();
        self.turn.busy = None;
        self.turn.implementing = false;
        self.turn.phase.clear();
        self.shared.snapshot = snapshot;
        self.transcript.stop_live();
        // The workspace shows the new messages of the current session.
        self.load_sessions(false);
        self.turn.last_end = match &end {
            TurnEnd::Done => None,
            TurnEnd::Cancelled => Some(("Interrupted".into(), self.look.theme.warning)),
            TurnEnd::Limit(_) => Some(("Stopped at a limit".into(), self.look.theme.warning)),
            TurnEnd::Refused => Some(("Declined by the model".into(), self.look.theme.warning)),
            TurnEnd::Failed { .. } => Some(("Failed".into(), self.look.theme.error)),
        };
        match end {
            TurnEnd::Done => {}
            TurnEnd::Cancelled => self.say("Interrupted. The work so far is kept; send a message to continue.", Level::Warning),
            TurnEnd::Limit(why) => self.say(format!("Stopped: {why}. Send a message to continue."), Level::Warning),
            TurnEnd::Refused => self.say("The model declined this request.", Level::Warning),
            TurnEnd::Failed { error, message } => {
                self.error(format!("Error: {error}"));
                if !message.is_empty() {
                    // The message did not reach the model. It goes back to
                    // the composer, so nothing is lost.
                    if self.transcript.withdraw_message() {
                        self.layout.selected = None;
                    }
                    if self.composer.is_empty() {
                        self.composer.set(&message);
                    }
                    self.info("Your message is back in the composer.");
                }
            }
        }
        if self.look.appearance.turn_summary {
            if let Some(summary) = self.turn.summary(&self.transcript, &self.shared.ledger) {
                self.transcript.push(Body::Summary(summary), false);
            }
        }
        self.turn.last_ledger = self.turn.start.1;
        if self.screens.manage.pending_reload {
            self.reload_agent().await;
        }
        self.panels.turn_ended();
        self.tests_turn_ended();
        // The messages that did not reach the model start the next turn.
        let queued: Vec<String> = self.shared.steer.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        if !queued.is_empty() {
            self.start_turn(queued.join("\n\n"));
        }
    }

    /// Shows the conversation of a resumed session.
    async fn replay(&mut self) {
        let agent = self.agent.clone();
        let agent = agent.lock().await;
        let mut bodies = Vec::new();
        for message in &agent.conversation.messages {
            match message.role {
                Role::User => {
                    let text: String = message
                        .content
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text } if !text.starts_with("[Session note") => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !text.is_empty() {
                        bodies.push(Body::User { text, steered: false });
                    }
                }
                Role::Assistant => {
                    let text = message.text();
                    if !text.is_empty() {
                        bodies.push(Body::Assistant { text, thinking: String::new(), streaming: false, think_started: None, think_ms: None });
                    }
                    for (id, name, input) in message.tool_uses() {
                        let result = agent.conversation.results.get(id);
                        let mut tool = Tool::new(id.to_string(), name.to_string(), input.clone(), ToolState::Done);
                        if let Some(result) = result {
                            tool.summary = result.summary.clone();
                        }
                        bodies.push(Body::Tools(vec![tool]));
                    }
                }
            }
        }
        drop(agent);
        for body in bodies {
            match body {
                Body::Tools(tools) => {
                    for tool in tools {
                        self.transcript.add_tool(tool, false);
                    }
                }
                body => {
                    self.transcript.push(body, false);
                }
            }
        }
    }

    /// Reads the values that the input path needs without the lock.
    fn cache_agent(&mut self, agent: &Agent) {
        self.shared.cache(agent);
        self.look.appearance = agent.config.appearance.clone();
        let sources = &mut self.completion.sources;
        sources.models = agent.config.models.iter().map(|(name, m)| (name.clone(), m.id.clone())).collect();
        sources.profiles = piton_chat_core::profile::all(&agent.config.user_profiles).into_keys().collect();
    }

    /// Starts the scans that completion and the panels use.
    pub fn scan(&mut self) {
        let root = self.shared.root.clone();
        let sender = self.channels.background.clone();
        tokio::task::spawn_blocking(move || {
            let files = piton_source::walk::Walk::new(&root).limit(20_000).files().files;
            let files = files.iter().map(|f| piton_source::relative(&root, f)).collect();
            let _ = sender.send(Background::Files(files));
        });
        self.load_spec();
        // The workspace lists the sessions of the project.
        self.load_sessions(false);
    }

    pub fn load_spec(&mut self) {
        let Some(tools) = self.shared.ctx.piton.clone() else { return };
        let sender = self.channels.background.clone();
        tokio::task::spawn_blocking(move || {
            let current = tools.snapshot();
            let baseline = tools.baseline_snapshot().unwrap_or_default();
            let _ = sender.send(Background::Spec { current, baseline });
        });
    }

    fn on_background(&mut self, result: Background) {
        match result {
            Background::Files(files) => {
                let mut directories: Vec<String> = files.iter().filter_map(|f| Path::new(f).parent()).map(|p| p.to_string_lossy().into_owned()).filter(|d| !d.is_empty()).collect();
                directories.sort();
                directories.dedup();
                self.completion.sources.directories = directories;
                self.completion.sources.files = files;
            }
            Background::Spec { current, baseline } => {
                self.completion.sources.declarations = current
                    .declarations
                    .values()
                    .filter(|d| !d.is_abstract || d.exported)
                    .map(|d| {
                        let name = d.key.rsplit('#').next().unwrap_or(&d.key).to_string();
                        let description = d.resolved.get("description").and_then(|v| v.as_str()).map(|s| s.lines().next().unwrap_or("").to_string()).unwrap_or_default();
                        (name, d.key.clone(), description)
                    })
                    .collect();
                self.panels.set_spec(current, baseline);
            }
            Background::Handover(result) => self.handover_read(result),
            Background::Recorded(result) => self.recorded(result),
            Background::Specification(report) => self.spec_report(report),
            Background::Tests(result) => self.tests_read(result),
            Background::TestEvent(generation, event) => self.test_event(generation, &event),
            Background::TestsEnded(generation, problem) => self.tests_ended(generation, problem),
            Background::TestSaved(draft, result, run) => self.test_saved(draft, result, run),
            Background::TestDeleted(result) => self.test_deleted(result),
            Background::TestList(tests, selected) => self.show_tests(tests, selected),
            result @ (Background::ImportPreview(..) | Background::ImportCoverage(_)) => self.import_read(result),
            Background::Sessions(list, others) => self.sessions_read(list, others),
            Background::SessionSearch(generation, paths) => self.panels.session_matches(generation, paths),
            Background::Text(title, result) => match result {
                Ok(text) => {
                    self.markdown_block(&format!("**{title}**\n\n{text}"));
                }
                Err(error) => self.error(error),
            },
        }
    }
}

/// The `git status` lines of the work tree, or none.
/// The text of the question before quit, or none when the exit loses no
/// work.
fn quit_question(lost: &[&str]) -> Option<String> {
    if lost.is_empty() {
        return None;
    }
    let mut what = lost.join(", ");
    if let Some(first) = what.get(..1) {
        what = first.to_uppercase() + &what[1..];
    }
    Some(format!("{what}."))
}

fn git_status(root: &Path) -> Vec<String> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain=v1"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// Opens a file in `$VISUAL`, `$EDITOR` or `vi`, and waits for it.
fn edit_file(path: &Path, line: Option<usize>) -> Result<(), String> {
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| "vi".into());
    let mut words = editor.split_whitespace();
    let program = words.next().unwrap_or("vi");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // These take the line as +N before the file. Another editor only gets
    // the file.
    let name = Path::new(program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let line = line.filter(|_| ["vi", "vim", "nvim", "nano", "emacs", "emacsclient", "micro", "kak"].contains(&name.as_str())).map(|l| format!("+{l}"));
    let status = std::process::Command::new(program).args(words).args(line).arg(path).status().map_err(|e| format!("cannot start {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} ended with {status}"))
    }
}

/// Runs the interface until the user quits.
pub async fn run(agent: Agent, options: setup::Options, notes: Vec<String>) -> Result<(), String> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err("the interactive interface needs a terminal; use -p for a prompt without one".into());
    }
    // The syntax sets load in the background before the first code block.
    std::thread::spawn(highlight::warm_up);
    terminal::install_panic_hook();
    terminal::set_title(&agent.ctx.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    terminal::enter(true).map_err(|e| e.to_string())?;
    let guard = terminal::Guard;
    let mut screen = Terminal::new(CrosstermBackend::new(std::io::stdout())).map_err(|e| e.to_string())?;
    screen.clear().map_err(|e| e.to_string())?;

    let (events_tx, mut events_rx) = mpsc::unbounded_channel();
    let (approvals_tx, mut approvals_rx) = mpsc::unbounded_channel();
    let (done_tx, mut done_rx) = mpsc::unbounded_channel();
    let (background_tx, mut background_rx) = mpsc::unbounded_channel();
    let model_provider = agent.model.provider.clone();
    let root = agent.ctx.root.clone();
    let history_path = (!options.ephemeral && !options.demo).then(|| piton_chat_core::session::project_dir(&root).join("history.json"));
    let history: Vec<String> = history_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let composer = Composer::with_history(history, history_path);
    // piton: Workstation.themes
    let look = theme::Look { theme: Theme::named(&agent.config.appearance.theme), appearance: agent.config.appearance.clone() };
    let mut panels = panels::Panels::default();
    panels.before = git_status(&root);
    let mut app = App {
        shared: shared::Shared::new(&agent, options),
        channels: shared::Channels { events: events_tx, approvals: approvals_tx, done: done_tx, background: background_tx },
        look,
        transcript: Transcript::new(),
        composer,
        completion: complete::Completion::default(),
        turn: turn::Turn::default(),
        question: question::Question::default(),
        dialogs: dialogs::Dialogs::default(),
        panels,
        sidebar: inspector::Sidebar::new(),
        screens: screens::Screens::default(),
        layout: layout::Layout::default(),
        requests: requests::Requests::default(),
        agent: Arc::new(Mutex::new(agent)),
    };
    {
        let agent = app.agent.clone();
        let agent = agent.lock().await;
        app.cache_agent(&agent);
    }
    app.replay().await;
    // The empty state stays quiet: the status line names the model and the
    // mode, and only the notes of the start show here.
    for note in notes {
        app.info(note);
    }
    app.maybe_onboard(&model_provider);
    app.scan();

    let mut input = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(80));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut dirty = true;
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let frame = Duration::from_millis(16);
    let ended = terminal::ended();
    tokio::pin!(ended);
    while !app.requests.quit {
        let wait = frame.saturating_sub(last_draw.elapsed());
        tokio::select! {
            biased;
            event = input.next() => {
                match event {
                    Some(Ok(event)) => {
                        if app.on_terminal(event).await {
                            dirty = true;
                        }
                    }
                    Some(Err(error)) => {
                        app.error(format!("terminal error: {error}"));
                        dirty = true;
                    }
                    None => break,
                }
            }
            Some((action, reason, reply)) = approvals_rx.recv() => {
                // piton: ExecutionReliability.waits
                // The question takes the screen: an open view, dialog or menu
                // closes, and the composer keeps its draft.
                if app.sheet_open() {
                    app.close_sheet();
                }
                // A closed settings window applies what it wrote, as Esc does.
                if app.dialogs.overlay.take().is_some() {
                    app.settings_closed().await;
                }
                app.dialogs.menu.open = None;
                app.question.pending = Some((action, reason, reply));
                app.question.since = Some(Instant::now());
                terminal::alert("Piton Chat is waiting for your answer");
                dirty = true;
            }
            Some(done) = done_rx.recv() => {
                match done {
                    Done::Turn(end, snapshot) => {
                        app.turn_ended(end, snapshot).await;
                        app.refresh_import();
                    }
                    Done::Probe(generation, name, result) => app.probe_done(generation, name, result),
                }
                dirty = true;
            }
            Some(event) = events_rx.recv() => {
                app.on_event(event);
                // Many small events arrive together; take them all now.
                while let Ok(event) = events_rx.try_recv() {
                    app.on_event(event);
                }
                app.refresh_import();
                dirty = true;
            }
            Some(result) = background_rx.recv() => {
                app.on_background(result);
                dirty = true;
            }
            _ = tick.tick(), if app.animating() => dirty = true,
            // piton: Chat.interface
            // SIGTERM or SIGHUP end the session as a quit does, and the
            // terminal comes back.
            _ = &mut ended => break,
            _ = tokio::time::sleep(wait), if dirty && !wait.is_zero() => {}
        }
        if let Some(command) = app.requests.command.take() {
            app.command(&command).await;
            dirty = true;
        }
        if let Some(path) = app.requests.edit.take() {
            // The editor gets the terminal. The input stream stops, and the
            // screen and the raw mode go. They come back after the editor.
            drop(input);
            let mouse = terminal::mouse();
            terminal::restore();
            let result = edit_file(&path, app.requests.edit_line.take());
            let _ = terminal::enter(mouse);
            let _ = screen.clear();
            input = EventStream::new();
            app.edited(&path, result).await;
            dirty = true;
        }
        if let Some(launch) = app.requests.terminal.take() {
            // The agent gets the terminal, as the editor does.
            drop(input);
            let mouse = terminal::mouse();
            terminal::restore();
            let result = build::run_with_terminal(&launch, &app.shared.root);
            let _ = terminal::enter(mouse);
            let _ = screen.clear();
            input = EventStream::new();
            app.returned(&launch, result).await;
            dirty = true;
        }
        if std::mem::take(&mut app.requests.suspend) {
            drop(input);
            let _ = terminal::suspend();
            let _ = screen.clear();
            input = EventStream::new();
            dirty = true;
        }
        if dirty && last_draw.elapsed() >= frame {
            screen.draw(|f| draw::draw(f, &mut app)).map_err(|e| e.to_string())?;
            last_draw = Instant::now();
            dirty = false;
        }
    }
    // Stop the turn and the background processes before the exit.
    if let Some(busy) = &app.turn.busy {
        busy.cancel.cancel();
    }
    app.screens.tests.stop();
    app.shared.ctx.processes.stop_all();
    drop(screen);
    drop(guard);
    let totals = app.shared.ledger.totals();
    if totals.requests > 0 {
        println!("{}", totals.report());
    }
    if let Some(web) = app.shared.ctx.web.usage().text() {
        println!("{web}");
    }
    if app.shared.snapshot.session != "not saved" {
        println!("Session {} · resume with: piton chat --resume {}", app.shared.snapshot.session, app.shared.snapshot.session);
    }
    Ok(())
}

#[cfg(test)]
mod quit_tests {
    use super::quit_question;

    // piton: Workstation.interaction
    #[test]
    fn quit_asks_only_when_work_is_lost() {
        assert_eq!(quit_question(&[]), None);
        let text = quit_question(&["the turn stops", "the draft in the composer is lost"]).unwrap();
        assert!(text.starts_with("The turn stops, the draft in the composer is lost."), "{text}");
    }
}
