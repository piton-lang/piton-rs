//! The implementation context: its progress, its monitor, its start and
//! its end.

use super::*;

/// The outcome of a handoff for its declarations and its reason.
// piton: ImplementationLifecycle.acknowledgement
pub(super) fn attempt_outcome(status: &crate::workflow::Status, progress: &crate::workflow::Progress) -> (crate::ledger::Outcome, String) {
    use crate::ledger::Outcome;
    use crate::workflow::Status;
    match status {
        Status::Completed | Status::Unchecked => (Outcome::Implemented, crate::workflow::checks_text(&progress.settlement, progress.skip_tests)),
        Status::Partial => (Outcome::Implemented, "recorded beside a failed check that cannot affect it".into()),
        Status::Failed => (Outcome::Failed, "a check is outstanding".into()),
        Status::Invalidated(_) => (Outcome::Interrupted, "the specification changed during the work".into()),
        Status::Returned(problem) => (Outcome::Returned, problem.lines().next().unwrap_or("").chars().take(160).collect()),
        Status::Open(why) => (Outcome::Partial, why.clone()),
        Status::Stopped(why) => (Outcome::Interrupted, format!("stopped: {why}")),
    }
}

impl Agent {
    /// Records the facts of one implementation call: changes, checks and
    /// changes of the specification. Returns a note for the model.
    pub(super) fn record_progress(&mut self, name: &str, input: &Value, output: &ToolOutput, rid: &str, elapsed_ms: u64) -> Option<String> {
        let root = self.ctx.root.clone();
        let state = self.spec.protected.as_ref().map(|p| p.state());
        let active = self.workflow.active.as_mut()?;
        let progress = &mut active.progress;
        progress.step += 1;
        let step = progress.step;
        let since_start = progress.started.map(|t| t.elapsed().as_millis() as u64);
        let mut note: Option<String> = None;
        // A capture that writes only images changes no code.
        if !output.changes.is_empty() && !output.is_error && !output.changes.iter().all(|c| is_image(&c.path)) {
            progress.changed(step);
            progress.settlement.revision += 1;
            let paths: Vec<&str> = output.changes.iter().map(|c| c.path.as_str()).collect();
            progress.last_action = Some(format!("{name} changed {}", paths.join(", ")));
            for change in &output.changes {
                let path = root.join(&change.path);
                match std::fs::metadata(&path) {
                    Ok(meta) => progress.last.insert(path.clone(), (meta.len(), meta.modified().ok())),
                    Err(_) => progress.last.remove(&path),
                };
                match std::fs::read(&path) {
                    Ok(bytes) => progress.contents.insert(path, piton_source::revision(&bytes)),
                    Err(_) => progress.contents.remove(&path),
                };
            }
        }
        let background = crate::tools::arg_bool(input, "background").unwrap_or(false);
        // piton: ExecutionReliability.optional
        if name == "run" && background && !output.is_error {
            let command = crate::tools::arg(input, "command").unwrap_or("").to_string();
            if !crate::workflow::is_check(&command) {
                progress.metrics.first_launch_ms = progress.metrics.first_launch_ms.or(since_start);
                if !output.content.contains("It already ended") {
                    progress.metrics.first_live_ms = progress.metrics.first_live_ms.or(since_start);
                }
                progress.last_action = Some(format!("started `{command}` in the background"));
                progress.procedures.insert("launch".into(), command);
                progress.inputs.clear();
            }
        }
        if name == "run" && !background {
            let command = crate::tools::arg(input, "command").unwrap_or("").to_string();
            let before = progress.last.clone();
            let changed = progress.look(&root);
            let known = |path: &String| before.contains_key(&root.join(path));
            let parts = crate::checks::parts_with(&command, &progress.settlement.project);
            let writes = parts.iter().any(crate::checks::Part::may_write);
            let launches = parts.iter().any(|p| p.purpose == crate::checks::Purpose::Launch);
            // piton: ExecutionReliability.checks
            // New files of a check or of the program are output, not inputs.
            let wrote = changed.iter().filter(|p| !is_image(p)).any(|p| writes || launches && known(p));
            // A change of source code during a command that writes none comes
            // from outside, and the check can have seen either form.
            let outside = !wrote && changed.iter().any(|p| known(p) && piton_source::index::is_source(std::path::Path::new(p)));
            if wrote || outside {
                progress.changed(step);
            }
            let text = output.full.clone().unwrap_or_else(|| output.content.clone());
            let cwd = crate::tools::arg(input, "cwd").filter(|d| !d.is_empty() && *d != ".");
            let line = match cwd {
                Some(dir) => format!("cd {dir} && {command}"),
                None => command.clone(),
            };
            let checks = progress.settlement.record(&crate::checks::Finished {
                command: &line,
                root: &root.to_string_lossy(),
                failed: output.is_error,
                cancelled: output.cancelled,
                output: &text,
                statuses: &output.statuses,
                wrote,
                rid,
                step,
            });
            if outside {
                progress.settlement.revision += 1;
            }
            if !checks.is_empty() {
                progress.metrics.first_check_ms = progress.metrics.first_check_ms.or(since_start);
            }
            for check in &checks {
                use crate::checks::{Outcome, Purpose};
                // piton: Chat.specificationFirst.status
                // A runner that selected zero tests tested nothing.
                if check.why.as_deref() == Some(crate::checks::ZERO) {
                    note = Some("Harness: the check exited successfully, but its runner selected zero tests. It tested nothing.".into());
                    continue;
                }
                let passed = match check.outcome {
                    Outcome::Passed => true,
                    Outcome::Failed => false,
                    Outcome::Unknown => {
                        note = Some(format!("Harness: the result of `{}` in this command is not known. It counts neither as passed nor as failed. Run it alone when you need its result.", check.command));
                        continue;
                    }
                    Outcome::NotRun => {
                        note = Some(format!("Harness: {}. It is no result of the code.", progress.settlement.describe(check)));
                        continue;
                    }
                };
                if passed {
                    if check.purpose == Purpose::Build {
                        progress.metrics.first_build_ms = progress.metrics.first_build_ms.or(since_start);
                    }
                    progress.last_action = Some(format!("the check `{}` passed", check.command));
                }
            }
            if launches && !output.is_error {
                progress.metrics.first_launch_ms = progress.metrics.first_launch_ms.or(since_start);
            }
            let images = image_paths(&command);
            // piton: ExecutionReliability.optional
            let reads = parts.iter().all(|p| p.purpose == crate::checks::Purpose::Read && !p.redirects);
            let older = |p: &String| modified(&root, p).is_some_and(|m| progress.last_change_at.is_some_and(|c| m < c));
            if !images.is_empty() && reads {
                if let Some(path) = images.iter().find(|p| older(p)) {
                    note = Some(format!("Harness: this command did not write {path}, and the image is older than the last change. It is an earlier capture. Do not judge the program from it."));
                }
            } else if !images.is_empty() {
                // An image that the command names, but did not write, is an
                // earlier capture.
                let start = std::time::SystemTime::now() - std::time::Duration::from_millis(elapsed_ms + 1000);
                let stale: Vec<&String> = images.iter().filter(|p| modified(&root, p).is_none_or(|m| m < start || progress.capture.as_ref().is_some_and(|c| c.path == ***p && c.written == Some(m)))).collect();
                let current = progress.settlement.revision;
                let analysed = !launches && !output.is_error && progress.capture.as_ref().is_some_and(|c| images.contains(&c.path) && c.revision == Some(current));
                if stale.is_empty() && !output.is_error {
                    progress.last_action = Some(format!("captured {}", images.join(", ")));
                    progress.capture = Some(crate::workflow::Capture { path: images[0].clone(), revision: Some(current), examined: false, written: modified(&root, &images[0]) });
                    progress.metrics.first_capture_ms = progress.metrics.first_capture_ms.or(since_start);
                    progress.procedures.insert("capture".into(), command.clone());
                } else if analysed {
                    if let Some(capture) = progress.capture.as_mut() {
                        capture.examined = true;
                    }
                    progress.last_action = Some(format!("examined {} with a program", images.join(", ")));
                } else if !stale.is_empty() {
                    let names: Vec<&str> = stale.iter().map(|p| p.as_str()).collect();
                    note = Some(format!("Harness: this command did not write {}. An image there is an earlier capture, or there is none. Do not judge the program from it.", names.join(", ")));
                }
            } else if checks.is_empty() && !wrote && !output.is_error && progress.procedures.contains_key("launch") && !progress.inputs.contains(&command) {
                // A command that worked while the program ran, such as input
                // to the program.
                progress.inputs.push(command);
                if progress.inputs.len() > 3 {
                    progress.inputs.remove(0);
                }
            }
        }
        if name == "read" {
            let path = crate::tools::arg(input, "path").unwrap_or("").to_string();
            if is_image(&path) {
                let fresh = match (modified(&root, &path), progress.last_change_at) {
                    (Some(at), Some(change)) => at >= change,
                    (at, _) => at.is_some(),
                };
                let current = progress.settlement.revision;
                if fresh && progress.capture.as_ref().is_none_or(|c| c.path != path) {
                    progress.capture = Some(crate::workflow::Capture { path: path.clone(), revision: Some(current), examined: false, written: modified(&root, &path) });
                }
                if !fresh && !output.is_error {
                    note = Some(format!("Harness: {path} is older than the last change of the code. It is an earlier capture. Capture again before you judge the change."));
                }
            }
        }
        // A change of the specification ends the implementation.
        if let Some(now) = state {
            let changed = crate::workflow::differ(&active.handoff.state, &now);
            if !changed.is_empty() {
                let note = format!(
                    "Harness: the specification changed during the implementation ({}). The implementation context ends; the specification author decides.",
                    changed.join(", ")
                );
                active.progress.invalidated = Some(changed);
                return Some(note);
            }
        }
        note
    }

