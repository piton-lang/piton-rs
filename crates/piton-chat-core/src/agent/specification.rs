//! The specification of the project: its start, its checks and the end of
//! the turns that change it.

use super::*;

/// The state of the specification of the project.
pub struct SpecState {
    /// The project has no specbase yet. The first edit of the author or an
    /// import writes it.
    pub blank: bool,
    /// The specification root, `piton.config.pi` and `.piton/`, in a
    /// project with a specbase.
    pub protected: Option<crate::workflow::Protected>,
    /// The specification files that the author changed since the last
    /// format.
    pub(super) unformatted: std::collections::BTreeSet<String>,
}

impl SpecState {
    pub(super) fn new(protected: Option<crate::workflow::Protected>) -> SpecState {
        SpecState { blank: false, protected, unformatted: Default::default() }
    }

    /// True when a path belongs to the specification.
    pub(super) fn guards(&self, path: &str) -> bool {
        self.protected.as_ref().is_some_and(|p| p.guards(path))
    }
}

// piton: AuthoringWorkflow.validity
// piton: ChatLimits.specification
/// The rounds without fewer errors after which the author stops.
pub(super) const INVALID_ROUNDS: usize = crate::limits::SPECIFICATION_INVALID_ROUNDS;

/// The errors of the specification that one message shows.
pub(super) const SHOWN_ERRORS: usize = 20;

impl Agent {
    /// The note that tells the author where a new specification goes, or
    /// `None` when the project has one.
    // piton: AuthoringWorkflow.mandatory
    pub(super) fn blank_note(&self) -> Option<String> {
        let dir = self.spec.blank.then(|| crate::workflow::new_specbase(&self.ctx.root)).flatten()?;
        let next = self.ctx.library().recovery("no-specification", None).map(|(_, next)| format!(" {next}")).unwrap_or_default();
        Some(format!("Session note: this project has no Piton specification yet. Its directory will be {dir}/.{next}"))
    }

    /// Writes the specbase of a project without one. What guards the
    /// specification follows its new place. An error when nothing can be
    /// written.
    // piton: AuthoringWorkflow.mandatory
    pub(crate) fn start_specification(&mut self) -> Result<(), String> {
        if !self.spec.blank {
            return Ok(());
        }
        // piton: ImplementationLifecycle.state
        if !self.history.repository {
            return Err("The specification was not started, because this directory is not in a git repository. git init starts one.".into());
        }
        let root = self.ctx.root.clone();
        let note = crate::workflow::start_project(&root);
        if note.is_none() && !root.join("piton.config.pi").exists() {
            return Err(format!("The specification was not started, because {} cannot be written.", root.display()));
        }
        self.spec.blank = false;
        self.spec.protected = protection(&self.ctx);
        self.event("specification", json!({"started": note}));
        // piton: ImplementationLifecycle.state
        // The state starts from the empty specification, so the first
        // declarations are outstanding.
        let has_code = crate::workflow::files(&root).keys().any(|f| crate::ledger::is_code(f) && !self.spec.guards(&f.to_string_lossy()));
        crate::ledger::Ledger::open(&root, &Default::default(), has_code)?.save()
    }

    /// Starts the state on disk, or migrates a ledger of an earlier version,
    /// before the first write of a round: an edit or a command.
    /// A round that writes nothing else never writes the state.
    // piton: ImplementationLifecycle.state
    pub(super) async fn keep_state(&mut self) {
        if !self.spec_first() || !self.history.repository || self.spec.blank || self.history.kept {
            return;
        }
        let root = self.ctx.root.clone();
        let needed = tokio::task::spawn_blocking(move || match crate::ledger::Ledger::load(&root) {
            Ok(None) => true,
            Ok(Some(ledger)) => ledger.needs_migration(),
            Err(_) => false,
        })
        .await
        .unwrap_or(false);
        if !needed {
            self.history.kept = true;
            return;
        }
        // A specification that does not compile gives no state yet. The next
        // write tries again.
        if let Ok(Some(state)) = self.work_state().await {
            self.history.kept = true;
            if let Err(why) = state.ledger.save() {
                self.turn.notes.push(format!("[Harness: the implementation state was not saved: {why}]"));
            }
        }
    }

    /// True when the specification-driven workflow applies. Only the user
    /// turns it off, with the profile feature `spec_first`.
    pub fn spec_first(&self) -> bool {
        self.config.harness.spec_first
    }

    /// The errors of the specification. The compilation runs off the async
    /// thread.
    pub(super) async fn specification_errors(&self) -> Vec<String> {
        let Some(tools) = self.ctx.piton.clone() else { return Vec::new() };
        tokio::task::spawn_blocking(move || tools.all_errors()).await.unwrap_or_default()
    }

