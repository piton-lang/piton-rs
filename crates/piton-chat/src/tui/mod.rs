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
pub mod diff;
pub mod draw;
pub mod entries;
pub mod highlight;
pub mod import;
mod judge;
pub mod input;
pub mod manage;
pub mod web;
pub mod markdown;
pub mod overlay;
pub mod inspector;
pub mod menu;
pub mod palette;
pub mod registry;
pub mod settings;
pub mod sheet;
pub mod spec;
pub mod widgets;
pub mod panels;
pub mod terminal;
pub mod testing;
pub mod text;
pub mod theme;
pub mod transcript;
pub mod views;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::EventStream;
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::Terminal;
use tokio::sync::{mpsc, oneshot, Mutex};

use crate::agent::{Agent, AgentEvent, Approver, TurnEnd};
use crate::permissions::{Action, Answer, Mode};
use crate::provider::{Block, BoxFuture, Role};
use crate::setup;
use crate::usage::Ledger;
use composer::Composer;
use overlay::Overlay;
use theme::Theme;
use transcript::{Body, Level, Tool, ToolState, Transcript};

pub struct Busy {
    pub since: Instant,
    pub cancel: piton_source::process::Cancel,
    pub phase: String,
}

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
    pub findings: Vec<(String, crate::review::Finding)>,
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
                let mut rounds: Vec<&crate::review::Round> = agent.workflow.outcomes.iter().flat_map(|(_, o)| o.reviews.iter()).collect();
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
    Probe(u64, String, Result<Vec<crate::probe::Discovered>, String>),
}

/// The results of work that ran in the background.
pub enum Background {
    Files(Vec<String>),
    Spec { current: piton_query::snapshot::SpecSnapshot, baseline: piton_query::snapshot::SpecSnapshot },
    SessionSearch(u64, Vec<PathBuf>),
    /// The sessions of the project, or with true those of the others.
    Sessions(Vec<crate::session::Summary>, bool),
    Text(String, Result<String, String>),
    /// The preview of an import of a project.
    ImportPreview(PathBuf, crate::import::Preview),
    ImportCoverage(String),
    /// The prompt of a build.
    Handover(Result<crate::handover::Handover, String>),
    /// The record of a build: how many declarations still wait.
    Recorded(Result<usize, String>),
    Tests(Result<testing::Listing, String>),
    /// An event of a test run, with the number of the run.
    TestEvent(u64, serde_json::Value),
    TestsEnded(u64, Option<String>),
    /// A new test is in its file or not, and whether a run follows.
    TestSaved(testing::Draft, Result<crate::test_files::Saved, String>, bool),
    TestDeleted(Result<crate::test_files::Saved, String>),
    /// Every test, and the one that the list selects.
    TestList(Vec<crate::test_files::Known>, Option<String>),
    Specification(spec::Report),
}

/// What a turn works on.
pub enum Work {
    Message(String),
    /// The import of the project, after a compiler index when the user chose
    /// it.
    Import { index: bool },
}

/// The keyboard focus: the composer, or a view that opened on demand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Focus {
    Composer,
    /// A list view: changes, activity, resume or the specification.
    Panel,
    /// The Guidance view.
    Inspector,
}

/// A drag selection in the conversation: absolute line and column.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub from: (usize, usize),
    pub to: (usize, usize),
    pub moved: bool,
}

/// Where the last frame put each part, for the mouse.
#[derive(Default, Clone)]
pub struct Areas {
    pub transcript: Rect,
    pub panel: Rect,
    pub composer: Rect,
    pub top: usize,
    /// Areas that a click runs a command in, with the command.
    pub keys: Vec<(Rect, String)>,
    /// The tabs of the open view, for the mouse.
    pub tabs: Vec<Rect>,
}

type Question = (Action, Option<String>, oneshot::Sender<Answer>);

