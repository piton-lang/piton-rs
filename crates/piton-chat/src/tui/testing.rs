//! `/test`: the user writes tests, `piton test` judges them, and each
//! failure goes to the author or to a coding agent.

// piton: ChatTesting

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Instant, SystemTime};

use piton_source::process::Cancel;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use super::overlay::{self, Entry, Extra, Field, FieldKind, Form, Outcome, Overlay, Picker, Purpose, Viewer};
use super::theme::Theme;
use super::transcript::{Body, Tool, ToolState};
use super::{text, App, Background};
use piton_chat_core::handover::{self, Handover};
use piton_chat_core::test_files::{self, Known, NewTest, Parts, Saved};

const READING: &str = "Tests";
const SAVING: &str = "Add a test";
const EDITING: &str = "Edit the test";

/// What a new test is judged against when the user does not choose.
const DEFAULT_AGAINST: &str = "both";

/// The content of the dialog: a new test, or the changes of a known one.
#[derive(Debug, Clone)]
pub struct Draft {
    known: Option<Known>,
    parts: Parts,
}

impl Draft {
    fn new(statement: &str) -> Draft {
        Draft { known: None, parts: Parts { name: String::new(), statements: vec![statement.into()], against: Some(DEFAULT_AGAINST.into()) } }
    }

    /// The dialog with this content.
    fn form(&self) -> Form {
        let Draft { known, parts } = self.clone();
        let mut sides = [("both", "Both"), ("code", "Implementation"), ("spec", "Specification")].map(|(k, l)| (k.to_string(), l.to_string())).to_vec();
        if known.as_ref().is_some_and(|k| k.against.is_none()) {
            sides.insert(0, (String::new(), "Default of the project".into()));
        }
        let several = parts.statements.len() > 1;
        let mut statements = parts.statements;
        // A list has one more field for a new statement.
        if several && statements.last().is_some_and(|s| !s.is_empty()) || statements.is_empty() {
            statements.push(String::new());
        }
        let mut fields: Vec<Field> = statements
            .into_iter()
            .enumerate()
            .map(|(n, statement)| {
                let help = if several { "All of them must be true. An empty field leaves its statement out." } else { "One sentence, such as: The total of an order stays the same after the order is closed." };
                let field = Field::text(&format!("statement{n:03}"), if n == 0 { "Must be true" } else { "and" }, statement, help).kind(FieldKind::Prose);
                if several { field } else { field.required() }
            })
            .collect();
        fields.push(Field::text("against", "Check", parts.against.unwrap_or_default(), "←→ chooses what an agent reads to judge it.").kind(FieldKind::Choice(sides)));
        if known.is_some() {
            fields.push(Field::text("name", "Name", parts.name, "Results and /test show this name.").required());
        }
        let mut form = Form::new(if known.is_some() { EDITING } else { SAVING }, Purpose::TestWrite, fields);
        form.also = Some(('r', "Save and run"));
        form
    }
}

/// The space for fix prompts in one message to an agent, in bytes.
const ROOM: usize = 20_000;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Test {
    pub name: String,
    pub file: String,
    pub against: String,
}

/// The tests that a run would include, from `piton test --list --json`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Listing {
    pub tests: Vec<Test>,
    /// The agent and the model of the project settings.
    pub agent: String,
    pub model: Option<String>,
    /// The targets of the run, as the user gave them.
    #[serde(skip)]
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
struct Side {
    pass: bool,
    #[serde(default)]
    reason: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
struct Sides {
    spec: Side,
    code: Side,
}

/// The result of one test.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub name: String,
    file: String,
    /// pass, fail or error.
    status: String,
    reason: String,
    explanation: Option<String>,
    sides: Option<Sides>,
    fix_prompt: Option<String>,
    #[serde(default)]
    against: String,
}

/// Who can correct a failure.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fixer {
    Author,
    Agent,
}

impl TestResult {
    /// The specification comes first: code that follows a wrong
    /// specification is not the problem.
    // piton: ChatTesting.fixing
    fn fixer(&self) -> Option<Fixer> {
        if self.status != "fail" {
            return None;
        }
        Some(match (self.against.as_str(), &self.sides) {
            ("code", _) => Fixer::Agent,
            ("both", Some(sides)) if sides.spec.pass => Fixer::Agent,
            _ => Fixer::Author,
        })
    }
}

struct Running {
    total: usize,
    done: usize,
    failed: usize,
    cancel: Cancel,
    /// The process group of the run.
    #[cfg_attr(not(unix), allow(dead_code))]
    group: Option<u32>,
}

/// One test of a run that goes on.
#[derive(Debug, Clone)]
enum State {
    Waiting,
    Running { since: Instant, activity: String },
    /// The status of the result, its reason and the time.
    Ended { status: String, reason: String, ms: u64 },
}

/// The entry of a run in the conversation.
// piton: ChatTesting.running
#[derive(Debug, Clone)]
pub struct Progress {
    generation: u64,
    agent: String,
    started: Instant,
    /// The time of the whole run, after its end.
    ms: Option<u64>,
    stopped: bool,
    tests: Vec<(String, State)>,
}

/// A run with more tests shows only what needs attention.
const SHORT: usize = 12;