    // piton: AuthoringWorkflow.formatting
    /// Formats the specification files that the author changed. The model
    /// must read a formatted file again before it edits the file.
    pub(super) async fn format_specification(&mut self, events: &UnboundedSender<AgentEvent>) {
        let files = std::mem::take(&mut self.spec.unformatted);
        if files.is_empty() {
            return;
        }
        let root = self.ctx.root.clone();
        let Ok(formatted) = tokio::task::spawn_blocking(move || crate::workflow::format_files(&root, &files)).await else { return };
        if formatted.is_empty() {
            return;
        }
        let paths: Vec<String> = formatted.iter().map(|c| c.path.clone()).collect();
        self.conversation.invalidate(&paths, "piton format");
        self.event("formatted", json!(paths));
        self.add_note(format!("Session note: the harness ran piton format on {}. Read a file again before you change it.", paths.join(", ")));
        let _ = events.send(AgentEvent::Formatted(formatted));
    }

    /// The current specification, off the async thread.
    pub(super) async fn spec_snapshot(&self) -> Option<piton_query::snapshot::SpecSnapshot> {
        if self.spec.blank {
            return Some(Default::default());
        }
        let tools = self.ctx.piton.clone()?;
        tokio::task::spawn_blocking(move || tools.snapshot()).await.ok()
    }