    // piton: ProgressAwareness
    /// Gives one call of the implementer to the progress monitor. Returns
    /// the notes of an intervention. The third intervention renews the
    /// context, and the fourth stops the handoff.
    pub(super) fn monitor(&mut self, name: &str, input: &Value, output: &ToolOutput, elapsed_ms: u64) -> Vec<String> {
        let limit = self.config.limits.stall_calls;
        let root = self.ctx.root.clone();
        let Some(active) = self.workflow.active.as_mut() else { return Vec::new() };
        let progress = &mut active.progress;
        let step = progress.step;
        let command = (name == "run").then(|| crate::tools::arg(input, "command").unwrap_or("").to_string());
        // A failed check of the command counts before a passed one.
        let ran: Vec<_> = progress.settlement.checks.iter().filter(|c| c.step == step && matches!(c.outcome, crate::checks::Outcome::Passed | crate::checks::Outcome::Failed)).collect();
        let check = ran.iter().find(|c| c.outcome == crate::checks::Outcome::Failed).or(ran.last()).map(|c| (c.command.clone(), c.outcome == crate::checks::Outcome::Passed, c.purpose));
        let changed: Vec<String> = if output.is_error { Vec::new() } else { output.changes.iter().map(|c| c.path.clone()).collect() };
        // A command that wrote files changed them too.
        let changed = if changed.is_empty() && progress.last_change == Some(step) && command.is_some() {
            progress.delivered().map(|p| p.strip_prefix(&root).unwrap_or(p).to_string_lossy().into_owned()).collect()
        } else {
            changed
        };
        let full = output.full.clone().unwrap_or_else(|| output.content.clone());
        let call = crate::monitor::Call {
            tool: name,
            input,
            result: &full,
            is_error: output.is_error,
            changed,
            check: check.as_ref().map(|(c, p, _)| (c.as_str(), *p)),
            build: check.as_ref().is_some_and(|(_, _, p)| *p == crate::checks::Purpose::Build),
            outside: crate::monitor::reads_outside(&root, name, input),
            elapsed_ms,
        };
        let Some(fired) = progress.monitor.observe(&root, &call, limit) else { return Vec::new() };
        let level = progress.monitor.level;
        self.event("monitor", json!({"pattern": fired.pattern.event(), "level": level, "detail": fired.detail}));
        let mut notes = Vec::new();
        use crate::monitor::Step;
        match fired.step {
            Step::Inform => {
                notes.push(format!("[Harness: {}]", fired.detail));
                if let Some(next) = self.recover(fired.pattern.event(), &format!("{}@{step}", fired.pattern.event())) {
                    notes.push(next);
                }
            }
            Step::Redirect => {
                notes.push(format!("[Harness: {} This is the second pattern without progress. Change the approach now.]", fired.detail));
                if let Some(next) = self.recover("change-approach", &format!("change@{step}")) {
                    notes.push(next);
                }
            }
            Step::Renew => {
                // piton: ProgressAwareness.interventions
                // The memory keeps the patterns as failed approaches.
                self.renewal.boundary = Some(crate::renewal::Trigger::Monitor(fired.detail.clone()));
                notes.push(format!("[Harness: {} The context renews before the next request. The memory keeps what repeated.]", fired.detail));
            }
            Step::Stop => notes.push(format!("[Harness: {} The harness stops this handoff now. Its declarations stay outstanding.]", fired.detail)),
        }
        notes
    }