impl Progress {
    fn new(generation: u64, agent: &str, names: impl Iterator<Item = String>) -> Progress {
        Progress { generation, agent: agent.into(), started: Instant::now(), ms: None, stopped: false, tests: names.map(|n| (n, State::Waiting)).collect() }
    }

    pub fn live(&self) -> bool {
        self.ms.is_none()
    }

    fn take(&mut self, event: &Value) {
        let Some((_, state)) = self.tests.iter_mut().find(|(name, _)| event["name"] == name.as_str()) else { return };
        let text = |key: &str| event[key].as_str().unwrap_or_default().to_string();
        match event["type"].as_str() {
            Some("started") => *state = State::Running { since: Instant::now(), activity: "starting".into() },
            Some("activity") => {
                if let State::Running { activity, .. } = state {
                    *activity = text("text");
                }
            }
            Some("result") => {
                let ms = if let State::Running { since, .. } = state { since.elapsed().as_millis() as u64 } else { 0 };
                *state = State::Ended { status: text("status"), reason: text("reason"), ms };
            }
            _ => {}
        }
    }

    fn end(&mut self, stopped: bool) {
        self.ms = Some(self.started.elapsed().as_millis() as u64);
        self.stopped = stopped;
    }

    fn ended(&self, wanted: Option<&str>) -> usize {
        self.tests.iter().filter(|(_, s)| matches!(s, State::Ended { status, .. } if wanted.is_none_or(|w| w == status))).count()
    }

    fn summary(&self) -> String {
        let mut out = format!("{} of {}", self.ended(None), self.tests.len());
        for (status, word) in [("pass", "passed"), ("fail", "failed"), ("error", "not judged")] {
            let count = self.ended(Some(status));
            if count > 0 {
                out.push_str(&format!(" · {count} {word}"));
            }
        }
        if self.stopped {
            out.push_str(" · stopped");
        }
        out
    }

    /// The plain text, for a copy.
    pub fn text(&self) -> String {
        let mut out = format!("Tests: {}", self.summary());
        for (name, state) in &self.tests {
            if let State::Ended { status, reason, .. } = state {
                out.push_str(&format!("\n{status} {name}: {reason}"));
            }
        }
        out
    }

    pub fn lines(&self, expanded: bool, theme: &Theme, width: usize) -> Vec<Line<'static>> {
        let glyphs = &theme.glyphs;
        let (mark, style) = match self.ms {
            None => (text::spinner(theme, self.started), theme.accent),
            Some(_) if self.stopped => (glyphs.stopped, theme.warning),
            Some(_) if self.ended(Some("pass")) == self.tests.len() => (glyphs.ok, theme.ok),
            Some(_) => (glyphs.fail, theme.error),
        };
        let time = self.ms.map(text::duration).unwrap_or_else(|| text::since(self.started));
        let long = self.tests.len() > SHORT;
        let mut head = vec![Span::styled(format!("{mark} "), style), Span::styled("Tests", theme.heading.add_modifier(Modifier::BOLD)), Span::styled(format!("  {} · {}", self.summary(), self.agent), theme.dim)];
        if long {
            head.push(Span::styled(format!(" {}", if expanded { glyphs.expanded } else { glyphs.collapsed }), theme.faint));
        }
        let mut out = vec![super::entries::split_line(head, vec![Span::styled(time, theme.faint)], width, theme)];
        let (mut passed, mut waiting) = (0, 0);
        for (name, state) in &self.tests {
            let quiet = match state {
                State::Waiting => Some(&mut waiting),
                State::Ended { status, .. } if status == "pass" => Some(&mut passed),
                _ => None,
            };
            if let Some(count) = quiet.filter(|_| long && !expanded) {
                *count += 1;
                continue;
            }
            // A test that did not run before a stop waits no more.
            let (mark, mark_style, detail, time) = match state {
                State::Waiting => (glyphs.pending, theme.faint, String::new(), String::new()),
                State::Running { .. } if self.ms.is_some() => (glyphs.stopped, theme.faint, "stopped".into(), String::new()),
                State::Running { since, activity } => (text::spinner(theme, *since), theme.accent, activity.clone(), text::since(*since)),
                State::Ended { status, reason, ms } => {
                    let (mark, style) = match status.as_str() {
                        "pass" => (glyphs.ok, theme.ok),
                        "fail" => (glyphs.fail, theme.error),
                        _ => (glyphs.denied, theme.warning),
                    };
                    (mark, style, if status == "pass" { String::new() } else { reason.clone() }, text::duration(*ms))
                }
            };
            let mut left = vec![Span::styled(format!("  {mark} "), mark_style), Span::styled(name.clone(), if matches!(state, State::Waiting) { theme.faint } else { ratatui::style::Style::default() })];
            if !detail.is_empty() {
                left.push(Span::styled(format!("  {}", detail.split_whitespace().collect::<Vec<_>>().join(" ")), theme.dim));
            }
            out.push(super::entries::split_line(left, vec![Span::styled(time, theme.faint)], width, theme));
        }
        let rest: Vec<String> = [(passed, "passed"), (waiting, "waiting")].iter().filter(|(count, _)| *count > 0).map(|(count, word)| format!("{count} {word}")).collect();
        if !rest.is_empty() {
            out.push(Line::styled(format!("    {}", rest.join(" · ")), theme.faint));
        }
        out
    }
}