pub struct App {
    pub agent: Arc<Mutex<Agent>>,
    pub options: setup::Options,
    pub theme: Theme,
    pub transcript: Transcript,
    pub composer: Composer,
    pub busy: Option<Busy>,
    /// The question that waits: the action, the reason of auto mode, and
    /// the channel of the answer.
    pub approval: Option<Question>,
    /// When the question that waits arrived.
    pub approval_since: Option<Instant>,
    /// The messages for the turn that runs. The agent shares the list and
    /// takes them at a tool boundary.
    pub steer: Arc<std::sync::Mutex<Vec<String>>>,
    /// Changes of settings for the running turn.
    pub live: crate::live::Queue,
    /// The setting state that the agent published last.
    pub published: Arc<std::sync::Mutex<Option<crate::live::Published>>>,
    pub snapshot: Snapshot,
    pub ledger: Ledger,
    quit_armed: Option<Instant>,
    /// The first press of f in a permission question.
    full_asked: bool,
    pub quit: bool,
    pub overlay: Option<Overlay>,
    /// The selected entry of the conversation.
    pub selected: Option<usize>,
    /// Where the current turn started: the entry count, the ledger count
    /// and the time.
    turn_start: (usize, usize, Instant),
    last_turn_ledger: usize,
    /// `git status` lines at the start, for the changes.
    pub before: Vec<String>,
    /// A file to open in the external editor at the next loop pass.
    edit_request: Option<PathBuf>,
    /// The line where the editor opens the file, when it can.
    edit_line: Option<usize>,
    /// The errors or the unused parts of the list that is open.
    spec_findings: Vec<spec::Finding>,
    suspend_request: bool,
    /// A program that gets the terminal at the next loop pass.
    terminal_request: Option<crate::handover::Launch>,
    /// The prompt of the dialog that is open, or of the last build.
    handover: Option<crate::handover::Handover>,
    /// The note of the user for the agent that gets it.
    note: String,
    pub tests: testing::Tests,
    /// The tests of the dialog that is open.
    test_listing: Option<testing::Listing>,
    /// The tests of the list, and the one in the dialog.
    test_list: Vec<crate::test_files::Known>,
    test_edited: Option<crate::test_files::Known>,
    /// The next run starts without its dialog.
    test_at_once: bool,
    pub appearance: crate::config::Appearance,
    /// The configuration of the user file, for the management views. The
    /// agent has its own copy; it changes only between turns.
    pub config: crate::config::Config,
    pub manage: manage::Manage,
    pub form_base: Option<crate::config::ModelConfig>,
    /// A command that runs after the current key or event.
    pub pending_command: Option<String>,
    /// The context that runs: specification, implementation or
    /// verification.
    pub phase: String,
    /// The status of the turn from the harness, for the turn summary.
    status: Option<String>,
    /// The entries that follow belong to the implementer.
    implementing: bool,
    /// Values that the input path reads without the lock of the agent.
    pub root: PathBuf,
    pub ctx: Arc<crate::tools::ToolContext>,
    pub sources: complete::Sources,
    pub completion: complete::Completion,
    pub panels: panels::Panels,
    /// The Guidance view: the context inspector.
    pub sidebar: inspector::Sidebar,
    /// The search and the selection of each tab of a dialog, by tab label.
    pub tab_memory: std::collections::HashMap<String, (String, usize)>,
    /// How the last turn ended, when it did not end well.
    pub last_end: Option<(String, Style)>,
    /// The menu bar and its open menu.
    pub menu: menu::MenuState,
    /// The findings of the last review, kept after the turn.
    pub findings: Vec<(String, crate::review::Finding)>,
    /// The theme that the user chose with /theme, for the state file.
    pub chosen_theme: String,
    /// The settings window changed the file, and the session has the older
    /// values.
    pub settings_changed: bool,
    /// The state that the agent records at each request.
    pub inspector: crate::inspect::Handle,
    pub focus: Focus,
    pub drag: Option<Drag>,
    pub areas: Areas,
    pub mouse: bool,
    /// The height of the conversation in the last frame.
    pub page: usize,
    history_path: Option<PathBuf>,
    events: mpsc::UnboundedSender<AgentEvent>,
    approvals: mpsc::UnboundedSender<Question>,
    pub done: mpsc::UnboundedSender<Done>,
    pub background: mpsc::UnboundedSender<Background>,
    /// The coverage of the import, as the last read gave it.
    pub import_coverage: Option<String>,
}