    /// Starts the implementation context of the pending handoff: a new
    /// conversation whose only user message is the task.
    pub(super) async fn start_implementation(&mut self, events: &UnboundedSender<AgentEvent>) {
        let Some((handoff, call)) = self.workflow.pending.take() else { return };
        self.retire_view("implementer", "earlier implementer");
        self.retire_view("reviewer", "earlier reviewer");
        let held = self.turn.held.take().map(|m| m.content).unwrap_or_default();
        let successor = self.conversation.successor();
        let conversation = std::mem::replace(&mut self.conversation, successor);
        let recall = std::mem::take(&mut *self.ctx.recall.lock().unwrap());
        // Reads of the specification context do not count here.
        self.ctx.seen.lock().unwrap().clear();
        self.ctx.web_seen.lock().unwrap().clear();
        self.ctx.partial.lock().unwrap().clear();
        let root = self.ctx.root.clone();
        let (before, original) = tokio::task::spawn_blocking(move || {
            let files = crate::workflow::files(&root);
            let contents = crate::workflow::contents(&files);
            (files, contents)
        })
        .await
        .unwrap_or_default();
        let mut progress = crate::workflow::Progress {
            last: before.clone(),
            contents: original.clone(),
            settlement: crate::checks::Settlement { project: self.ctx.checks.clone(), ..Default::default() },
            before,
            original,
            processes_before: self.ctx.processes.list().iter().map(|p| p.id).max().unwrap_or(0),
            started: Some(std::time::Instant::now()),
            skip_tests: self.workflow.brief.as_ref().is_some_and(|b| b.verification == crate::brief::Verification::Skip || b.execution != crate::brief::Execution::Any),
            ..Default::default()
        };
        // piton: ContextRenewal.memory
        // The saved state that still holds seeds the new work. The level of
        // the monitor starts at the first step.
        let fingerprints = self.fingerprints().await;
        self.memory.operations.refresh(&self.ctx.root, &fingerprints);
        let saved = std::mem::take(&mut self.renewal.restored_operations).then(|| self.memory.operations.render(&self.ctx.root)).filter(|t| !t.is_empty());
        {
            let operations = &self.memory.operations;
            if let Some(command) = &operations.launch {
                progress.procedures.insert("launch".into(), command.clone());
            }
            if let Some(command) = &operations.capture {
                progress.procedures.insert("capture".into(), command.clone());
            }
            progress.inputs = operations.inputs.clone();
            progress.capture = operations.last_capture.clone().map(|(path, fresh)| crate::workflow::Capture { path, revision: fresh.then_some(0), examined: false, written: None });
            if saved.is_some() {
                progress.last_action = operations.last_action.clone().map(|a| format!("{a} (before the interruption)"));
                progress.monitor.history = operations.patterns.clone();
            }
        }
        self.workflow.last = Some(handoff.clone());
        let task = handoff.task.clone();
        // piton: ContextRenewal.objectives
        // A resumed operation continues its objective when the work has it.
        let objective = saved.is_some().then(|| self.memory.operations.objective.clone()).filter(|o| !crate::renewal::members(&handoff.keys(), o).is_empty());
        self.renewal.start_work(objective);
        // piton: InstructionLibrary.selection
        // The prompt of the implementer is assembled at the handoff, from
        // the project, the task and the brief. It stays the same for the
        // whole context, so the provider can cache it.
        let (name, model) = self.role_model(crate::guidance::Role::Implementer);
        let names: Vec<String> = handoff.changed.iter().map(|(n, _)| n.clone()).chain(handoff.governing.iter().cloned()).chain(handoff.affected.iter().cloned()).collect();
        let mut signals = crate::guidance::Signals::of_work(crate::guidance::Role::Implementer, &self.ctx, &self.ctx.library(), &model.id, &task, &names, self.workflow.brief.as_ref().and_then(|b| b.priority.as_deref()));
        signals.tools = Some(self.tool_names(crate::guidance::Role::Implementer));
        signals.window = model.context_window;
        signals.working = self.budget().share;
        signals.reserve = model.max_output as u64;
        if matches!(handoff.kind, crate::workflow::Kind::Repair { .. }) {
            signals.tasks.insert("repair".into());
        }
        // piton: KnowledgeTree.roles
        // The handoff selects from its specification. The specification wins
        // where they disagree.
        let known: std::collections::BTreeSet<String> = names.iter().cloned().collect();
        self.choose_work(&signals, &task, known, events).await;
        signals.discovery = self.work_discovery();
        // piton: ContextInspector.summary
        self.inspector.lock().unwrap().selection("implementer", &self.ctx.library().select(&signals));
        let system = {
            let assembly = crate::prompt::assemble(&self.config, &self.ctx, &name, &model, crate::guidance::Role::Implementer, Some(signals), self.workflow.brief.as_ref());
            self.event("guidance", json!({"role": "implementer", "selected": assembly.selection.selected.iter().map(|s| json!({"name": s.name, "reason": s.reason, "tokens": s.tokens})).collect::<Vec<_>>(), "fingerprint": piton_source::revision(assembly.text().as_bytes())}));
            let text = assembly.text();
            self.assemblies.insert("implementer".into(), assembly);
            text
        };
        self.workflow.active = Some(crate::workflow::Active {
            handoff,
            progress,
            conversation,
            recall,
            held,
            call,
            system,
            originals: BTreeMap::new(),
            review: None,
            rounds: Vec::new(),
            correcting: false,
            last_message: String::new(),
            review_note: None,
        });
        let mut content = vec![Block::Text {
            text: format!("[Session note: the permission mode is {}. {}]", self.policy.mode.as_str(), mode_text(self.policy.mode, false)),
        }];
        if let Some(facts) = crate::card::session_facts(&self.ctx.root).filter(|_| self.config.harness.session_context) {
            content.push(Block::Text { text: format!("[Session note: {facts}.]") });
        }
        if let Some(saved) = saved {
            self.event("operations_restored", json!(saved));
            content.push(Block::Text { text: format!("[Session note: {}]", saved.trim_end()) });
        }
        content.push(Block::Text { text: task });
        content.extend(self.work_items());
        // piton: ImplementationLifecycle.completionBoundary
        let ended = self.workflow.ended_by_user();
        if ended {
            let next = self.ctx.library().recovery("work-ended", None).map(|(_, next)| format!(" {next}")).unwrap_or_default();
            content.push(Block::Text { text: format!("[Harness: the user ended the work. This step only reports on the task above; edits, commands and repairs are over.{next}]") });
        }
        let message = Message { role: Role::User, content };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        if ended {
            self.enter_reporting("the user ended the work");
        }
        self.show(if ended { crate::workflow::REPORTING } else { crate::workflow::Context::Implementation.label() }, events);
    }

