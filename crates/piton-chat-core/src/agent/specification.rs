//! The specification context: its checks, its brief and the end of its
//! turns.

use super::*;

/// The state of the specification of the project.
pub struct SpecState {
    /// False when no specification can be implemented, so the spec-only mode
    /// stays on.
    pub implementation: bool,
    /// The project has no specbase yet. The first edit of the author or an
    /// import writes it.
    pub blank: bool,
    /// The specification root, `piton.config.pi` and `.piton/`, in a
    /// project with a specbase.
    pub protected: Option<crate::workflow::Protected>,
    /// The specification files that the author changed since the last
    /// format.
    pub(super) unformatted: std::collections::BTreeSet<String>,
    /// The check of new specification work before a handoff. The tests of
    /// other behaviour leave it off.
    pub readiness: bool,
    /// The confinement of commands in the implementation context. The
    /// first use finds it.
    pub(super) confinement: std::sync::OnceLock<Option<crate::tools::shell::Confinement>>,
}

impl SpecState {
    pub(super) fn new(protected: Option<crate::workflow::Protected>) -> SpecState {
        SpecState { implementation: true, blank: false, protected, unformatted: Default::default(), readiness: !cfg!(test), confinement: std::sync::OnceLock::new() }
    }

    /// The confinement of commands in the implementation context, or
    /// `None` when this machine or project cannot have one.
    pub(super) fn confinement(&self) -> Option<crate::tools::shell::Confinement> {
        self.confinement.get_or_init(|| crate::tools::shell::Confinement::of(self.protected.as_ref()?)).clone()
    }

    /// The confinement of commands of the reviewer: the whole project is
    /// read-only, apart from build output. `None` without bubblewrap.
    pub(super) fn review_confinement(&self) -> Option<crate::tools::shell::Confinement> {
        let mut confinement = self.confinement()?;
        let root = confinement.root.clone();
        confinement.read_only.insert(0, root.clone());
        confinement.writable = ["target", "node_modules/.cache", "build", "dist"].iter().map(|d| root.join(d)).filter(|d| d.is_dir()).collect();
        Some(confinement)
    }

    /// True when a path belongs to the specification.
    pub(super) fn guards(&self, path: &str) -> bool {
        self.protected.as_ref().is_some_and(|p| p.guards(path))
    }

    /// The implementation files whose content differs from the start of the
    /// handoff, relative to the root.
    pub(super) fn delivered_files(&self, root: &std::path::Path, progress: &crate::workflow::Progress) -> Vec<String> {
        progress.delivered().map(|p| p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned()).filter(|f| !self.guards(f)).collect()
    }
}

// piton: Chat.specificationFirst.validity
// piton: ChatLimits.specification
/// The rounds without fewer errors after which the author stops.
pub(super) const INVALID_ROUNDS: usize = crate::limits::SPECIFICATION_INVALID_ROUNDS;

/// The errors of the specification that one message shows.
pub(super) const SHOWN_ERRORS: usize = 20;

impl Agent {
    /// The note that tells the author where a new specification goes, or
    /// `None` when the project has one.
    // piton: Chat.specificationFirst.mandatory
    pub(super) fn blank_note(&self) -> Option<String> {
        let dir = self.spec.blank.then(|| crate::workflow::new_specbase(&self.ctx.root)).flatten()?;
        let next = self.ctx.library().recovery("no-specification", None).map(|(_, next)| format!(" {next}")).unwrap_or_default();
        Some(format!("Session note: this project has no Piton specification yet. Its directory will be {dir}/.{next}"))
    }