struct TuiApprover {
    sender: mpsc::UnboundedSender<Question>,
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
        let implementer = self.implementing && !matches!(body, Body::User { .. } | Body::Summary(_));
        self.transcript.push(body, implementer)
    }

    pub fn notice(&mut self, text: impl Into<String>, style: Style) {
        let level = if style == self.theme.error {
            Level::Error
        } else if style == self.theme.warning {
            Level::Warning
        } else if style == self.theme.accent {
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
        if self.snapshot.spec_only {
            self.theme.clone().spec_only()
        } else {
            self.theme.clone()
        }
    }

    /// True while something on the screen moves.
    pub fn animating(&self) -> bool {
        self.busy.is_some() || self.tests.is_running() || self.overlay.as_ref().is_some_and(|o| matches!(o, Overlay::Busy(_)))
    }

    pub fn queued(&self) -> Vec<String> {
        self.steer.lock().map(|q| q.clone()).unwrap_or_default()
    }

    fn assistant_mut(&mut self) -> Option<usize> {
        let index = self.transcript.entries.len().checked_sub(1)?;
        match &self.transcript.entries[index].body {
            Body::Assistant { streaming: true, .. } => Some(index),
            _ => None,
        }
    }

    fn close_assistant(&mut self) {
        if let Some(index) = self.assistant_mut() {
            if let Body::Assistant { streaming, think_started, think_ms, .. } = &mut self.transcript.entries[index].body {
                *streaming = false;
                if let (Some(start), None) = (think_started, &think_ms) {
                    *think_ms = Some(start.elapsed().as_millis() as u64);
                }
            }
            self.transcript.touch(index);
        }
    }

    fn set_phase(&mut self, phase: &str) {
        if let Some(busy) = &mut self.busy {
            if busy.phase != phase {
                busy.phase = phase.to_string();
            }
        }
    }

    fn new_tool(id: String, name: String, input: serde_json::Value, state: ToolState) -> Tool {
        Tool {
            id,
            name,
            input,
            summary: String::new(),
            state,
            started: Instant::now(),
            elapsed_ms: None,
            output: Vec::new(),
            output_total: 0,
            content: String::new(),
            changes: Vec::new(),
        }
    }

    // piton: Chat.interface
    fn on_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::Text(text) | AgentEvent::Thinking(text) if text.is_empty() => {}
            AgentEvent::Text(piece) => {
                self.set_phase("writing the answer");
                let index = match self.assistant_mut() {
                    Some(index) => index,
                    None => self.push(Body::Assistant { text: String::new(), thinking: String::new(), streaming: true, think_started: None, think_ms: None }),
                };
                if let Body::Assistant { text, think_started, think_ms, .. } = &mut self.transcript.entries[index].body {
                    if let (Some(start), None) = (think_started, &think_ms) {
                        *think_ms = Some(start.elapsed().as_millis() as u64);
                    }
                    text.push_str(&piece);
                }
                self.transcript.touch(index);
            }
            AgentEvent::Thinking(piece) => {
                self.set_phase("thinking");
                let index = match self.assistant_mut() {
                    Some(index) => index,
                    None => self.push(Body::Assistant { text: String::new(), thinking: String::new(), streaming: true, think_started: Some(Instant::now()), think_ms: None }),
                };
                if let Body::Assistant { thinking, think_started, .. } = &mut self.transcript.entries[index].body {
                    think_started.get_or_insert_with(Instant::now);
                    thinking.push_str(&piece);
                }
                self.transcript.touch(index);
            }
            AgentEvent::ToolStreaming { id, name } => {
                self.close_assistant();
                self.set_phase(&format!("preparing a call: {}", entries::verb(&name).to_lowercase()));
                let tool = Self::new_tool(id, name, serde_json::Value::Null, ToolState::Streaming { bytes: 0 });
                let implementing = self.implementing;
                self.transcript.add_tool(tool, implementing);
            }
            AgentEvent::ToolInputBytes { id, bytes } => {
                if let Some((index, tool)) = self.transcript.tool_mut(&id) {
                    if let ToolState::Streaming { bytes: total } = &mut tool.state {
                        *total += bytes;
                    }
                    self.transcript.touch(index);
                }
            }
            AgentEvent::ToolRunning { id, name, input } => {
                self.close_assistant();
                self.set_phase(&entries::action(&name, &input));
                if self.transcript.tool_mut(&id).is_none() {
                    let tool = Self::new_tool(id.clone(), name.clone(), input.clone(), ToolState::Running);
                    let implementing = self.implementing;
                    self.transcript.add_tool(tool, implementing);
                }
                if let Some((index, tool)) = self.transcript.tool_mut(&id) {
                    tool.input = input;
                    tool.state = ToolState::Running;
                    tool.started = Instant::now();
                    self.transcript.touch(index);
                }
            }
            AgentEvent::CommandLine(line) => {
                if let Some((index, tool)) = self.transcript.running_command() {
                    tool.output.push(line);
                    tool.output_total += 1;
                    if tool.output.len() > 600 {
                        tool.output.drain(..200);
                    }
                    self.transcript.touch(index);
                }
            }
            AgentEvent::ToolDone { id, output, .. } => {
                if let Some((index, tool)) = self.transcript.tool_mut(&id) {
                    tool.summary = output.summary.clone();
                    let denied = output.is_error && (output.content.starts_with("The user did not permit") || output.content.starts_with("Not permitted"));
                    tool.state = if denied {
                        ToolState::Denied
                    } else if output.is_error {
                        ToolState::Failed
                    } else {
                        ToolState::Done
                    };
                    tool.elapsed_ms = Some(tool.started.elapsed().as_millis() as u64);
                    let command = matches!(tool.name.as_str(), "run" | "process");
                    if !command || tool.output.is_empty() {
                        let lines: Vec<String> = output.content.lines().map(str::to_string).collect();
                        tool.output_total = lines.len();
                        let skip = lines.len().saturating_sub(600);
                        tool.output = lines[skip..].to_vec();
                    }
                    tool.content = output.content;
                    tool.changes = output.changes;
                    self.transcript.touch(index);
                }
                self.set_phase("waiting for the model");
            }
            AgentEvent::Retry { attempt, wait_ms, reason } => {
                self.say(format!("retry {attempt} in {:.1}s: {reason}", wait_ms as f64 / 1000.0), Level::Warning);
            }
            AgentEvent::Usage(record) => {
                // The requests of the author show the size of the context.
                if record.usage.is_reported() && record.role.as_deref().is_none_or(|r| r == "author") {
                    self.snapshot.tokens = record.usage.total_input() + record.usage.output.unwrap_or(0);
                }
                self.ledger.push(record);
            }
            AgentEvent::Compacted(report) => {
                self.info(report.describe());
            }
            // piton: ContextRenewal.interface
            AgentEvent::Renewed(report) => self.info(report.describe()),
            AgentEvent::Notice(text) => self.info(text),
            AgentEvent::Phase(phase) => {
                // The steps before the author works are no implementation.
                self.implementing = ![crate::workflow::Context::Specification.label(), "knowledge selection", "strategy comparison"].contains(&phase.as_str());
                self.phase = phase;
            }
            // piton: IndependentReview.flow
            // The review has no structured event; its lines show as notes.
            AgentEvent::Workflow(text) if text.contains("review") => self.info(text),
            // The structured events below show the same facts.
            AgentEvent::Workflow(_) => {}
            // piton: Chat.formatting
            // The last edit of each file now has the formatted text, so that
            // /undo accepts it.
            AgentEvent::Formatted(files) => {
                for file in files {
                    let edits = self.transcript.entries.iter_mut().rev().filter_map(|e| if let Body::Tools(tools) = &mut e.body { Some(tools) } else { None });
                    let last = edits.flat_map(|tools| tools.iter_mut().rev()).flat_map(|t| t.changes.iter_mut()).find(|c| c.path == file.path);
                    if let Some(change) = last.filter(|c| c.after_revision == file.before_revision) {
                        change.after_revision = file.after_revision;
                    }
                }
            }
            AgentEvent::Status(text) => self.status = Some(text),
            AgentEvent::Handoff(scope) => {
                self.close_assistant();
                self.implementing = false;
                self.push(Body::Handoff { scope, result: None, started: Instant::now(), ms: None });
                self.implementing = true;
            }
            AgentEvent::HandoffDone(result) => {
                self.implementing = false;
                if let Some(index) = self.transcript.entries.iter().rposition(|e| matches!(e.body, Body::Handoff { result: None, .. })) {
                    if let Body::Handoff { result: slot, started, ms, .. } = &mut self.transcript.entries[index].body {
                        *ms = Some(started.elapsed().as_millis() as u64);
                        *slot = Some(result.clone());
                    }
                    self.transcript.touch(index);
                }
                self.push(Body::Outcome(result));
            }
            // The inspector reads its state at each frame.
            AgentEvent::Context => {}
            AgentEvent::Steered(messages) => {
                self.close_assistant();
                for text in messages {
                    self.transcript.push(Body::User { text, steered: true }, false);
                }
            }
        }
    }

    /// The modes that the question offers. The question offers a mode only
    /// when it can change the decision.
    pub fn offered_modes(&self) -> Vec<Mode> {
        let Some((action, _, _)) = &self.approval else { return Vec::new() };
        let current = Mode::parse(&self.snapshot.mode).unwrap_or(Mode::Ask);
        // Auto changes the decision only of these actions. Full permits all.
        let auto = matches!(action, Action::Run { .. } | Action::Read { sensitive: false, .. } | Action::Acknowledge | Action::Repair { .. });
        [Mode::Auto, Mode::Full].into_iter().filter(|mode| mode.rank() > current.rank() && (auto || *mode == Mode::Full)).collect()
    }

    pub fn answer(&mut self, answer: Answer) {
        if let Some((action, _, reply)) = self.approval.take() {
            let word = match answer {
                Answer::Once => "allowed once".to_string(),
                Answer::Session => "allowed for this session".to_string(),
                Answer::Always => "allowed from now on (saved to the user configuration)".to_string(),
                Answer::Deny => "denied".to_string(),
                Answer::Mode(mode) => {
                    self.snapshot.mode = mode.as_str().into();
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
        let current = Mode::parse(&self.snapshot.mode).unwrap_or(Mode::Ask);
        let next = match current {
            Mode::Ask => Mode::Auto,
            Mode::Auto => Mode::ReadOnly,
            Mode::ReadOnly | Mode::Full => Mode::Ask,
        };
        // piton: Chat.interface
        // During a turn the change waits in the queue for the next step.
        match agent.try_lock() {
            Ok(mut agent) => agent.set_mode(next),
            Err(_) => self.queue_change(crate::live::Change::Mode(next)),
        }
        self.snapshot.mode = next.as_str().into();
        let text = match next {
            Mode::Auto => "auto: safe commands run without a question; risky ones ask with the reason",
            Mode::ReadOnly => "read-only: no edits and no commands",
            _ => "edit: edits run; each command asks unless you allowed it",
        };
        self.info(format!("Permission mode {text}."));
    }

    pub fn interrupt(&mut self) {
        if self.approval.is_some() {
            self.answer(Answer::Deny);
        }
        if let Some(busy) = &self.busy {
            if !busy.cancel.is_cancelled() {
                busy.cancel.cancel();
                self.set_phase("stopping");
            }
        }
    }

    /// Esc during a turn: asks before the turn stops. Ctrl-C stops at once.
    // piton: Workstation.interaction
    pub fn ask_stop(&mut self) {
        if self.busy.as_ref().is_some_and(|b| !b.cancel.is_cancelled()) {
            let text = "The agent stops after its current step. What it wrote so far stays. Ctrl-C stops without this question.".into();
            self.overlay = Some(Overlay::Confirm(overlay::Confirm { title: "Stop the agent?".into(), text, purpose: overlay::Purpose::StopTurn }));
        }
    }

    /// Ctrl-C: interrupt, else clear, else quit on a second press.
    pub fn ctrl_c(&mut self) {
        // piton: Workstation.keys
        if self.approval.is_none() {
            if let Some(text) = self.composer.copy() {
                clipboard::copy(&text);
                self.info(format!("Copied {} to the clipboard of the terminal.", text::plural(text.lines().count().max(1), "line")));
                return;
            }
        }
        if self.busy.is_some() || self.approval.is_some() {
            self.interrupt();
        } else if !self.composer.is_empty() {
            self.composer.clear();
        } else if self.quit_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            self.quit = true;
        } else {
            self.quit_armed = Some(Instant::now());
            self.info("Press Ctrl-C again to quit.");
            return;
        }
        self.quit_armed = None;
    }

    pub fn disarm(&mut self) {
        self.quit_armed = None;
    }

    pub async fn submit(&mut self, text: String) {
        self.remember(&text);
        if text.starts_with('/') && !text.starts_with("//") {
            self.command(text.trim()).await;
            return;
        }
        if self.busy.is_some() {
            if let Ok(mut queue) = self.steer.lock() {
                queue.push(text);
            }
            return;
        }
        self.start_turn(text);
    }

    /// Adds a message to the prompt history of the project.
    fn remember(&mut self, text: &str) {
        let Some(path) = &self.history_path else { return };
        let mut history = self.composer.history().to_vec();
        if history.last().map(String::as_str) != Some(text) {
            history.push(text.to_string());
        }
        let skip = history.len().saturating_sub(500);
        let history = history[skip..].to_vec();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, serde_json::to_string(&history).unwrap_or_default());
        self.composer.set_history(history);
    }

    pub fn start_turn(&mut self, text: String) {
        self.launch(Work::Message(text));
    }

    /// Starts a turn, or the import of the menu. Both have one end, one
    /// cancel and one way to ask.
    pub fn launch(&mut self, work: Work) {
        self.implementing = false;
        match &work {
            Work::Message(text) => self.transcript.push(Body::User { text: text.clone(), steered: false }, false),
            Work::Import { .. } => self.transcript.push(Body::User { text: "Project, Import".into(), steered: false }, false),
        };
        self.transcript.to_bottom();
        self.turn_start = (self.transcript.entries.len() - 1, self.ledger.records.len(), Instant::now());
        self.status = None;
        self.last_end = None;
        let cancel = piton_source::process::Cancel::new();
        self.busy = Some(Busy { since: Instant::now(), cancel: cancel.clone(), phase: "waiting for the model".into() });
        let agent = self.agent.clone();
        let events = self.events.clone();
        let approver = TuiApprover { sender: self.approvals.clone() };
        let done = self.done.clone();
        let watched = self.agent.clone();
        let reported = self.done.clone();
        let turn = tokio::spawn(async move {
            let mut agent = agent.lock().await;
            let end = match work {
                Work::Message(text) => agent.run(&text, &cancel, &events, &approver).await,
                Work::Import { index } => {
                    if index {
                        agent.index_source(&cancel, &events).await;
                    }
                    agent.run_import(&cancel, &events, &approver).await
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
                let why = if error.is_panic() { "an internal error of Piton Chat (a panic); the session log has the work so far" } else { "the turn task ended" };
                let _ = reported.send(Done::Turn(TurnEnd::Failed { error: why.into(), message: String::new() }, snapshot));
            }
        });
    }

    /// One line about the turn that ended, from facts only.
    fn turn_summary(&self) -> Option<String> {
        let (first, ledger_start, since) = self.turn_start;
        let mut spec = std::collections::BTreeSet::new();
        let mut code = std::collections::BTreeSet::new();
        // piton: ImplementationLifecycle.reporting
        // The counts of a handoff come from its records. Without the
        // workflow there are none, and the state of the calls counts.
        let (mut passed, mut failed) = (0, 0);
        let handoffs = self.transcript.entries.get(first..).unwrap_or(&[]).iter().any(|e| matches!(e.body, Body::Outcome(_)));
        for entry in self.transcript.entries.get(first..).unwrap_or(&[]) {
            if let Body::Outcome(result) = &entry.body {
                passed += result.tally.passed;
                failed += result.tally.failed;
            }
            let Body::Tools(tools) = &entry.body else { continue };
            for tool in tools {
                if tool.state == ToolState::Done {
                    for change in &tool.changes {
                        if change.path.ends_with(".pi") {
                            spec.insert(change.path.clone());
                        } else {
                            code.insert(change.path.clone());
                        }
                    }
                }
                let command = crate::tools::arg(&tool.input, "command").unwrap_or("");
                if !handoffs && tool.name == "run" && crate::workflow::is_check(command) {
                    match tool.state {
                        ToolState::Done => passed += 1,
                        ToolState::Failed => failed += 1,
                        _ => {}
                    }
                }
            }
        }
        let turn = Ledger { records: self.ledger.records.get(ledger_start..).unwrap_or(&[]).to_vec() }.totals();
        if turn.requests <= turn.failed + turn.cancelled {
            return None;
        }
        let mut parts = Vec::new();
        if let Some(status) = &self.status {
            parts.push(status.clone());
        }
        if !spec.is_empty() {
            parts.push(format!("{} changed", text::plural(spec.len(), "specification file")));
        }
        if !code.is_empty() {
            parts.push(format!("{} changed", text::plural(code.len(), "file")));
        }
        if passed + failed > 0 {
            let mut checks = Vec::new();
            if passed > 0 {
                checks.push(format!("{passed} passed"));
            }
            if failed > 0 {
                checks.push(format!("{failed} failed"));
            }
            parts.push(format!("checks {}", checks.join(", ")));
        }
        parts.push(text::plural(turn.requests, "request"));
        parts.push(text::seconds(since));
        parts.push(turn.cost_text());
        Some(parts.join(" · "))
    }

    async fn turn_ended(&mut self, end: TurnEnd, snapshot: Snapshot) {
        self.close_assistant();
        self.busy = None;
        self.implementing = false;
        self.phase.clear();
        if !snapshot.findings.is_empty() {
            self.findings = snapshot.findings.clone();
        }
        self.snapshot = snapshot;
        self.transcript.stop_live();
        // The workspace shows the new messages of the current session.
        self.load_sessions(false);
        self.last_end = match &end {
            TurnEnd::Done => None,
            TurnEnd::Cancelled => Some(("Interrupted".into(), self.theme.warning)),
            TurnEnd::Limit(_) => Some(("Stopped at a limit".into(), self.theme.warning)),
            TurnEnd::Refused => Some(("Declined by the model".into(), self.theme.warning)),
            TurnEnd::Failed { .. } => Some(("Failed".into(), self.theme.error)),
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
                    if let Some(index) = self.transcript.entries.iter().rposition(|e| matches!(e.body, Body::User { steered: false, .. })) {
                        self.transcript.entries.remove(index);
                        let entries = std::mem::take(&mut self.transcript.entries);
                        let expand = self.transcript.expand_all;
                        self.transcript.clear();
                        self.transcript.expand_all = expand;
                        for entry in entries {
                            let index = self.transcript.push(entry.body, entry.implementer);
                            self.transcript.entries[index].expanded = entry.expanded;
                        }
                        self.selected = None;
                    }
                    if self.composer.is_empty() {
                        self.composer.set(&message);
                    }
                    self.info("Your message is back in the composer.");
                }
            }
        }
        if self.appearance.turn_summary {
            if let Some(summary) = self.turn_summary() {
                self.transcript.push(Body::Summary(summary), false);
            }
        }
        self.last_turn_ledger = self.turn_start.1;
        if self.manage.pending_reload {
            self.reload_agent().await;
        }
        self.panels.turn_ended();
        self.tests_turn_ended();
        // The messages that did not reach the model start the next turn.
        let queued: Vec<String> = self.steer.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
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
                        let mut tool = Self::new_tool(id.to_string(), name.to_string(), input.clone(), ToolState::Done);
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

    // piton: Chat.interface
    /// Queues a change of a setting for the running turn.
    pub fn queue_change(&mut self, change: crate::live::Change) {
        if let Ok(mut queue) = self.live.lock() {
            queue.push(change);
        }
    }

    /// The setting state for a view: from the agent between turns, else
    /// as the agent published it, with the queued changes on top.
    pub fn view_state(&self) -> Option<crate::live::Published> {
        if let Ok(agent) = self.agent.try_lock() {
            agent.publish();
        }
        let mut state = self.published.lock().ok()?.clone()?;
        for change in self.live.lock().map(|q| q.clone()).unwrap_or_default() {
            use crate::live::Change;
            match change {
                Change::Mode(mode) => state.mode = mode,
                Change::Review(mode) => state.config.harness.review.mode = Some(mode),
                Change::Budget(budget) => state.config.limits.max_cost = budget,
                Change::Reasoning(choice) => state.reasoning = choice,
                Change::Settings(config) => {
                    state.config.limits = config.limits.clone();
                    state.config.deny_read = config.deny_read.clone();
                }
                _ => {}
            }
        }
        Some(state)
    }

    /// Reads the values that the input path needs without the lock.
    fn cache_agent(&mut self, agent: &Agent) {
        self.inspector = agent.inspector.clone();
        self.root = agent.ctx.root.clone();
        self.ctx = agent.ctx.clone();
        self.steer = agent.steer.clone();
        self.live = agent.live.clone();
        self.published = agent.published.clone();
        agent.publish();
        self.config = agent.config.clone();
        self.snapshot = Snapshot::of(agent);
        self.ledger = agent.ledger.clone();
        self.appearance = agent.config.appearance.clone();
        self.sources.models = agent.config.models.iter().map(|(name, m)| (name.clone(), m.id.clone())).collect();
        self.sources.profiles = crate::profile::all(&agent.config.user_profiles).into_keys().collect();
    }

    /// Starts the scans that completion and the panels use.
    pub fn scan(&mut self) {
        let root = self.root.clone();
        let sender = self.background.clone();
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
        let Some(tools) = self.ctx.piton.clone() else { return };
        let sender = self.background.clone();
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
                self.sources.directories = directories;
                self.sources.files = files;
            }
            Background::Spec { current, baseline } => {
                self.sources.declarations = current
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
    let history_path = (!options.ephemeral && !options.demo).then(|| crate::session::project_dir(&root).join("history.json"));
    let history: Vec<String> = history_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut composer = Composer::default();
    composer.set_history(history);
    // piton: Workstation.themes
    let saved = inspector::Saved::load();
    let theme = Theme::named(&agent.config.appearance.theme);
    let mut app = App {
        options,
        theme,
        transcript: Transcript::new(),
        composer,
        busy: None,
        approval: None,
        approval_since: None,
        steer: agent.steer.clone(),
        live: agent.live.clone(),
        published: agent.published.clone(),
        snapshot: Snapshot::of(&agent),
        ledger: agent.ledger.clone(),
        quit_armed: None,
        full_asked: false,
        quit: false,
        overlay: None,
        selected: None,
        turn_start: (0, 0, Instant::now()),
        last_turn_ledger: 0,
        before: git_status(&root),
        edit_request: None,
        edit_line: None,
        spec_findings: Vec::new(),
        suspend_request: false,
        terminal_request: None,
        handover: None,
        note: String::new(),
        tests: testing::Tests::default(),
        test_listing: None,
        test_list: Vec::new(),
        test_edited: None,
        test_at_once: false,
        appearance: agent.config.appearance.clone(),
        config: agent.config.clone(),
        manage: manage::Manage::default(),
        form_base: None,
        pending_command: None,
        import_coverage: None,
        phase: String::new(),
        status: None,
        implementing: false,
        root: root.clone(),
        ctx: agent.ctx.clone(),
        sources: complete::Sources::default(),
        completion: complete::Completion::default(),
        panels: panels::Panels::default(),
        sidebar: inspector::Sidebar::new(),
        last_end: None,
        tab_memory: Default::default(),
        menu: menu::MenuState::default(),
        findings: Vec::new(),
        chosen_theme: saved.theme.clone(),
        settings_changed: false,
        inspector: agent.inspector.clone(),
        focus: Focus::Composer,
        drag: None,
        areas: Areas::default(),
        mouse: true,
        page: 20,
        history_path,
        events: events_tx,
        approvals: approvals_tx,
        done: done_tx,
        background: background_tx,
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
    while !app.quit {
        let wait = frame.saturating_sub(last_draw.elapsed());
        tokio::select! {
            biased;
            event = input.next() => {
                match event {
                    Some(Ok(event)) => app.on_terminal(event).await,
                    Some(Err(error)) => app.error(format!("terminal error: {error}")),
                    None => break,
                }
                dirty = true;
            }
            Some((action, reason, reply)) = approvals_rx.recv() => {
                // piton: ExecutionReliability.waits
                // The question takes the screen: an open view, dialog or menu
                // closes, and the composer keeps its draft.
                if app.sheet_open() {
                    app.close_sheet();
                }
                app.overlay = None;
                app.menu.open = None;
                app.approval = Some((action, reason, reply));
                app.approval_since = Some(Instant::now());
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
            _ = tokio::time::sleep(wait), if dirty && !wait.is_zero() => {}
        }
        if let Some(command) = app.pending_command.take() {
            app.command(&command).await;
            dirty = true;
        }
        if let Some(path) = app.edit_request.take() {
            // The editor gets the terminal. The input stream stops, and the
            // screen and the raw mode go. They come back after the editor.
            drop(input);
            let mouse = terminal::mouse();
            terminal::restore();
            let result = edit_file(&path, app.edit_line.take());
            let _ = terminal::enter(mouse);
            let _ = screen.clear();
            input = EventStream::new();
            app.edited(&path, result).await;
            dirty = true;
        }
        if let Some(launch) = app.terminal_request.take() {
            // The agent gets the terminal, as the editor does.
            drop(input);
            let mouse = terminal::mouse();
            terminal::restore();
            let result = build::run_with_terminal(&launch, &app.root);
            let _ = terminal::enter(mouse);
            let _ = screen.clear();
            input = EventStream::new();
            app.returned(&launch, result).await;
            dirty = true;
        }
        if std::mem::take(&mut app.suspend_request) {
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
    if let Some(busy) = &app.busy {
        busy.cancel.cancel();
    }
    app.tests.stop();
    app.ctx.processes.stop_all();
    drop(screen);
    drop(guard);
    let totals = app.ledger.totals();
    if totals.requests > 0 {
        println!("{}", totals.report());
    }
    if let Some(web) = app.ctx.web.usage().text() {
        println!("{web}");
    }
    if app.snapshot.session != "not saved" {
        println!("Session {} · resume with: piton chat --resume {}", app.snapshot.session, app.snapshot.session);
    }
    Ok(())
}