    /// Ends the implementation context. The harness gives the status from
    /// the facts, and the specification context gets the report as the
    /// result of its handoff call.
    pub(super) async fn end_implementation(&mut self, stopped: Option<String>, message: String, events: &UnboundedSender<AgentEvent>) {
        use crate::workflow::Status;
        self.reconcile().await;
        let Some(active) = self.workflow.active.take() else { return };
        let crate::workflow::Active { handoff, progress, conversation, recall, mut held, call, rounds, review_note, originals, .. } = active;
        // piton: ImplementationLifecycle.accounting
        // The evidence is checked again on the final files.
        let files = self.delivered_files(&progress);
        let crate::accounting::Settled { closed, mut open, grounds, .. } = self.settle_work(&handoff, &progress, &originals, &files);
        let mut status = match stopped {
            Some(why) => Status::Stopped(why),
            None => progress.status(&closed, &open),
        };
        // Background processes without a sandbox end with the context.
        if self.confinement().is_none() {
            for process in self.ctx.processes.list().iter().filter(|p| p.id > progress.processes_before) {
                self.ctx.processes.stop(process.id);
            }
        }
        // piton: ExecutionReliability.processes
        // Processes that commands left in the background end with it too.
        self.ctx.processes.stop_strays();
        // piton: IndependentReview.completion
        let unresolved: Vec<crate::review::Finding> = match rounds.last() {
            Some(round) if round.verdict == crate::review::Verdict::Findings => round.actionable().into_iter().cloned().collect(),
            _ => Vec::new(),
        };
        // piton: ImplementationLifecycle.acknowledgement
        let all = handoff.keys();
        let mut acknowledged = Vec::new();
        let mut remaining = 0;
        let mut open_here = all.len();
        match self.work_state().await {
            Ok(Some(WorkState { mut ledger, current, health })) => {
                if status.closes() {
                    match ledger.acknowledge(&closed, &handoff.snapshot, &current, &health) {
                        Ok(done) => acknowledged = done,
                        Err(error) => status = Status::Open(format!("the implementation state was not saved: {error}")),
                    }
                }
                let (outcome, why) = attempt_outcome(&status, &progress);
                let ended = matches!(status, Status::Completed | Status::Unchecked | Status::Partial | Status::Open(_));
                let reasoned = ended || matches!(status, Status::Failed);
                for key in all.iter().filter(|k| !acknowledged.contains(k)) {
                    // The reason of the declaration says more than the end of
                    // a handoff that ran to its end.
                    let own = open.iter().find(|(k, _)| k == key).map(|(_, why)| why.clone());
                    let reason = own.filter(|_| reasoned).unwrap_or_else(|| if status.closes() { "its specification changed during the work".into() } else { why.clone() });
                    let outcome = if ended { crate::ledger::Outcome::Partial } else { outcome };
                    ledger.attempt(std::slice::from_ref(key), outcome, &reason.chars().take(200).collect::<String>());
                }
                ledger.attempt(&acknowledged, crate::ledger::Outcome::Implemented, &why);
                if let Err(error) = ledger.save() {
                    self.turn.notes.push(format!("[Harness: the implementation ledger was not saved: {error}]"));
                }
                // piton: ImplementationLifecycle.reporting
                // The count of this attempt and the count that stays are apart.
                let left = ledger.obligations(&current);
                open_here = left.iter().filter(|o| all.contains(&o.key)).count();
                remaining = left.len() - open_here;
                // piton: ContextRenewal.memory
                // Work that is done leaves the saved state; the commands that
                // worked stay for the next work.
                if acknowledged.len() == all.len() && !all.is_empty() {
                    let operations = &mut self.memory.operations;
                    operations.objective.clear();
                    operations.open.clear();
                    operations.failures.clear();
                    operations.patterns.clear();
                    operations.declarations.clear();
                    self.save_memory();
                }
                self.event("ledger", json!({"acknowledged": acknowledged, "outcome": outcome.label(), "reason": why, "acknowledged_count": acknowledged.len(), "outstanding": open_here + remaining, "outstanding_of_work": open_here, "outstanding_other": remaining}));
            }
            Ok(None) => {}
            Err(error) => {
                status = Status::Open(error.clone());
                self.turn.notes.push(format!("[Harness: {error}]"));
            }
        }
        open.retain(|(k, _)| !acknowledged.contains(k));
        let checks = progress.settlement.results();
        let tally = progress.settlement.tally();
        let skipped = self.workflow.brief.as_ref().is_some_and(|b| b.verification == crate::brief::Verification::Skip);
        // piton: ImplementationLifecycle.reporting
        let text = crate::workflow::status_text(&status, &crate::workflow::Told { acknowledged: &acknowledged, settlement: &progress.settlement, skipped, open: open_here, remaining });
        let claims = progress.accounting.lines(&acknowledged, &grounds);
        let mut report = report_text(&text, &status, &files, &progress.settlement, &claims, &open, &message, skipped, &rounds, review_note.as_deref());
        // piton: ExecutionReliability.checks
        let mut unsettled: Vec<String> = progress.retries().iter().map(|c| format!("- {}\n", progress.settlement.describe(c))).collect();
        unsettled.extend(progress.unmet().iter().map(|c| format!("- `{}` ({}): the project requires it, and it did not pass on the final files\n", c.command, c.kind.as_str())));
        if !unsettled.is_empty() {
            report.push_str(&format!("\nOutstanding checks:\n{}", unsettled.concat()));
        }
        report.push_str(&format!("\nDeclarations: {} acknowledged in this attempt, {open_here} of this work outstanding, {remaining} others outstanding.\n", acknowledged.len()));
        if let Some(stop) = &progress.monitor.stop_report {
            report.push_str(&format!("\n{stop}\n"));
        }

        // The conversation with the user comes back.
        let implementation = std::mem::replace(&mut self.conversation, conversation);
        self.conversation.continue_ids(&implementation);
        for file in &implementation.changed_files {
            if !self.conversation.changed_files.contains(file) {
                self.conversation.changed_files.push(file.clone());
            }
        }
        *self.ctx.recall.lock().unwrap() = recall;
        self.ctx.seen.lock().unwrap().clear();
        self.ctx.web_seen.lock().unwrap().clear();
        self.ctx.partial.lock().unwrap().clear();
        *self.ctx.confine.lock().unwrap() = None;
        let failed = matches!(status, Status::Failed | Status::Invalidated(_) | Status::Stopped(_));
        let rid = self.conversation.results.get(&call).map(|info| info.rid.clone()).unwrap_or_default();
        for block in held.iter_mut() {
            if let Block::ToolResult { id, content, is_error } = block {
                if *id == call {
                    *content = format!("[{rid}] {report}");
                    *is_error = failed;
                }
            }
        }
        if let Some(info) = self.conversation.results.get_mut(&call) {
            info.full = report.clone();
            info.is_error = failed;
        }
        if !held.is_empty() {
            let message = Message { role: Role::User, content: held };
            self.conversation.push(message.clone());
            self.save(Entry::Message { message });
        }
        // piton: ExecutionRecord.end
        let totals = self.ledger.of_handoff(self.workflow.handoffs);
        // piton: ExecutionRecord.end
        let counts = &progress.monitor.counts;
        let elapsed_ms = progress.started.map(|s| s.elapsed().as_millis() as u64).unwrap_or(0);
        let totals = json!({
            "requests": totals.requests,
            "calls": progress.step,
            "reads": counts.reads,
            "searches": counts.searches,
            "outside": counts.outside,
            "edits": counts.edits,
            "builds": tally.builds,
            "tests": tally.tests,
            "repeated": counts.repeated,
            "patterns": counts.patterns,
            "interventions": counts.interventions,
            "renewals": progress.metrics.renewals,
            "monitor_renewals": counts.renewals,
            "elapsed_ms": elapsed_ms,
            "model_ms": totals.elapsed_ms,
            "tool_ms": counts.tool_ms,
            // Measured intervals: the wall time of the tool batches without
            // overlap, the wait for permission, and the times since the
            // start of the handoff.
            "tool_wall_ms": progress.metrics.tool_wall_ms,
            "permission_wait_ms": progress.metrics.permission_wait_ms,
            "first_build_ms": progress.metrics.first_build_ms,
            "first_launch_ms": progress.metrics.first_launch_ms,
            "first_check_ms": progress.metrics.first_check_ms,
            "first_live_process_ms": progress.metrics.first_live_ms,
            "first_capture_ms": progress.metrics.first_capture_ms,
            "last_change_ms": progress.metrics.last_change_ms,
            "version": crate::version(),
            // Exact counts.
            "repeated_result_bytes": counts.repeated_bytes,
            "guidance_deliveries": progress.metrics.guidance_deliveries,
            "guidance_held": progress.metrics.guidance_held,
            "redundant_after_renewal": counts.redundant_after_renewal,
            "input_uncached": totals.input,
            "input_cached": totals.cache_read,
            "cache_write": totals.cache_write,
            "output": totals.output,
            "reasoning": totals.reasoning,
            "cost": totals.known_cost,
            "unknown_cost": totals.unknown_cost,
        });
        self.event("implementation_end", json!({"status": status.label(), "text": text, "files": files, "checks": checks, "tally": tally, "acknowledged": acknowledged, "open": open, "claims": claims, "grounds": grounds, "totals": totals}));
        let mut line = format!("implementation {text}");
        if !files.is_empty() {
            line.push_str(&format!(" · {} file{} changed", files.len(), if files.len() == 1 { "" } else { "s" }));
        }
        if tally.passed + tally.failed > 0 {
            line.push_str(&format!(" · checks: {} passed, {} failed", tally.passed, tally.failed));
        }
        let _ = events.send(AgentEvent::Workflow(line));
        let _ = events.send(AgentEvent::HandoffDone(HandoffResult {
            status: text.clone(),
            completed: !acknowledged.is_empty(),
            failed: matches!(status, crate::workflow::Status::Failed | crate::workflow::Status::Invalidated(_) | crate::workflow::Status::Stopped(_)),
            files: files.clone(),
            checks,
            tally,
        }));
        self.workflow.earlier_files.extend(files.iter().cloned());
        // Work that ended early stays outstanding for a later handoff.
        let early = !status.closes();
        if !early {
            self.workflow.origin = Some(handoff.snapshot.clone());
        }
        let outcome = crate::workflow::Outcome { status, files, text, message, reviews: rounds, unresolved };
        // piton: ContextRenewal.roles
        // A renewal of the author gives the outcomes of the session back.
        self.memory.add_outcome(&format!("{}: {}{}", handoff.summary, outcome.text, if outcome.files.is_empty() { String::new() } else { format!(" ({})", outcome.files.join(", ")) }));
        // piton: ImplementationLifecycle.scope
        // Work that ended early keeps the next step of the implementer.
        if !early {
            self.memory.clear_next("implementer");
        }
        self.save_memory();
        self.workflow.outcomes.push((handoff, outcome));
        self.show(crate::workflow::Context::Specification.label(), events);
    }

