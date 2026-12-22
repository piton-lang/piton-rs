//! `/build`: the dialog that gives work to another coding agent, the start
//! of that agent in this terminal, and the record of what it built.

// piton: BuildHandoff

use super::overlay::{self, Entry, Extra, Outcome, Overlay, Picker, Purpose};
use super::{clipboard, App, Background};
use piton_chat_core::handover::{self, Handover, Launch};

/// The title of the dialog that waits for the specification.
const READING: &str = "Build";

/// The state of the build dialog.
#[derive(Default)]
pub struct Build {
    /// The prompt of the dialog that is open, or of the last build.
    pub handover: Option<Handover>,
    /// The note of the user for the agent that gets it.
    pub note: String,
}

impl Build {
    /// What the user does after a build that runs elsewhere.
    fn after_hint(&self) -> &'static str {
        match self.handover.as_ref().is_some_and(|h| h.build.is_some()) {
            true => " /test checks the result, and /build done records it as complete.",
            false => " /test failed runs the tests again after it.",
        }
    }
}

impl App {
    pub(super) fn build_command(&mut self, rest: &str) {
        if rest == "spec" {
            self.spec_tool("build");
            return;
        }
        if rest == "done" {
            let (root, sender, shared) = (self.shared.root.clone(), self.channels.background.clone(), self.shared.ctx.import.clone());
            let timeout = std::time::Duration::from_secs(self.shared.config.limits.command_timeout.max(1));
            tokio::task::spawn_blocking(move || {
                let result = handover::complete(&root, timeout);
                // piton: CodeComparison.handoff
                shared.settle_differences(&root);
                let _ = sender.send(Background::Recorded(result));
            });
            return;
        }
        if self.turn.busy.is_some() {
            self.info("The author still works on the specification. Build when the turn ends, or press Esc to interrupt it.");
            return;
        }
        // piton: ImplementationLifecycle.state
        if !piton_chat_core::history::repository(&self.shared.root) {
            self.info("A build needs a git repository, because its record and its code go into a commit. git init starts one.");
            return;
        }
        self.dialogs.overlay = Some(Overlay::Busy(overlay::Busy { title: READING.into(), text: "Reading the specification".into(), since: std::time::Instant::now() }));
        self.screens.build.note = if rest == "implementation" { String::new() } else { rest.to_string() };
        let (root, sender) = (self.shared.root.clone(), self.channels.background.clone());
        tokio::task::spawn_blocking(move || {
            let _ = sender.send(Background::Handover(handover::prepare(&root)));
        });
    }

    /// The prompt is ready, or the reason why there is none.
    pub(super) fn handover_read(&mut self, result: Result<Handover, String>) {
        // The user closed the dialog before the end.
        if !matches!(&self.dialogs.overlay, Some(Overlay::Busy(b)) if b.title == READING) {
            return;
        }
        self.dialogs.overlay = None;
        match result {
            Ok(handover) => self.offer(handover),
            Err(why) => self.info(why),
        }
    }

    /// Asks where the prompt goes.
    // piton: BuildHandoff.destinations
    pub(super) fn offer(&mut self, handover: Handover) {
        if handover.build.is_none() {
            self.screens.build.note.clear();
        }
        self.screens.build.handover = Some(handover);
        self.ask_destination();
    }