    // piton: ImplementationLifecycle.state
    /// The implementation state of the project with the current
    /// specification. A project without one gets a ledger. `None` without
    /// a specification; an error when the state file cannot be used.
    pub(super) async fn work_state(&self) -> Result<Option<WorkState>, String> {
        let Some(tools) = self.ctx.piton.clone().filter(|_| !self.spec.blank) else { return Ok(None) };
        let root = self.ctx.root.clone();
        let protected = self.spec.protected.clone();
        // piton: ImplementationLifecycle.state
        // A new state starts from the specification before the edits of
        // this round. It is on disk only after the first write.
        let start = self.workflow.start.clone();
        tokio::task::spawn_blocking(move || {
            // A damaged state refuses before any other work.
            let held = crate::ledger::Ledger::load(&root)?;
            let (current, health) = tools.health();
            // piton: Build.entry
            // Without its entry the specification has no state to compare or
            // to record. A new ledger would keep a wrong one.
            if let Some(why) = &health.missing_entry {
                return Err(why.clone());
            }
            let ledger = match held {
                Some(ledger) => ledger,
                None => {
                    let has_code = crate::workflow::files(&root).keys().any(|f| crate::ledger::is_code(f) && protected.as_ref().is_none_or(|p| !p.guards(&f.to_string_lossy())));
                    crate::ledger::Ledger::open(&root, start.as_ref().unwrap_or(&current), has_code)?
                }
            };
            Ok(Some(WorkState { ledger, current, health }))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// The outstanding declarations, for piton_outstanding.
    pub(super) async fn list_obligations(&self) -> ToolOutput {
        match self.work_state().await {
            Ok(Some(state)) => ToolOutput::ok("piton_outstanding", crate::ledger::listing(&state.standing())),
            Ok(None) => ToolOutput::ok("piton_outstanding", "This directory has no Piton specification, so nothing is outstanding."),
            Err(why) => ToolOutput::error("piton_outstanding", why),
        }
    }

    // piton: ImplementationLifecycle.state
    /// Adds a note about a fault of the implementation state and about the
    /// errors of the specification to the next message of the author.
    pub async fn note_faults(&mut self) {
        if !self.spec_first() {
            return;
        }
        match self.work_state().await {
            Ok(Some(state)) => self.turn.notes.extend(crate::ledger::note(&state.standing())),
            Ok(None) => {}
            Err(why) => {
                self.event("state_fault", json!(why));
                self.turn.notes.push(format!("Harness: {why} Tell the user. Questions and edits of the specification still work."));
            }
        }
    }

    // piton: AuthoringWorkflow.validity
    /// True when the author ends a turn that changed the specification while
    /// it has errors. The author gets the errors, and the turn goes on. It
    /// stops when the number of errors did not fall in some rounds.
    pub(super) async fn author_left_errors(&mut self, events: &UnboundedSender<AgentEvent>) -> bool {
        if !self.spec_first() || !self.workflow.specified {
            return false;
        }
        let errors = self.specification_errors().await;
        if errors.is_empty() {
            self.workflow.invalid = None;
            return false;
        }
        let (fewest, rounds) = match self.workflow.invalid {
            Some((fewest, rounds)) if errors.len() >= fewest => (fewest, rounds + 1),
            _ => (errors.len(), 0),
        };
        self.workflow.invalid = Some((fewest, rounds));
        if rounds >= INVALID_ROUNDS {
            return false;
        }
        let mut text = format!("[Harness: {}", error_list(&errors));
        if let Some((_, next)) = self.ctx.library().recovery("specification-errors", None) {
            text.push_str(&format!("\n{next}"));
        }
        text.push(']');
        let _ = events.send(AgentEvent::Notice(format!("The specification does not build yet: {} error{} left. The author corrects {}.", errors.len(), if errors.len() == 1 { "" } else { "s" }, if errors.len() == 1 { "it" } else { "them" })));
        self.event("recovery", json!({"event": "specification-errors", "role": "author", "errors": errors}));
        let message = Message { role: Role::User, content: vec![Block::Text { text }] };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        true
    }

    /// Keeps a message of the user for the comparison with the specification.
    pub(super) fn keep_request(&mut self, text: &str) {
        if self.ctx.import.judge.lock().unwrap().is_some() && !self.ctx.import.running() {
            self.understanding.uncompared.push(text.to_string());
        }
    }

    /// The count of the declarations that this turn changed, and the whole
    /// specification with those first. Nothing without a change.
    pub(super) async fn changed_declarations(&self) -> Option<(usize, Vec<(String, String)>)> {
        let now = self.spec_snapshot().await?;
        let start = self.workflow.start.clone().unwrap_or_default();
        let changed: std::collections::BTreeSet<String> = piton_query::diff::diff(&start, &now).changes.into_iter().map(|c| c.key).collect();
        if changed.is_empty() {
            return None;
        }
        let (first, rest): (Vec<_>, Vec<_>) = now.declarations.values().partition(|d| changed.contains(&d.key));
        Some((changed.len(), first.into_iter().chain(rest).map(|d| (crate::ledger::short(&d.key).to_string(), Value::from(d.resolved.clone()).to_string())).collect()))
    }

    /// Compares the messages of the user with the specification, each one
    /// once. Gives the text for the author when something seems to miss.
    // piton: RequestCoverage.moment
    pub(super) async fn request_gaps(&mut self, events: &UnboundedSender<AgentEvent>) -> Option<String> {
        let judge = self.ctx.import.judge.lock().unwrap().clone()?;
        if self.understanding.uncompared.is_empty() || self.ctx.import.running() {
            return None;
        }
        let (_, declarations) = self.changed_declarations().await?;
        let messages = std::mem::take(&mut self.understanding.uncompared);
        let shown = self.workflow.shown.clone();
        self.show("request coverage", events);
        let cancel = self.turn.turn_cancel.clone();
        let result = tokio::select! {
            result = crate::coverage::compare(&judge, &messages, &declarations) => Some(result),
            _ = cancel.cancelled() => None,
        };
        self.show(&shown, events);
        match result? {
            Err(why) => {
                self.event("coverage", json!({"failure": why}));
                let _ = events.send(AgentEvent::Notice(format!("The decision model did not compare your request with the specification: {why}. The work goes on.")));
                None
            }
            Ok(found) => {
                self.event("coverage", json!(found));
                if found.gaps.is_empty() {
                    return None;
                }
                let list = found.list();
                let _ = events.send(AgentEvent::Notice(format!("The decision model thinks that the specification does not hold all of your request yet. The author looks at:\n{}", list.trim_end())));
                let next = self.ctx.library().recovery("request-coverage", None).map(|(_, next)| next).unwrap_or_default();
                Some(format!("A small decision model compared the messages of the user with the specification. These requirements seem not to be there:\n{list}{next}"))
            }
        }
    }

    /// True when the author ends a turn that changed the specification and
    /// a requirement seems to miss. The turn goes on once.
    // piton: RequestCoverage.result
    pub(super) async fn author_left_gaps(&mut self, events: &UnboundedSender<AgentEvent>) -> bool {
        // A specification that still has errors does not count as ended.
        if !self.spec_first() || !self.workflow.specified || self.workflow.invalid.is_some() {
            return false;
        }
        let Some(gaps) = self.request_gaps(events).await else { return false };
        let message = Message { role: Role::User, content: vec![Block::Text { text: format!("[Harness: {gaps}]") }] };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        true
    }

    /// Shows a new label on the status line and records it.
    pub(super) fn show(&mut self, label: &str, events: &UnboundedSender<AgentEvent>) {
        if self.workflow.shown == label {
            return;
        }
        self.workflow.shown = label.to_string();
        self.event("phase", json!(label));
        let _ = events.send(AgentEvent::Phase(label.to_string()));
    }

    /// The status of a user message that changed the specification: a
    /// specification that does not build, or a fault of the state.
    // piton: AuthoringWorkflow.completion
    pub(super) async fn report_turn(&mut self, events: &UnboundedSender<AgentEvent>) {
        let text = match self.work_state().await {
            Ok(Some(state)) => {
                let errors = &state.health.errors;
                let Some(first) = errors.first().filter(|_| self.workflow.specified) else { return };
                format!("the specification does not build: it has {} error{}, first {first}", errors.len(), if errors.len() == 1 { "" } else { "s" })
            }
            Ok(None) => return,
            Err(why) => why,
        };
        self.event("turn_status", json!(text));
        let _ = events.send(AgentEvent::Status(text));
    }
}

/// The errors of the specification for the model.
pub(super) fn error_list(errors: &[String]) -> String {
    let more = errors.len().saturating_sub(SHOWN_ERRORS);
    let mut text = format!("the specification has {} error{}:\n{}", errors.len(), if errors.len() == 1 { "" } else { "s" }, errors.iter().take(SHOWN_ERRORS).cloned().collect::<Vec<_>>().join("\n"));
    if more > 0 {
        text.push_str(&format!("\nand {more} more"));
    }
    text
}