    /// The status label of the implementer.
    pub(super) fn work_label(&self) -> &'static str {
        match &self.workflow.active {
            Some(a) if a.review.is_some() => crate::workflow::Context::Review.label(),
            Some(a) if a.correcting => crate::workflow::CORRECTING,
            Some(a) if a.progress.reporting => crate::workflow::REPORTING,
            _ => crate::workflow::Context::Implementation.label(),
        }
    }

    /// The implementer finished. The harness decides whether a review
    /// follows; else the work goes back to the author.
    // piton: IndependentReview.flow
    pub(super) async fn implementer_done(&mut self, message: String, events: &UnboundedSender<AgentEvent>) {
        self.reconcile().await;
        let Some(active) = self.workflow.active.as_mut() else { return };
        active.last_message = message.clone();
        let correcting = active.correcting;
        let declarations: Vec<String> = active.handoff.changed.iter().map(|(k, _)| k.rsplit('#').next().unwrap_or(k).to_string()).collect();
        let originals = active.originals.clone();
        let root = self.ctx.root.clone();
        let files = self.workflow.active.as_ref().map(|a| self.delivered_files(&a.progress)).unwrap_or_default();
        // piton: ExecutionReliability.checks
        // An open check gets one request for the smallest check that can
        // settle it. The harness runs nothing itself.
        let ask = self.workflow.active.as_ref().filter(|a| self.spec_first() && !self.workflow.reporting() && !a.progress.settle_asked && a.progress.returned.is_none() && a.progress.invalidated.is_none()).map(|a| {
            let retries = a.progress.retries();
            let unmet = a.progress.unmet();
            let mut lines: Vec<String> = retries.iter().map(|c| format!("- {}", a.progress.settlement.describe(c))).collect();
            lines.extend(unmet.iter().map(|c| format!("- `{}` ({}): the project requires it, and it did not pass on the current files", c.command, c.kind.as_str())));
            let mut commands: Vec<String> = retries.iter().map(|c| format!("`{}`", c.command)).collect();
            commands.extend(unmet.iter().map(|c| format!("`{}`", c.command)));
            commands.dedup();
            (lines.join("\n"), commands.join(", then "))
        });
        let may_run = self.workflow.brief.as_ref().is_none_or(|b| b.execution != crate::brief::Execution::None);
        if let Some((lines, commands)) = ask.filter(|(lines, _)| !lines.is_empty() && may_run) {
            if let Some(active) = self.workflow.active.as_mut() {
                active.progress.settle_asked = true;
            }
            let mut text = format!("[Harness: the work is not settled. Open checks:\n{lines}\nRun on the current files: {commands}.");
            if let Some((_, next)) = self.ctx.library().recovery("unsettled-check", None) {
                text.push_str(&format!(" {next}"));
            }
            text.push(']');
            self.event("recovery", json!({"event": "unsettled-check", "role": "implementer", "open": lines}));
            let message = Message { role: Role::User, content: vec![Block::Text { text }] };
            self.conversation.push(message.clone());
            self.save(Entry::Message { message });
            return;
        }
        // piton: Chat.specificationFirst.completion
        // Work without an accounting, or with a claim whose connection is
        // missing, gets one request for it in the same conversation. A final
        // message closes nothing.
        // piton: ImplementationLifecycle.accounting
        let mut missing = self.workflow.active.as_ref().filter(|a| self.spec_first() && !a.progress.nudged && a.progress.returned.is_none() && a.progress.invalidated.is_none()).map(|a| a.progress.accounting.missing(&a.handoff)).unwrap_or_default();
        let weak: Vec<(String, String)> = self
            .workflow
            .active
            .as_ref()
            .filter(|a| self.spec_first() && !a.progress.nudged && a.progress.returned.is_none() && a.progress.invalidated.is_none())
            .map(|a| {
                let settled = self.settle_work(&a.handoff, &a.progress, &a.originals, &files);
                settled.open.into_iter().filter(|(k, _)| settled.unconnected.contains(k)).collect()
            })
            .unwrap_or_default();
        if !missing.is_empty() || !weak.is_empty() {
            if let Some(active) = self.workflow.active.as_mut() {
                active.progress.nudged = true;
            }
            let changed = if files.is_empty() { "no implementation file changed in this context".to_string() } else { format!("changed files: {}", files.iter().take(12).cloned().collect::<Vec<_>>().join(", ")) };
            let mut text = if missing.is_empty() { format!("[Harness: {} has claims without a connection to the code ({changed}), so they stay outstanding.", crate::accounting::TOOL) } else { format!("[Harness: {} has no accounting of {} ({changed}), so nothing records it as done.", crate::accounting::TOOL, crate::accounting::names(&missing)) };
            for (_, why) in weak.iter().take(12) {
                text.push_str(&format!("\n- {why}"));
            }
            if weak.len() > 12 {
                text.push_str(&format!("\n- and {} more: {}", weak.len() - 12, crate::accounting::names(&weak[12..].iter().map(|(k, _)| k.clone()).collect::<Vec<_>>())));
            }
            missing.extend(weak.into_iter().map(|(k, _)| k));
            // piton: ImplementationLifecycle.completionBoundary
            self.enter_reporting("the final accounting");
            if let Some((_, next)) = self.ctx.library().recovery("missing-accounting", None) {
                text.push_str(&format!(" {next}"));
            }
            text.push(']');
            self.event("recovery", json!({"event": "missing-accounting", "role": "implementer", "missing": missing}));
            let message = Message { role: Role::User, content: vec![Block::Text { text }] };
            self.conversation.push(message.clone());
            self.save(Entry::Message { message });
            return;
        }
        if !self.spec_first() || files.is_empty() || self.workflow.ended_by_user() {
            return self.end_implementation(None, message, events).await;
        }
        let (mode, source) = self.review_mode();
        if !correcting {
            // `/review next` applies to one handoff.
            self.workflow.review_next = None;
        }
        let requested = source != "the default" && !source.starts_with("profile") && mode != crate::review::Mode::Off;
        let (review, reason) = if correcting {
            (true, "a check of the corrections".to_string())
        } else {
            let lines = {
                let root = root.clone();
                let files = files.clone();
                tokio::task::spawn_blocking(move || crate::review::changes(&root, &files, &originals, usize::MAX).1).await.unwrap_or(0)
            };
            let scope = crate::review::Scope { files: files.clone(), lines, declarations };
            crate::review::decide(mode, requested, &scope)
        };
        // piton: ExecutionBrief.enforcement
        let (review, reason) = if review && self.workflow.brief.as_ref().is_some_and(|b| b.no_paid_review) {
            let (_, model) = self.role_model(crate::guidance::Role::Reviewer);
            let free = model.pricing.as_ref().is_some_and(|p| p.input == 0.0 && p.output == 0.0);
            if free {
                (true, reason)
            } else {
                (false, "the brief asks for no paid review, and the reviewer model has a price or an unknown price".to_string())
            }
        } else {
            (review, reason)
        };
        if !review {
            let _ = events.send(AgentEvent::Workflow(format!("no independent review: {reason}")));
            if let Some(active) = self.workflow.active.as_mut() {
                active.review_note = Some(reason);
            }
            return self.end_implementation(None, message, events).await;
        }
        self.start_review(mode, reason, files, events).await;
    }
}