/// The tests of the session.
#[derive(Default)]
pub struct Tests {
    running: Option<Running>,
    results: Vec<TestResult>,
    /// What each test is judged against, by name.
    against: BTreeMap<String, String>,
    /// The state of the specification at the last run.
    judged: Option<SystemTime>,
    generation: u64,
    /// The author corrects failures in the turn that runs.
    correcting: bool,
    /// The tests of the dialog that is open.
    pub listing: Option<Listing>,
    /// The tests of the list, and the one in the dialog.
    pub list: Vec<piton_chat_core::test_files::Known>,
    pub edited: Option<piton_chat_core::test_files::Known>,
    /// The next run starts without its dialog.
    pub at_once: bool,
}

impl Tests {
    /// The part of the status line, while a run goes on.
    pub fn status(&self) -> Option<String> {
        let run = self.running.as_ref()?;
        let failed = if run.failed > 0 { format!(" · {} failed", run.failed) } else { String::new() };
        Some(format!("tests {}/{}{failed}", run.done, run.total))
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Stops the run and each agent that it started.
    pub fn stop(&mut self) -> bool {
        let Some(run) = &self.running else { return false };
        run.cancel.cancel();
        #[cfg(unix)]
        if let Some(group) = run.group {
            unsafe {
                libc::killpg(group as libc::pid_t, libc::SIGTERM);
            }
        }
        true
    }

    fn failed(&self) -> Vec<String> {
        self.results.iter().filter(|r| r.status != "pass").map(|r| r.name.clone()).collect()
    }

    fn for_fixer(&self, fixer: Fixer) -> Vec<&TestResult> {
        self.results.iter().filter(|r| r.fixer() == Some(fixer)).collect()
    }

    fn count(&self, status: &str) -> usize {
        self.results.iter().filter(|r| r.status == status).count()
    }

    /// Takes one event of a run.
    fn take(&mut self, event: &Value) {
        match event["type"].as_str() {
            Some("result") => {
                let Ok(mut result) = serde_json::from_value::<TestResult>(event.clone()) else { return };
                result.against = self.against.get(&result.name).cloned().unwrap_or_default();
                if let Some(run) = &mut self.running {
                    run.done += 1;
                    run.failed += usize::from(result.status == "fail");
                }
                match self.results.iter_mut().find(|r| r.name == result.name) {
                    Some(old) => *old = result,
                    None => self.results.push(result),
                }
            }
            Some("tests") => {
                let Ok(listing) = serde_json::from_value::<Listing>(event.clone()) else { return };
                if let Some(run) = &mut self.running {
                    run.total = listing.tests.len();
                }
                self.against.extend(listing.tests.into_iter().map(|t| (t.name, t.against)));
            }
            _ => {}
        }
    }
}

/// The newest change of a file of the specification.
fn stamp(root: &Path) -> Option<SystemTime> {
    let files = piton_source::walk::Walk::new(root).limit(20_000).files().files;
    files.iter().filter(|f| f.extension().is_some_and(|e| e == "pi")).filter_map(|f| f.metadata().ok()?.modified().ok()).max()
}

/// A command that runs `piton test` in the project.
fn piton(root: &Path) -> Result<tokio::process::Command, String> {
    let program = std::env::current_exe().map_err(|e| format!("cannot find piton: {e}"))?;
    let mut command = tokio::process::Command::new(program);
    command.arg("test").arg("--json").current_dir(root).env("NO_COLOR", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    Ok(command)
}

async fn list(root: PathBuf, targets: Vec<String>) -> Result<Listing, String> {
    let output = piton(&root)?.arg("--list").arg("--").args(&targets).output().await.map_err(|e| format!("cannot run piton test: {e}"))?;
    let out = String::from_utf8_lossy(&output.stdout);
    match out.lines().find_map(|l| serde_json::from_str::<Listing>(l).ok()) {
        Some(listing) => Ok(Listing { targets, ..listing }),
        None => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
    }
}

/// The message that gives failures to the author.
fn to_author(failures: &[&TestResult]) -> String {
    let prompts: String = failures.iter().map(|r| format!("\n\n## {}\n\n{}", r.name, r.fix_prompt.as_deref().unwrap_or(&r.reason))).collect();
    format!("These tests failed, and the specification is the side to correct. Change only the specification, so that each statement is true in it. Do not change a test. If a statement itself is wrong, say so and leave it. I run the tests again after it.{prompts}")
}

/// The prompt that gives failures to a coding agent, and how many fit.
fn to_agent(failures: &[&TestResult]) -> (String, usize) {
    let mut prompt = "The software does not do everything that the Piton specification of this project says. Read all of the specification, correct the code so that it agrees, and make sure that each of these failures is accounted for. One cause can explain several, so look for the cause and not only for the place.".to_string();
    let mut count = 0;
    for result in failures {
        let part = format!("\n\n## {}\n\n{}", result.name, result.fix_prompt.as_deref().unwrap_or(&result.reason));
        if count > 0 && prompt.len() + part.len() > ROOM {
            break;
        }
        prompt.push_str(&part);
        count += 1;
    }
    (prompt, count)
}

impl App {
    pub(super) fn test_command(&mut self, rest: &str) {
        let (first, more) = rest.split_once(' ').unwrap_or((rest, ""));
        match first {
            "write" => self.write_test(Draft::new(more.trim()), None),
            "list" => self.read_tests(None),
            "results" => self.show_results(),
            "fix" => self.fix_tests(),
            "stop" => {
                if !self.screens.tests.stop() {
                    self.info("No tests run now.");
                }
            }
            "failed" => match self.screens.tests.failed() {
                failed if failed.is_empty() => self.info("No test failed in this session. /test runs the tests."),
                failed => self.list_tests(failed),
            },
            _ => self.list_tests(rest.split_whitespace().map(str::to_string).collect()),
        }
    }

    /// The dialog for a new test, or for one that the user edits.
    // piton: ChatTesting.writing
    fn write_test(&mut self, draft: Draft, error: Option<String>) {
        if piton_chat_core::workflow::new_specbase(&self.shared.root).is_some() {
            return self.info("There is no specification to test yet. Describe what you want first.");
        }
        let mut form = draft.form();
        form.error = error;
        self.screens.tests.edited = draft.known;
        self.dialogs.overlay = Some(Overlay::Form(form));
    }

    /// Saves the dialog. For a new test a model names the file first.
    fn save_test(&mut self, values: &BTreeMap<String, String>) {
        let against = values.get("against").filter(|a| !a.is_empty()).cloned();
        let statements = values.iter().filter(|(k, _)| k.starts_with("statement")).map(|(_, v)| v.clone()).collect();
        let draft = Draft { known: self.screens.tests.edited.clone(), parts: Parts { name: values.get("name").cloned().unwrap_or_default(), statements, against } };
        let run = values.contains_key("also");
        if self.turn.busy.is_some() {
            if let Some(Overlay::Form(form)) = &mut self.dialogs.overlay {
                form.fail(None, "The author still works. Save when the turn ends.");
            }
            return;
        }
        self.screens.tests.edited = None;
        let text = if draft.known.is_some() { "Saving" } else { "Finding the file for it" };
        self.dialogs.overlay = Some(Overlay::Busy(overlay::Busy { title: SAVING.into(), text: text.into(), since: Instant::now() }));
        let (root, sender, agent, events) = (self.shared.root.clone(), self.channels.background.clone(), self.agent.clone(), self.channels.events.clone());
        tokio::spawn(async move {
            // The agent stays locked until the file is there, so that no
            // turn starts between.
            let mut agent = agent.lock().await;
            let (at, parts) = (root.clone(), draft.parts.clone());
            let result = if let Some(known) = draft.known.clone() {
                tokio::task::spawn_blocking(move || test_files::change(&at, &known, &parts)).await
            } else {
                let test = NewTest { statement: parts.statements.join(" "), against: parts.against.unwrap_or_else(|| DEFAULT_AGAINST.into()) };
                let asked = test.clone();
                let question = tokio::task::spawn_blocking(move || test_files::question(&at, &asked)).await.unwrap_or_default();
                let answer = agent.place_test(question, &events).await;
                tokio::task::spawn_blocking(move || test_files::save(&root, &test, answer.as_deref())).await
            };
            let result = result.unwrap_or_else(|e| Err(e.to_string()));
            if let Ok(saved) = &result {
                agent.add_note(format!("Session note: the user wrote the test {} in {}. Read that file again before you change it.", saved.name, saved.change.path));
            }
            let _ = sender.send(Background::TestSaved(draft, result, run));
        });
    }

    pub(super) fn test_saved(&mut self, draft: Draft, result: Result<Saved, String>, run: bool) {
        let free = self.dialogs.close_busy(SAVING);
        let saved = match result {
            Ok(saved) => saved,
            Err(why) if free => return self.write_test(draft, Some(why)),
            Err(why) => return self.error(format!("The test was not saved. {why} It said: {}", draft.parts.statements.join(" "))),
        };
        let name = saved.name.clone();
        let verb = if let Some(known) = &draft.known {
            self.screens.tests.results.retain(|r| r.name != known.name);
            "Edit"
        } else {
            "Add"
        };
        self.record_test(format!("{verb} the test {name}: {}", draft.parts.statements.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("; ")), saved);
        if run {
            self.list_tests(vec![name]);
            self.screens.tests.at_once = matches!(&self.dialogs.overlay, Some(Overlay::Busy(b)) if b.title == READING);
        } else if draft.known.is_some() && free {
            self.read_tests(Some(name));
        }
    }

    fn record_test(&mut self, text: String, saved: Saved) {
        self.record_edit(text, &format!("test-{}", saved.name), saved.change.path.clone(), vec![saved.change]);
    }

    /// An entry of the user with an edit, so that an undo finds it.
    pub(super) fn record_edit(&mut self, text: String, id: &str, summary: String, changes: Vec<piton_source::edit::FileChange>) {
        self.transcript.push(Body::User { text, steered: false }, false);
        let tool = Tool {
            id: id.into(),
            name: "edit".into(),
            input: Value::Null,
            summary,
            state: ToolState::Done,
            started: Instant::now(),
            elapsed_ms: None,
            output: Vec::new(),
            output_total: 0,
            content: String::new(),
            changes,
        };
        self.transcript.push(Body::Tools(vec![tool]), false);
        self.transcript.to_bottom();
        self.load_spec();
    }

    /// Reads every test for the list.
    // piton: ChatTesting.managing
    fn read_tests(&mut self, selected: Option<String>) {
        let (root, sender) = (self.shared.root.clone(), self.channels.background.clone());
        tokio::task::spawn_blocking(move || {
            let _ = sender.send(Background::TestList(test_files::list(&root), selected));
        });
    }

    pub(super) fn show_tests(&mut self, tests: Vec<Known>, selected: Option<String>) {
        if self.dialogs.overlay.is_some() {
            return;
        }
        if tests.is_empty() {
            return self.info("This project has no tests yet. /test write adds one.");
        }
        let entries = tests
            .iter()
            .enumerate()
            .map(|(n, test)| {
                let side = match test.against.as_deref() {
                    Some("code") => "implementation",
                    Some("spec") => "specification",
                    Some("both") => "both",
                    _ => "default",
                };
                let result = self.screens.tests.results.iter().find(|r| r.name == test.name && r.file == test.file).map(|r| match r.status.as_str() {
                    "pass" => " · passed",
                    "fail" => " · failed",
                    _ => " · not judged",
                });
                Entry {
                    key: n.to_string(),
                    label: test.shown.join("; "),
                    detail: format!("{side}{}", result.unwrap_or_default()),
                    group: test.file.clone(),
                    ..Entry::default()
                }
            })
            .collect();
        let mut picker = Picker::new(format!("Tests · {}", tests.len()), Purpose::TestList, entries);
        picker.selected = selected.and_then(|name| tests.iter().position(|t| t.name == name)).unwrap_or(0);
        picker.hint = "Enter edits a test.".into();
        picker.extras = vec![Extra { key: 'r', name: "run" }, Extra { key: 'a', name: "add" }, Extra { key: 'd', name: "delete" }, Extra { key: 'e', name: "open the file" }];
        self.screens.tests.list = tests;
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    fn delete_test(&mut self, known: Known) {
        if self.turn.busy.is_some() {
            return self.info("The author still works. Delete the test when the turn ends.");
        }
        let (root, sender, agent) = (self.shared.root.clone(), self.channels.background.clone(), self.agent.clone());
        tokio::spawn(async move {
            let mut agent = agent.lock().await;
            let result = tokio::task::spawn_blocking(move || test_files::delete(&root, &known)).await.unwrap_or_else(|e| Err(e.to_string()));
            if let Ok(saved) = &result {
                agent.add_note(format!("Session note: the user deleted the test {} in {}.", saved.name, saved.change.path));
            }
            let _ = sender.send(Background::TestDeleted(result));
        });
    }

    pub(super) fn test_deleted(&mut self, result: Result<Saved, String>) {
        match result {
            Ok(saved) => {
                self.screens.tests.results.retain(|r| r.name != saved.name);
                self.record_test(format!("Delete the test {}", saved.name), saved);
                self.read_tests(None);
            }
            Err(why) => self.error(format!("The test was not deleted. {why}")),
        }
    }

    fn list_tests(&mut self, targets: Vec<String>) {
        if self.screens.tests.is_running() {
            self.info("The tests run now. /test stop ends them.");
            return;
        }
        self.dialogs.overlay = Some(Overlay::Busy(overlay::Busy { title: READING.into(), text: "Reading the tests".into(), since: std::time::Instant::now() }));
        let (root, sender) = (self.shared.root.clone(), self.channels.background.clone());
        tokio::spawn(async move {
            let _ = sender.send(Background::Tests(list(root, targets).await));
        });
    }

    // piton: ChatTesting.running
    pub(super) fn tests_read(&mut self, result: Result<Listing, String>) {
        let at_once = std::mem::take(&mut self.screens.tests.at_once);
        if !matches!(&self.dialogs.overlay, Some(Overlay::Busy(b)) if b.title == READING) {
            return;
        }
        self.dialogs.overlay = None;
        let listing = match result {
            Ok(listing) if listing.tests.is_empty() => return self.info("This project has no tests yet. /test write adds one."),
            Ok(listing) => listing,
            Err(why) => return self.error(why),
        };
        let agents = handover::judges();
        if agents.is_empty() {
            let known: Vec<&str> = handover::AGENTS.iter().filter(|(name, _)| handover::JUDGES.contains(name)).map(|(_, label)| *label).collect();
            return self.error(format!("An agent judges the tests, and none is on this computer. Install one of these: {}.", known.join(", ")));
        }
        let chosen = agents.iter().find(|(name, _)| *name == listing.agent).unwrap_or(&agents[0]).0;
        if at_once {
            self.screens.tests.listing = Some(listing);
            return self.run_tests(&BTreeMap::from([("agent".to_string(), chosen.to_string())]));
        }
        let fields = vec![
            Field::text("agent", "Judge", chosen, "←→ chooses. It only reads your files.").kind(FieldKind::Choice(agents.iter().map(|(n, l)| (n.to_string(), l.to_string())).collect())),
            Field::text("model", "Model", "", "A model of that agent.").empty(listing.model.as_deref().filter(|_| chosen == listing.agent).unwrap_or("its default")),
        ];
        let mut form = Form::new("Run tests", Purpose::TestRun, fields);
        let count = listing.tests.len();
        form.intro = format!("{}. Each one is a session of the agent below, and its account pays for it.\nThe tests run in the background, and you can go on with your work.", text::plural(count, "test"));
        self.screens.tests.listing = Some(listing);
        self.dialogs.overlay = Some(Overlay::Form(form));
    }

    fn run_tests(&mut self, values: &BTreeMap<String, String>) {
        let Some(listing) = self.screens.tests.listing.take() else { return };
        let mut command = match piton(&self.shared.root) {
            Ok(command) => command,
            Err(why) => return self.error(why),
        };
        let agent = values.get("agent").cloned().unwrap_or_default();
        let model = values.get("model").cloned().unwrap_or_default();
        // The model of the settings belongs to the agent of the settings.
        let model = if model.is_empty() && agent == listing.agent { listing.model.clone().unwrap_or_default() } else { model };
        command.args(["--agent", &agent]);
        if !model.is_empty() {
            command.args(["--model", &model]);
        }
        command.arg("--").args(&listing.targets);
        // The agents of the run are in one group, so that a stop reaches
        // them.
        #[cfg(unix)]
        command.process_group(0);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => return self.error(format!("cannot run piton test: {error}")),
        };
        let cancel = Cancel::new();
        self.screens.tests.generation += 1;
        self.screens.tests.running = Some(Running { total: listing.tests.len(), done: 0, failed: 0, cancel: cancel.clone(), group: child.id() });
        self.screens.tests.judged = stamp(&self.shared.root);
        let label = handover::AGENTS.iter().find(|(name, _)| *name == agent).map_or(agent.as_str(), |(_, label)| label);
        let entry = Progress::new(self.screens.tests.generation, label, listing.tests.iter().map(|t| t.name.clone()));
        self.transcript.push(Body::Tests(entry), false);
        self.transcript.to_bottom();
        // A run of every test replaces the results.
        if listing.targets.is_empty() {
            self.screens.tests.results.clear();
        }
        let (generation, sender) = (self.screens.tests.generation, self.channels.background.clone());
        tokio::spawn(async move {
            let mut errors = child.stderr.take();
            let problems = tokio::spawn(async move {
                let mut text = String::new();
                if let Some(stream) = &mut errors {
                    let _ = stream.read_to_string(&mut text).await;
                }
                text
            });
            let mut other = String::new();
            let mut finished = false;
            if let Some(out) = child.stdout.take() {
                let mut lines = BufReader::new(out).lines();
                loop {
                    tokio::select! {
                        line = lines.next_line() => match line {
                            Ok(Some(line)) => match serde_json::from_str::<Value>(&line) {
                                Ok(event) => {
                                    finished |= event["type"] == "finished";
                                    let _ = sender.send(Background::TestEvent(generation, event));
                                }
                                Err(_) => other.push_str(&format!("{line}\n")),
                            },
                            _ => break,
                        },
                        _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                            if cancel.is_cancelled() {
                                let _ = child.start_kill();
                                break;
                            }
                        }
                    }
                }
            }
            let _ = child.wait().await;
            let problem = if finished || cancel.is_cancelled() {
                None
            } else if !other.is_empty() {
                // A value that is no model makes `piton test` list them.
                Some(format!("The agent has no such model. Its models: {}", other.split_whitespace().collect::<Vec<_>>().join(", ")))
            } else {
                Some(problems.await.unwrap_or_default().trim().to_string())
            };
            let _ = sender.send(Background::TestsEnded(generation, problem));
        });
    }

    pub(super) fn test_event(&mut self, generation: u64, event: &Value) {
        if generation == self.screens.tests.generation {
            self.screens.tests.take(event);
            self.progress(|run| run.take(event));
        }
    }

    /// Changes the entry of the current run, if the conversation still has
    /// it.
    fn progress(&mut self, change: impl FnOnce(&mut Progress)) {
        let current = self.screens.tests.generation;
        let found = self.transcript.entries.iter_mut().enumerate().rev().find_map(|(index, entry)| match &mut entry.body {
            Body::Tests(run) if run.generation == current => Some((index, run)),
            _ => None,
        });
        if let Some((index, run)) = found {
            change(run);
            self.transcript.touch(index);
        }
    }

    pub(super) fn tests_ended(&mut self, generation: u64, problem: Option<String>) {
        if generation != self.screens.tests.generation {
            return;
        }
        let Some(run) = self.screens.tests.running.take() else { return };
        self.progress(|entry| entry.end(run.cancel.is_cancelled() || problem.is_some()));
        if run.cancel.is_cancelled() {
            return;
        }
        if let Some(problem) = problem {
            self.error(format!("The tests did not finish. {problem}"));
            return;
        }
        let (failed, errors) = (self.screens.tests.count("fail"), self.screens.tests.count("error"));
        if failed + errors == 0 {
            return;
        }
        // The entry of the run has the failures and their reasons.
        self.info(if failed > 0 { "/test fix corrects the failures, and /test results has the details." } else { "/test failed tries these tests again." });
    }

    /// The turn of a correction ended.
    pub(super) fn tests_turn_ended(&mut self) {
        if std::mem::take(&mut self.screens.tests.correcting) {
            self.info("/test failed runs the failed tests again.");
        }
    }

    // piton: ChatTesting.results
    fn show_results(&mut self) {
        if self.screens.tests.results.is_empty() {
            self.info("No test ran in this session. /test runs the tests.");
            return;
        }
        let theme = &self.look.theme;
        let mut out = Vec::new();
        if stamp(&self.shared.root) > self.screens.tests.judged {
            out.extend([Line::styled("The specification changed after this run.", theme.warning), Line::default()]);
        }
        let mut results: Vec<&TestResult> = self.screens.tests.results.iter().collect();
        results.sort_by_key(|r| match r.status.as_str() {
            "fail" => 0,
            "error" => 1,
            _ => 2,
        });
        for result in results {
            let (word, style) = match result.status.as_str() {
                "fail" => ("failed", theme.error),
                "error" => ("not judged", theme.warning),
                _ => ("passed", theme.added),
            };
            out.push(Line::from(vec![Span::styled(format!("{word:<11}"), style), Span::styled(result.name.clone(), theme.heading.add_modifier(Modifier::BOLD)), Span::styled(format!("  {}", result.file), theme.dim)]));
            if let Some(sides) = &result.sides {
                for (name, side) in [("specification", &sides.spec), ("code", &sides.code)] {
                    out.push(Line::from(format!("  {name}: {}. {}", if side.pass { "true" } else { "not true" }, side.reason)));
                }
            } else if !result.reason.is_empty() {
                out.push(Line::from(format!("  {}", result.reason)));
            }
            if let Some(why) = &result.explanation {
                out.push(Line::from(format!("  {why}")));
            }
            out.push(Line::default());
        }
        let mut viewer = Viewer::new("Test results", out);
        viewer.purpose = Purpose::TestResults;
        if self.screens.tests.count("fail") > 0 {
            viewer.actions.push(Extra { key: 'f', name: "correct the failures" });
        }
        if !self.screens.tests.failed().is_empty() {
            viewer.actions.push(Extra { key: 'r', name: "run these again" });
        }
        self.dialogs.overlay = Some(Overlay::Viewer(viewer));
    }

    // piton: ChatTesting.fixing
    fn fix_tests(&mut self) {
        let (author, agent) = (self.screens.tests.for_fixer(Fixer::Author).len(), self.screens.tests.for_fixer(Fixer::Agent).len());
        match (author, agent) {
            (0, 0) => self.info("No failed test waits for a correction. /test runs the tests."),
            (_, 0) => self.correct(Fixer::Author),
            (0, _) => self.correct(Fixer::Agent),
            _ => {
                let entry = |key: &str, label: &str, count: usize, detail: &str| Entry { key: key.into(), label: label.into(), detail: format!("{} · {detail}", text::plural(count, "test")), ..Entry::default() };
                let mut picker = Picker::new("Correct the failed tests", Purpose::TestFix, vec![entry("author", "The specification", author, "the author corrects it here"), entry("agent", "The code", agent, "a coding agent corrects it")]);
                picker.search = false;
                picker.hint = "Start with the specification: the code follows it.".into();
                self.dialogs.overlay = Some(Overlay::Picker(picker));
            }
        }
    }

    fn correct(&mut self, fixer: Fixer) {
        if self.turn.busy.is_some() {
            self.info("The author still works. Correct the tests when the turn ends.");
            return;
        }
        let failures = self.screens.tests.for_fixer(fixer);
        match fixer {
            Fixer::Author => {
                let message = to_author(&failures);
                self.start_turn(message);
                self.screens.tests.correcting = true;
            }
            Fixer::Agent => {
                let (prompt, count) = to_agent(&failures);
                let rest = failures.len() - count;
                let about = format!("{} of the code{}", text::plural(count, "failed test"), if rest > 0 { format!("; {rest} more after it") } else { String::new() });
                self.offer(Handover { prompt, about, build: None, other: None, only: false });
            }
        }
    }

    pub(super) async fn test_outcome(&mut self, outcome: Outcome) -> Option<Outcome> {
        match outcome {
            Outcome::Saved(Purpose::TestWrite, values) => self.save_test(&values),
            Outcome::Chosen(Purpose::TestList, key) => {
                let known = key.parse().ok().and_then(|n: usize| self.screens.tests.list.get(n).cloned())?;
                self.dialogs.overlay = None;
                let Some(statements) = known.statements.clone() else {
                    // The dialog cannot show this form.
                    return Some(Outcome::Chosen(Purpose::EditFile(self.shared.root.join(&known.file)), String::new()));
                };
                let parts = Parts { name: known.name.clone(), statements, against: known.against.clone() };
                self.write_test(Draft { known: Some(known), parts }, None);
            }
            Outcome::Extra(Purpose::TestList, action, key) => {
                let known = key.parse().ok().and_then(|n: usize| self.screens.tests.list.get(n).cloned())?;
                self.dialogs.overlay = None;
                match action {
                    'r' => {
                        self.list_tests(vec![known.name]);
                        self.screens.tests.at_once = matches!(&self.dialogs.overlay, Some(Overlay::Busy(b)) if b.title == READING);
                    }
                    'a' => self.write_test(Draft::new(""), None),
                    'd' => {
                        let text = format!("{}\n\nIt goes from {}. /undo brings it back.", known.shown.join("; "), known.file);
                        self.dialogs.overlay = Some(Overlay::Confirm(overlay::Confirm { title: format!("Delete the test {}?", known.name), text, purpose: Purpose::TestDelete(Box::new(known)) }));
                    }
                    _ => return Some(Outcome::Chosen(Purpose::EditFile(self.shared.root.join(&known.file)), String::new())),
                }
            }
            Outcome::Confirmed(Purpose::TestDelete(known)) => {
                self.dialogs.overlay = None;
                self.delete_test(*known);
            }
            Outcome::Saved(Purpose::TestRun, values) => {
                self.dialogs.overlay = None;
                self.run_tests(&values);
            }
            Outcome::Chosen(Purpose::TestFix, key) => {
                self.dialogs.overlay = None;
                self.correct(if key == "author" { Fixer::Author } else { Fixer::Agent });
            }
            Outcome::Extra(Purpose::TestResults, key, _) => {
                self.dialogs.overlay = None;
                self.test_command(if key == 'f' { "fix" } else { "failed" });
            }
            other => return Some(other),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result(name: &str, status: &str, sides: Value) -> Value {
        json!({"type": "result", "name": name, "file": "spec/t.pi", "status": status, "reason": "why", "explanation": null, "sides": sides, "seconds": 1, "fixPrompt": format!("Fix {name}")})
    }

    #[test]
    fn each_failure_goes_to_the_side_that_failed_and_a_rerun_replaces_it() {
        let mut tests = Tests { running: Some(Running { total: 0, done: 0, failed: 0, cancel: Cancel::new(), group: None }), ..Tests::default() };
        let names = [("Spec", "spec"), ("Code", "code"), ("OnlyCode", "both"), ("Both", "both"), ("Good", "code"), ("Broken", "code")];
        tests.take(&json!({"type": "tests", "agent": "claude", "model": null, "tests": names.map(|(n, a)| json!({"name": n, "file": "spec/t.pi", "expects": ["x"], "against": a}))}));
        let sides = |spec: bool| json!({"spec": {"pass": spec, "reason": ""}, "code": {"pass": false, "reason": ""}});
        for event in [result("Spec", "fail", Value::Null), result("Code", "fail", Value::Null), result("OnlyCode", "fail", sides(true)), result("Both", "fail", sides(false)), result("Good", "pass", Value::Null), result("Broken", "error", Value::Null)] {
            tests.take(&event);
        }
        let of = |tests: &Tests, fixer| tests.for_fixer(fixer).iter().map(|r| r.name.clone()).collect::<Vec<_>>();
        assert_eq!(of(&tests, Fixer::Author), ["Spec", "Both"]);
        assert_eq!(of(&tests, Fixer::Agent), ["Code", "OnlyCode"]);
        assert_eq!(tests.status().unwrap(), "tests 6/6 · 4 failed");
        assert_eq!(tests.failed(), ["Spec", "Code", "OnlyCode", "Both", "Broken"]);
        assert!(to_author(&tests.for_fixer(Fixer::Author)).contains("## Both\n\nFix Both"));
        tests.take(&result("Code", "pass", Value::Null));
        assert_eq!(of(&tests, Fixer::Agent), ["OnlyCode"]);
        assert_eq!(tests.results.len(), 6);
    }

    #[test]
    fn the_entry_shows_the_work_and_counts_what_is_quiet() {
        let shown = |run: &Progress, expanded| run.lines(expanded, &Theme::named("plain"), 90).iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n");
        let mut run = Progress::new(1, "Codex", (0..14).map(|i| format!("T{i}")));
        for name in ["T0", "T1", "T2"] {
            run.take(&json!({"type": "started", "name": name}));
        }
        run.take(&json!({"type": "activity", "name": "T0", "text": "reading src/a.rs"}));
        run.take(&result("T1", "fail", Value::Null));
        run.take(&result("T2", "pass", Value::Null));
        let text = shown(&run, false);
        assert!(text.contains("2 of 14 · 1 passed · 1 failed · Codex") && text.contains("T0  reading src/a.rs") && text.contains("T1  why") && text.contains("1 passed · 11 waiting"), "{text}");
        assert!(!text.contains("T2") && shown(&run, true).contains("T13"));
        run.end(true);
        assert!(!run.live() && shown(&run, false).contains("stopped"));
    }

    #[test]
    fn a_new_test_opens_with_both() {
        let form = Draft::new("The total stays the same").form();
        let field = form.fields.iter().find(|f| f.key == "against").unwrap();
        assert_eq!(field.value, "both");
        let FieldKind::Choice(sides) = &field.kind else { panic!("not a choice") };
        assert_eq!(sides[0].0, "both");
    }

    #[test]
    fn a_long_list_of_failures_goes_in_parts() {
        let one = |i: usize| TestResult { name: format!("T{i}"), file: String::new(), status: "fail".into(), reason: String::new(), explanation: None, sides: None, fix_prompt: Some("x".repeat(6000)), against: "code".into() };
        let many: Vec<TestResult> = (0..5).map(one).collect();
        let (prompt, count) = to_agent(&many.iter().collect::<Vec<_>>());
        assert!(count == 3 && prompt.len() < ROOM, "{count}");
    }
}