    fn ask_destination(&mut self) {
        let Some(handover) = &self.screens.build.handover else { return };
        let last = handover::last_destination(&self.shared.root);
        let entries = handover::destinations(&self.shared.config.agents)
            .into_iter()
            .map(|d| Entry { current: d.installed && last.as_deref() == Some(d.key.as_str()), disabled: (!d.installed).then(|| "not installed".into()), key: d.key, label: d.label, detail: if d.installed { d.detail.into() } else { String::new() }, ..Entry::default() })
            .collect();
        let mut picker = Picker::new("Send it to", Purpose::Build, entries);
        picker.search = false;
        picker.hint = if self.screens.build.note.is_empty() { handover.about.clone() } else { format!("{} · your note: {}", handover.about, self.screens.build.note) };
        picker.hint = super::text::truncate(&picker.hint, 90, "…");
        picker.extras = vec![Extra { key: 'n', name: if self.screens.build.note.is_empty() { "add a note for the agent" } else { "change the note" } }];
        // piton: BuildHandoff.destinations
        if handover.other.is_some() {
            picker.extras.push(Extra { key: 'o', name: if handover.only { "the whole specification" } else { "only the differences" } });
        }
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    /// Sends the prompt to the destination that the user chose.
    fn give(&mut self, to: &str) {
        let Some(handover) = self.screens.build.handover.clone() else { return };
        let prompt = handover.with(&self.screens.build.note);
        self.dialogs.overlay = None;
        let to = to.to_string();
        let launch = match to.as_str() {
            "copy" => {
                clipboard::copy(&prompt);
                None
            }
            "file" => {
                let path = self.shared.root.join(handover::FILE);
                // piton: ImplementationLifecycle.state
                // Git ignores the directory of the files of this computer.
                let written = piton_chat_core::ledger::chat_dir(&self.shared.root).and_then(|_| std::fs::write(&path, &prompt));
                if let Err(error) = written {
                    return self.error(format!("{}: {error}", handover::FILE));
                }
                None
            }
            agent => match handover::launch(agent, &self.shared.config.agents, &prompt) {
                Ok(launch) => Some(launch),
                Err(why) => return self.error(why),
            },
        };
        handover::remember_destination(&self.shared.root, &to);
        if let Some(mut build) = handover.build {
            build.to = launch.as_ref().map(|l| l.label.clone()).unwrap_or_default();
            if let Err(error) = handover::remember(&self.shared.root, &build) {
                self.error(format!("The build cannot be recorded later: {error}"));
            }
        }
        match (&launch, to.as_str()) {
            (Some(_), _) => {}
            (None, "copy") => self.info(format!("The prompt is on the clipboard. Paste it into your agent.{}", self.screens.build.after_hint())),
            (None, _) => self.info(format!("The prompt is in {}.{}", handover::FILE, self.screens.build.after_hint())),
        }
        self.requests.terminal = launch;
    }

    /// The agent gave the terminal back.
    // piton: BuildHandoff.completion
    pub(super) async fn returned(&mut self, launch: &Launch, result: Result<(), String>) {
        if let Ok(mut agent) = self.agent.clone().try_lock() {
            agent.add_note(format!("Session note: the user gave work to {}, another coding agent. Files of the project can be different now. Read a file again before you rely on it.", launch.label));
        }
        self.scan();
        if let Err(why) = result {
            self.error(format!("{}: {why}", launch.label));
            return;
        }
        let build = self.screens.build.handover.as_ref().is_some_and(|h| h.build.is_some());
        let entry = |key: &str, label: &str, detail: &str| Entry { key: key.into(), label: label.into(), detail: detail.into(), ..Entry::default() };
        let entries = if build {
            vec![
                entry("test", "Run the tests", "an agent judges each test of the specification"),
                entry("done", "The build is complete", "these declarations no longer wait"),
                entry("later", "It is not complete", "they stay in the next /build"),
            ]
        } else {
            vec![entry("failed", "Run the failed tests again", ""), entry("later", "Not now", "/test failed runs them later")]
        };
        let mut picker = Picker::new(format!("{} ended", launch.label), Purpose::BuildEnded, entries);
        picker.search = false;
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    pub(super) fn recorded(&mut self, result: Result<handover::Recorded, String>) {
        match result {
            Ok(recorded) => {
                match recorded.left {
                    0 => self.info("Recorded as built. Nothing waits."),
                    left => self.info(format!("Recorded as built. {} changed since then and still wait{}; /build gives them.", super::text::plural(left, "declaration"), if left == 1 { "s" } else { "" })),
                }
                if let Some(commit) = recorded.commit {
                    self.info(commit);
                }
            }
            Err(why) => self.error(why),
        }
    }

    pub(super) async fn build_outcome(&mut self, outcome: Outcome) -> Option<Outcome> {
        match outcome {
            Outcome::Chosen(Purpose::Build, to) => self.give(&to),
            Outcome::Extra(Purpose::Build, 'o', _) => {
                if let Some(handover) = self.screens.build.handover.take() {
                    self.screens.build.handover = Some(handover.switch());
                }
                self.ask_destination();
            }
            Outcome::Extra(Purpose::Build, _, _) => {
                self.dialogs.overlay = Some(Overlay::Input(overlay::Input { title: "A note for the agent".into(), purpose: Purpose::BuildNote, help: "Only for this time, such as: commit each part, or use pnpm.".into(), value: self.screens.build.note.clone(), error: None }));
            }
            Outcome::Submitted(Purpose::BuildNote, value) => {
                self.screens.build.note = value.trim().to_string();
                self.ask_destination();
            }
            Outcome::Chosen(Purpose::BuildEnded, key) => {
                self.dialogs.overlay = None;
                match key.as_str() {
                    "test" => self.test_command(""),
                    "failed" => self.test_command("failed"),
                    "done" => self.build_command("done"),
                    _ => {}
                }
            }
            other => return Some(other),
        }
        None
    }
}

/// Starts a program with the terminal and waits for its end.
pub(super) fn run_with_terminal(launch: &Launch, root: &std::path::Path) -> Result<(), String> {
    // Ctrl-C goes to each process of the terminal. It is for the agent, so
    // this process does not end. A handler, and not "ignore", lets the agent
    // start with the default action.
    #[cfg(unix)]
    let before = unsafe {
        extern "C" fn keep(_: libc::c_int) {}
        libc::signal(libc::SIGINT, keep as extern "C" fn(libc::c_int) as libc::sighandler_t)
    };
    let status = std::process::Command::new(&launch.program).args(&launch.args).current_dir(root).status();
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGINT, before);
    }
    // The status says nothing about the work: an agent that the user stops
    // can end with an error after a complete build.
    status.map(|_| ()).map_err(|e| format!("cannot start it: {e}"))
}