/// The report of one handoff for the specification context. The harness
/// writes it from facts.
#[allow(clippy::too_many_arguments)]
pub(super) fn report_text(
    line: &str,
    status: &crate::workflow::Status,
    files: &[String],
    settlement: &crate::checks::Settlement,
    claims: &[String],
    open: &[(String, String)],
    message: &str,
    skipped: bool,
    rounds: &[crate::review::Round],
    review_note: Option<&str>,
) -> String {
    let mut text = format!("Implementation report of the harness\nStatus: {line}\n");
    text.push_str(&format!("Files changed: {}\n", if files.is_empty() { "none".into() } else { files.join(", ") }));
    // piton: ImplementationLifecycle.reporting
    if !claims.is_empty() {
        text.push_str("Claimed by the implementer and recorded (the harness found the connection of each reference, and nobody assessed the behaviour):\n");
        text.extend(claims.iter().map(|c| format!("- {c}\n")));
    }
    if !open.is_empty() {
        text.push_str("Not recorded:\n");
        text.extend(open.iter().take(30).map(|(k, why)| format!("- {}: {why}\n", crate::ledger::short(k))));
        if open.len() > 30 {
            text.push_str(&format!("- and {} more\n", open.len() - 30));
        }
    }
    let ran: Vec<&crate::checks::Check> = settlement.checks.iter().filter(|c| matches!(c.outcome, crate::checks::Outcome::Passed | crate::checks::Outcome::Failed)).collect();
    if ran.is_empty() {
        text.push_str("Checks that the harness saw: none ran\n");
    } else {
        text.push_str("Checks that the harness saw:\n");
        for check in &ran {
            let age = if check.revision == settlement.revision { "on the final files" } else { "before the last change" };
            text.push_str(&format!("- `{}`: {}, {age}\n", check.command, if check.outcome == crate::checks::Outcome::Passed { "passed" } else { "failed" }));
        }
    }
    for check in settlement.not_run() {
        text.push_str(&format!("- {}\n", settlement.describe(check)));
    }
    text.push_str("Behaviour: nobody verified it apart from these checks and the review below, if any\n");
    if skipped {
        text.push_str("Verification: skipped by request of the user (execution brief)\n");
    }
    if let crate::workflow::Status::Returned(problem) = status {
        text.push_str(&format!("The implementer gave the work back. {problem}\n"));
    }
    // piton: IndependentReview.completion
    if rounds.is_empty() {
        if let Some(note) = review_note {
            text.push_str(&format!("Independent review: none ({note})\n"));
        }
    }
    for round in rounds {
        let verdict = match &round.verdict {
            crate::review::Verdict::Clean => "no actionable finding".to_string(),
            crate::review::Verdict::Findings => format!("{} actionable finding(s)", round.actionable().len()),
            crate::review::Verdict::Incomplete(why) => format!("incomplete: {why}"),
        };
        text.push_str(&format!("Independent review round {} ({}): {verdict}\n", round.number, round.reason));
        if !round.summary.is_empty() {
            text.push_str(&format!("  Reviewer summary: {}\n", round.summary));
        }
    }
    if let Some(last) = rounds.last() {
        if last.verdict == crate::review::Verdict::Findings {
            text.push_str("Unresolved review findings:\n");
            for finding in last.actionable() {
                text.push_str(&format!("- {}\n", finding.text().replace('\n', "\n  ")));
            }
            if !last.repeated.is_empty() {
                text.push_str(&format!("Blockers (the same finding after a correction): {}\n", last.repeated.iter().map(|f| format!("{} ({})", f.id, f.explanation)).collect::<Vec<_>>().join("; ")));
            }
        }
        // piton: IndependentReview.findings
        // Confirmed findings, unsupported claims and blocked verification
        // stay apart.
        use crate::review::Standing;
        let of = |standing: Standing| last.findings.iter().filter(move |f| f.standing() == standing).map(|f| f.explanation.clone()).collect::<Vec<_>>();
        let unsupported = of(Standing::Unsupported);
        if !unsupported.is_empty() {
            text.push_str(&format!("Unsupported review claims (no triggering condition or evidence; not sent to the implementer): {}\n", unsupported.join("; ")));
        }
        let blocked = of(Standing::Blocked);
        if !blocked.is_empty() {
            text.push_str(&format!("Verification that the reviewer could not run (not a defect, not verified): {}\n", blocked.join("; ")));
        }
        let minor: Vec<&crate::review::Finding> = last.findings.iter().filter(|f| f.standing() == Standing::Advisory).collect();
        if !minor.is_empty() {
            text.push_str(&format!("Minor review notes (not required): {}\n", minor.iter().map(|f| f.explanation.clone()).collect::<Vec<_>>().join("; ")));
        }
    }
    if !message.trim().is_empty() {
        text.push_str(&format!("The last message of the implementer (its claims, not facts):\n{}\n", message.trim()));
    }
    text
}

/// The file extensions of an image capture.
pub(super) const IMAGE_EXTENSIONS: &[&str] = &[".png", ".jpg", ".jpeg", ".ppm", ".bmp", ".webp"];

pub(super) fn is_image(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    IMAGE_EXTENSIONS.iter().any(|e| lower.ends_with(e))
}

/// The image paths that a command names.
pub(super) fn image_paths(command: &str) -> Vec<String> {
    let mut paths: Vec<String> = command
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '>' | '<' | '"' | '\'' | '='))
        .filter(|w| is_image(w))
        .map(str::to_string)
        .collect();
    paths.dedup();
    paths
}

/// The time of the last change of a file, relative to the project root.
pub(super) fn modified(root: &std::path::Path, path: &str) -> Option<std::time::SystemTime> {
    let path = std::path::Path::new(path);
    let path = if path.is_absolute() { path.to_path_buf() } else { root.join(path) };
    std::fs::metadata(path).ok()?.modified().ok()
}