    /// Writes the specbase of a project without one. What guards the
    /// specification follows its new place. An error when nothing can be
    /// written.
    // piton: Chat.specificationFirst.mandatory
    pub(crate) fn start_specification(&mut self) -> Result<(), String> {
        if !self.spec.blank {
            return Ok(());
        }
        let root = self.ctx.root.clone();
        let note = crate::workflow::start_project(&root);
        if note.is_none() && !root.join("piton.config.pi").exists() {
            return Err(format!("The specification was not started, because {} cannot be written.", root.display()));
        }
        self.spec.blank = false;
        self.spec.protected = protection(&self.ctx, &self.config);
        self.event("specification", json!({"started": note}));
        // piton: ImplementationLifecycle.state
        // The ledger starts from the empty specification, so the first
        // declarations are outstanding.
        let has_code = crate::workflow::files(&root).keys().any(|f| crate::ledger::is_code(f) && !self.spec.guards(&f.to_string_lossy()));
        crate::ledger::Ledger::open(&root, &Default::default(), has_code).map(|_| ())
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

    // piton: Chat.specificationFirst.formatting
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
                    crate::ledger::Ledger::open(&root, &current, has_code)?
                }
            };
            Ok(Some(WorkState { ledger, current, health }))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    // piton: ImplementationLifecycle.reporting
    /// The outstanding declarations, for piton_outstanding.
    pub(super) async fn list_obligations(&self) -> ToolOutput {
        match self.work_state().await {
            Ok(Some(state)) => ToolOutput::ok("piton_outstanding", crate::ledger::listing(&state.standing())),
            Ok(None) => ToolOutput::ok("piton_outstanding", "This directory has no Piton specification, so nothing is outstanding."),
            Err(why) => ToolOutput::error("piton_outstanding", why),
        }
    }

    // piton: ImplementationLifecycle.reporting
    /// Adds a note about the open obligations to the next message of the
    /// author, and ends the brief of work that is complete.
    pub async fn note_obligations(&mut self) {
        if !self.spec_first() {
            return;
        }
        match self.work_state().await {
            Ok(Some(state)) => {
                let standing = state.standing();
                let open = &standing.open;
                // piton: ExecutionBrief.lifecycle
                let had = self.workflow.brief.is_some();
                let keys = open.iter().map(|o| o.key.clone()).collect();
                if self.workflow.carry_brief(&keys) {
                    if let Some(brief) = &self.workflow.brief {
                        self.turn.notes.push(format!("[Harness: the execution brief of the unfinished work still holds: {}. {} replaces it when the user says otherwise.]", brief.summary(), crate::brief::TOOL));
                    }
                } else if had {
                    self.event("brief", Value::Null);
                }
                // piton: SpecificationOnlyMode.behaviour
                // The note about open work asks for a handoff, and the mode
                // has none. The faults of the specification stay.
                let mut told = state.standing();
                if self.spec_only {
                    told.open.clear();
                    told.unconfirmed.clear();
                }
                if let Some(note) = crate::ledger::note(&told) {
                    self.event("obligations", json!({"unconfirmed": standing.unconfirmed.len(), "unreached": standing.unreached, "errors": standing.errors.len(), "open": open.iter().map(|o| json!({"key": o.key, "change": o.change, "last": o.last.as_ref().map(|a| a.outcome.label()), "attempts": o.attempts})).collect::<Vec<_>>()}));
                    self.turn.notes.push(note);
                }
            }
            Ok(None) => {}
            Err(why) => {
                self.event("state_fault", json!(why));
                self.turn.notes.push(format!("Harness: {} Tell the user. Questions and edits of the specification work; a handoff is refused.", why));
            }
        }
    }

    // piton: ExecutionBrief.lifecycle
    /// Joins the brief to the work of the message that ends. A message that
    /// did not run to its end leaves the work open, for a retry.
    pub(super) async fn close_brief(&mut self, done: bool) {
        // piton: ExecutionBrief.lifecycle
        // The end of the work belongs to this turn, however it ended.
        if self.workflow.ended_by_user() {
            self.workflow.brief = self.workflow.brief.take().map(|b| crate::brief::Brief { report_only: false, ..b }).filter(|b| !b.is_empty());
            self.event("brief", json!(self.workflow.brief));
        }
        if !self.spec_first() || self.workflow.brief.as_ref().is_none_or(|b| b.persistent) {
            return;
        }
        if done || self.workflow.brief_work.is_some() {
            let mut work = self.workflow.brief_work.take().unwrap_or_default();
            // A carried brief keeps its own work.
            if !self.workflow.brief_carried {
                if let (Some(start), Some(now)) = (self.workflow.start.clone(), self.spec_snapshot().await) {
                    work.extend(piton_query::diff::diff(&start, &now).changes.into_iter().map(|c| c.key));
                }
            }
            self.workflow.brief_work = Some(work);
        }
        if done && self.workflow.brief.as_ref().is_some_and(|b| b.specification_only) {
            self.workflow.brief = self.workflow.brief.take().map(|b| crate::brief::Brief { specification_only: false, ..b }).filter(|b| !b.is_empty());
            self.event("brief", json!(self.workflow.brief));
        }
        if let Some(work) = &self.workflow.brief_work {
            self.event("brief_work", json!(work));
        }
    }

    // piton: ExecutionReliability.checks
    /// Compares the files with the last look of the implementation.
    pub(super) async fn reconcile(&mut self) {
        let root = self.ctx.root.clone();
        let Some(mut progress) = self.workflow.active.as_mut().map(|a| std::mem::take(&mut a.progress)) else { return };
        let (progress, found) = tokio::task::spawn_blocking(move || {
            let found = progress.reconcile(&root);
            (progress, found)
        })
        .await
        .expect("the comparison of the files does not panic");
        if let Some(active) = self.workflow.active.as_mut() {
            active.progress = progress;
        }
        if !found.is_empty() {
            self.event("outside_change", json!(found));
        }
    }

    // piton: ExecutionBrief
    /// `set_execution_brief` of the author.
    pub(super) fn set_brief_from(&mut self, input: &Value) -> ToolOutput {
        // piton: SpecificationOnlyMode.behaviour
        if self.spec_only {
            return ToolOutput::error(crate::brief::TOOL, format!("{} spec-only mode is on, so no operation needs a brief.", crate::workflow::REFUSAL));
        }
        match crate::brief::Brief::from_input(input) {
            Ok(brief) => {
                let summary = brief.summary();
                let skip_note = if brief.verification == crate::brief::Verification::Skip { " The implementer and the reviewer will not run tests or lints; builds are permitted." } else { "" };
                let expiry = if brief.persistent { "It holds until the user changes it" } else { "It holds until the work of this request is complete, also after a continue or a retry" };
                self.set_brief(Some(brief));
                ToolOutput::ok(format!("brief: {summary}"), format!("The execution brief is set: {summary}. It reaches the implementer and the reviewer of this request; it is not part of the specification. {expiry}.{skip_note}"))
            }
            Err(error) => ToolOutput::error(crate::brief::TOOL, error),
        }
    }

    /// Sets or clears the brief, and records it.
    pub fn set_brief(&mut self, brief: Option<crate::brief::Brief>) {
        self.workflow.brief = brief.filter(|b| !b.is_empty());
        self.workflow.brief_work = None;
        self.workflow.brief_carried = false;
        self.event("brief", json!(self.workflow.brief));
    }

    // piton: Chat.specificationFirst.validity
    /// True when the author ends a turn that changed the specification while
    /// it has errors. The author gets the errors, and the turn goes on. It
    /// stops when the number of errors did not fall in some rounds.
    pub(super) async fn author_left_errors(&mut self, events: &UnboundedSender<AgentEvent>) -> bool {
        if !self.spec_first() || !self.workflow.specified || self.workflow.implementing() {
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
        if !self.spec_first() || !self.workflow.specified || self.workflow.implementing() || self.workflow.invalid.is_some() {
            return false;
        }
        let Some(gaps) = self.request_gaps(events).await else { return false };
        let message = Message { role: Role::User, content: vec![Block::Text { text: format!("[Harness: {gaps}]") }] };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        true
    }

    // piton: Chat.specificationFirst.completion
    /// True when the author ends a turn whose specification changed without
    /// a handoff: it gets the recovery once, unless the brief says that the
    /// operation changes only the specification.
    pub(super) async fn author_missing_outcome(&mut self) -> bool {
        if !self.spec_first() || self.spec_only || self.ctx.import.running() || self.workflow.nudged || self.workflow.handoffs > 0 || self.workflow.implementing() {
            return false;
        }
        if self.workflow.brief.as_ref().is_some_and(|b| b.specification_only) {
            return false;
        }
        let (Some(start), Some(now)) = (self.workflow.start.clone(), self.spec_snapshot().await) else { return false };
        let changed: Vec<String> = piton_query::diff::diff(&start, &now).changes.iter().map(|c| c.key.rsplit('#').next().unwrap_or(&c.key).to_string()).collect();
        if changed.is_empty() {
            return false;
        }
        self.workflow.nudged = true;
        let mut text = format!(
            "[Harness: the specification changed in this request ({}), and no handoff ran, so nothing implements it yet. If the user asked for implementation, call {}. If the user asked for a change of the specification only, record that with {} (specificationOnly) and say so.",
            changed.join(", "),
            crate::workflow::TRANSITION,
            crate::brief::TOOL
        );
        if let Some((_, next)) = self.ctx.library().recovery("missing-outcome", None) {
            text.push_str(&format!(" {next}"));
        }
        text.push(']');
        self.event("recovery", json!({"event": "missing-outcome", "role": "author", "changed": changed}));
        let message = Message { role: Role::User, content: vec![Block::Text { text }] };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        true
    }

    /// The status of the user message, from facts: the outcome of its
    /// last handoff, and specification changes that wait for an
    /// implementation.
    pub(super) async fn report_turn(&mut self, events: &UnboundedSender<AgentEvent>) {
        // The last handoff reports its own work. What changed after it, or
        // without it, waits when the implementation state says so.
        let since = self.workflow.outcomes.last().map(|(h, _)| h.snapshot.clone()).or_else(|| self.workflow.start.clone());
        let mut waiting = Vec::new();
        let mut fault = None;
        match self.work_state().await {
            Ok(Some(state)) => {
                // piton: Chat.specificationFirst.validity
                let errors = &state.health.errors;
                if let Some(first) = errors.first().filter(|_| self.workflow.specified) {
                    fault = Some(format!("the specification does not build: it has {} error{}, first {first}", errors.len(), if errors.len() == 1 { "" } else { "s" }));
                }
                if let Some(since) = since {
                    let changed: std::collections::BTreeSet<String> = piton_query::diff::diff(&since, &state.current).changes.into_iter().map(|c| c.key).collect();
                    waiting = state.ledger.obligations(&state.current).into_iter().filter(|o| changed.contains(&o.key)).map(|o| crate::ledger::short(&o.key).to_string()).collect();
                }
            }
            Ok(None) => {}
            Err(why) => fault = Some(why),
        }
        let mut parts = Vec::new();
        if let Some((_, outcome)) = self.workflow.outcomes.last() {
            parts.push(outcome.text.clone());
        }
        // piton: SpecificationOnlyMode.behaviour
        if !waiting.is_empty() && !self.spec_only {
            parts.push(format!("specification changes wait for implementation: {}", waiting.join(", ")));
        }
        parts.extend(fault);
        if parts.is_empty() {
            return;
        }
        let text = parts.join("; ");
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
