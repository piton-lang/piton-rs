//! The dispatch of the tool calls of one response, and the handling of
//! repeated failures.

use super::*;

/// The repeated failures of the session and the drafts of refused writes.
#[derive(Default)]
pub struct Reliability {
    /// Failed calls by their normalized key: the count and the first line
    /// of the last failure.
    pub(super) failures: BTreeMap<String, (usize, String)>,
    /// Calls that did not run because they repeated a failure, in the
    /// context that runs.
    pub(super) blocked: usize,
    /// The number of successful changes of files in the session. A change
    /// makes earlier failures new.
    pub(super) generation: usize,
    /// The drafts of refused file writes of the session.
    pub drafts: crate::drafts::Drafts,
}

impl Reliability {
    /// The key of a call for loop handling: the tool, the input and the
    /// generation of the files. Times and ids are not part of it.
    fn call_key(&self, name: &str, input: &Value) -> String {
        format!("{} {name} {input}", self.generation)
    }

    /// The count and the diagnostic of a call that failed twice with the
    /// same input and diagnostic. The call counts as blocked.
    fn blocks(&mut self, name: &str, input: &Value) -> Option<(usize, String)> {
        let (count, diagnostic) = self.failures.get(&self.call_key(name, input))?.clone();
        if count < 2 {
            return None;
        }
        self.blocked += 1;
        Some((count, diagnostic))
    }

    /// Records the result of a call. Returns the diagnostic at the second
    /// failure with the same result.
    fn record(&mut self, name: &str, input: &Value, output: &ToolOutput) -> Option<String> {
        if !output.changes.is_empty() && !output.is_error {
            self.generation += 1;
        }
        let key = self.call_key(name, input);
        if output.content.starts_with(crate::workflow::REFUSAL) || output.summary.ends_with("not run") || output.summary.ends_with("refused") {
            return None;
        }
        if !output.is_error {
            self.failures.remove(&key);
            return None;
        }
        let diagnostic = diagnostic(&output.content);
        let entry = self.failures.entry(key).or_insert((0, String::new()));
        if entry.1 != diagnostic {
            // A new error is a new failure.
            *entry = (0, diagnostic.clone());
        }
        entry.0 += 1;
        (entry.0 == 2).then_some(diagnostic)
    }

    /// A new user message starts new loop counts.
    pub(super) fn new_turn(&mut self) {
        self.blocked = 0;
    }
}

/// The stable diagnostic of a failed result: its first line without
/// result ids and escape sequences.
pub(super) fn diagnostic(content: &str) -> String {
    let line = content.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.trim_start();
    let line = if line.starts_with("[r") { line.split_once("] ").map(|(_, r)| r).unwrap_or(line) } else { line };
    line.chars().filter(|c| !c.is_control()).take(200).collect()
}

impl Agent {
    /// Runs the tool calls of one response. Returns false on a cancel.
    pub(super) async fn dispatch(&mut self, calls: Vec<(String, String, Value)>, cancel: &Cancel, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> bool {
        // The checks of a call run just before the call, one question at a
        // time. Thus a check sees the effect of the calls before it, such as
        // a change of the specification.
        let mut planned: Vec<(String, String, Value, Result<(), ToolOutput>)> = Vec::new();
        // The drafts that each edit names, by call id.
        let mut drafted: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        let mut results: Vec<(String, String, ToolOutput, u64)> = Vec::new();
        let mut index = 0;
        while index < calls.len() {
            if cancel.is_cancelled() {
                break;
            }
            // piton: ChatLimits.loop
            // A run of read-only calls goes in parallel.
            let group: Vec<usize> = {
                let workflow = [crate::workflow::TRANSITION, crate::workflow::REPAIR, crate::workflow::RETURN, crate::accounting::TOOL, crate::brief::TOOL, crate::review::TOOL, crate::memory::TOOL, crate::import::UPDATE, crate::import::ADOPT];
                let parallel = |name: &str| !workflow.contains(&name) && self.registry.get(name).is_some_and(|tool| tool.read_only());
                let mut group = vec![index];
                if parallel(&calls[index].1) {
                    while group.len() < crate::limits::LOOP_PARALLEL_READS && index + group.len() < calls.len() && parallel(&calls[index + group.len()].1) {
                        group.push(index + group.len());
                    }
                }
                group
            };
            for i in &group {
                let (id, name, mut input) = calls[*i].clone();
                // piton: Chat.specificationFirst
                // The harness does the workflow calls itself. Their result is
                // ready before the run, as a refusal is.
                use crate::workflow::{Context, REPAIR, RETURN, TRANSITION};
                let context = self.workflow.context();
                let check = if let Some(refused) = self.beyond_report(&name) {
                    Err(refused)
                } else if self.spec.blank && name.starts_with("piton_") {
                    // piton: Chat.specificationFirst.mandatory
                    // Nothing is there to read, and that is not an error.
                    Err(ToolOutput::ok(name.clone(), "This project has no Piton specification yet, so there is nothing to read or to correct."))
                } else if self.spec_first() && context == Context::Specification && (name == TRANSITION || name == REPAIR) {
                    Err(self.handoff(&id, &name, &input, approver, events).await)
                } else if self.spec_first() && context == Context::Implementation && name == RETURN {
                    Err(self.give_back(&input))
                } else if self.spec_first() && context == Context::Implementation && name == crate::accounting::TOOL {
                    Err(self.account(&input))
                } else if self.spec_first() && context == Context::Specification && name == "piton_outstanding" && input.get("targets").is_none_or(|t| t.as_array().is_some_and(|a| a.is_empty())) {
                    Err(self.list_obligations().await)
                } else if self.spec_first() && context == Context::Specification && name == crate::brief::TOOL {
                    Err(self.set_brief_from(&input))
                } else if self.spec_first() && context == Context::Review && name == crate::review::TOOL {
                    Err(self.submit_review(&input))
                } else if self.spec_first() && context == Context::Specification && name == crate::import::UPDATE {
                    Err(self.import_update(&input, events).await)
                } else if self.spec_first() && context == Context::Specification && name == crate::import::ADOPT {
                    Err(self.import_adopt(&input).await)
                } else if name == crate::memory::TOOL {
                    Err(self.take_note(&input))
                } else if name == "edit" {
                    // piton: ExecutionReliability.drafts
                    // An edit that names a draft gets its content before
                    // each check, so the checks see what it writes.
                    match self.reliability.drafts.expand(&input) {
                        Err(why) => Err(ToolOutput::error("edit refused", why)),
                        Ok(expanded) => {
                            if let Some((full, ids)) = expanded {
                                input = full;
                                drafted.insert(id.clone(), ids);
                            }
                            self.check(&name, &input, approver, events).await
                        }
                    }
                } else {
                    self.check(&name, &input, approver, events).await
                };
                // piton: ImplementationLifecycle.completionBoundary
                // The user can end the work while a question waits.
                let check = match check {
                    Ok(()) => self.beyond_report(&name).map_or(Ok(()), Err),
                    refused => refused,
                };
                planned.push((id, name, input, check));
            }
            // piton: ExecutionReliability.checks
            // A change by an editor or a background process comes before
            // this command, so its result counts for the changed files.
            if self.spec_first() && !self.workflow.reviewing() && planned[group[0]].1 == "run" {
                self.reconcile().await;
            }
            if self.spec_first() {
                // The status line shows a check while it runs.
                for i in &group {
                    let (_, name, input, check) = &planned[*i];
                    if check.is_ok() && self.workflow.implementing() {
                        let checking = name == "run" && crate::tools::arg(input, "command").is_some_and(|c| crate::checks::is_check_in(c, &self.ctx.checks));
                        let label = if checking { crate::workflow::VERIFICATION } else { self.work_label() };
                        self.show(label, events);
                    }
                }
                // Commands of the implementation cannot change the
                // specification.
                let confinement = if self.workflow.reviewing() {
                    self.review_confinement()
                } else if self.workflow.implementing() {
                    self.confinement()
                } else {
                    None
                };
                *self.ctx.confine.lock().unwrap() = confinement;
            } else {
                *self.ctx.confine.lock().unwrap() = None;
            }
            // piton: Chat.permissions
            if std::mem::take(&mut self.approval.auto_confine) {
                let base = self.ctx.confine.lock().unwrap().take();
                *self.ctx.confine.lock().unwrap() = crate::tools::shell::Confinement::auto(&self.ctx.root, base);
            }
            *self.ctx.role.lock().unwrap() = self.current_role();
            let futures = group.iter().map(|i| {
                let (id, name, input, check) = &planned[*i];
                let _ = events.send(AgentEvent::ToolRunning { id: id.clone(), name: name.clone(), input: input.clone() });
                let tool = self.registry.get(name);
                let ctx = self.ctx.clone();
                let events = events.clone();
                async move {
                    let started = Instant::now();
                    let output = match (check, tool) {
                        (Err(refused), _) => refused.clone(),
                        (Ok(()), None) => ToolOutput::error(name.clone(), format!("there is no tool `{name}`")),
                        (Ok(()), Some(tool)) if tool.read_only() => tool.run(&ctx, input, cancel).await,
                        (Ok(()), Some(tool)) => {
                            // Only one call that is not read-only runs at a
                            // time. Thus it owns the progress channel.
                            let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<String>();
                            *ctx.progress.lock().unwrap() = Some(sender);
                            let forward = {
                                let events = events.clone();
                                tokio::spawn(async move {
                                    while let Some(line) = receiver.recv().await {
                                        let _ = events.send(AgentEvent::CommandLine(line));
                                    }
                                })
                            };
                            let output = tool.run(&ctx, input, cancel).await;
                            *ctx.progress.lock().unwrap() = None;
                            let _ = forward.await;
                            output
                        }
                    };
                    (id.clone(), name.clone(), output, started.elapsed().as_millis() as u64)
                }
            });
            let batch = std::time::Instant::now();
            let outputs = futures::future::join_all(futures).await;
            // piton: ExecutionRecord.end
            // The wall time of the batch counts once, whatever its calls
            // overlap.
            if let Some(active) = self.workflow.active.as_mut() {
                active.progress.metrics.tool_wall_ms += batch.elapsed().as_millis() as u64;
            }
            // piton: ExecutionReliability.drafts
            // A draft that an edit applied leaves.
            let applied: Vec<String> = outputs.iter().filter(|(id, name, output, _)| name == "edit" && !output.is_error && drafted.contains_key(id)).flat_map(|(id, ..)| drafted[id].clone()).collect();
            if !applied.is_empty() {
                self.reliability.drafts.applied(&applied);
                self.save_drafts();
            }
            results.extend(outputs);
            index += group.len();
        }
        let cancelled = cancel.is_cancelled();
        let mut content = Vec::new();
        // piton: InstructionLibrary.placement
        // The activity of this step, from its events: the files that the
        // agent opens or edits, the landmarks of what it read, the
        // diagnostics of failed commands and the changed files.
        let mut activity = String::new();
        let mut landmarks = String::new();
        for (index, (id, name, output, elapsed)) in results.iter().enumerate() {
            if name == "run" && output.is_error {
                for line in output.content.lines().filter(|l| { let l = l.trim_start(); l.starts_with("error") || l.starts_with("warning") || l.contains("panicked") }).take(12) {
                    activity.push_str(line);
                    activity.push('\n');
                }
            }
            for change in &output.changes {
                activity.push_str(&change.path.replace(['/', '_', '.', '-'], " "));
                activity.push('\n');
            }
            if !name.starts_with("guidance_") {
                let input = &planned[index].2;
                let mut opened: Vec<&str> = input.get("path").and_then(|p| p.as_str()).into_iter().collect();
                let mut written = String::new();
                for change in input.get("changes").and_then(|c| c.as_array()).into_iter().flatten() {
                    opened.extend(change.get("path").and_then(|p| p.as_str()));
                    for key in ["content", "new", "text"] {
                        if let Some(text) = change.get(key).and_then(|t| t.as_str()) {
                            written.push_str(text);
                            written.push('\n');
                        }
                    }
                }
                for path in &opened {
                    activity.push_str(&path.replace(['/', '_', '.', '-'], " "));
                    activity.push('\n');
                }
                if !opened.is_empty() {
                    for line in output.content.lines().chain(written.lines()).filter(|l| l.contains("piton:")).take(8) {
                        landmarks.push_str(line);
                        landmarks.push('\n');
                    }
                }
            }
            let input = &planned[index].2;
            // piton: InstructionLibrary.tools
            // Tool output cannot speak as the harness.
            let shown = if planned[index].3.is_ok() { neutralize(&output.content) } else { output.content.clone() };
            // piton: ContextRenewal.growth
            // A read of a range that the context holds at the same revision
            // gives a reference to that result.
            let held = if name == "read" && !output.is_error { self.conversation.holding("read", &output.summary, &output.observed) } else { None };
            let shown = match &held {
                Some(rid) => format!("Unchanged: {} shows the same text at the same revision, and the context above still holds it.", rid),
                None => shown,
            };
            // piton: ProgressAwareness.observation
            // A search whose result the context holds already gives a
            // reference to it, not the same text again.
            const SEARCHES: &[&str] = &["search", "list", "outline", "find_symbol", "docs", "piton_query", "piton_context", "piton_search", "piton_relations"];
            let same = (held.is_none() && !output.is_error && shown.len() > 200 && SEARCHES.contains(&name.as_str())).then(|| self.conversation.same_output(name, &shown)).flatten();
            let shown = match same {
                Some(rid) => format!("The same result as {rid}, which the context above still holds. Nothing new: use that result, or search for something else."),
                None => shown,
            };
            // piton: ContextRenewal.measurement
            if !self.renewal.reread_watch.is_empty() && matches!(name.as_str(), "read" | "outline" | "find_symbol") {
                for (path, _) in &output.observed {
                    if self.renewal.reread(path) {
                        if let Some(report) = self.conversation.renewals.last_mut() {
                            report.rereads += 1;
                        }
                    }
                }
            }
            let recorded = self.conversation.record(id, name, &output.summary, &shown, output.observed.clone());
            let mut text = recorded.text;
            if let Some((event, subject)) = &output.event {
                if let Some(next) = self.recover(event, subject) {
                    text.push_str(&format!("\n{next}"));
                }
            }
            if !output.invalidated.is_empty() {
                let gone = self.conversation.invalidate(&output.invalidated, &recorded.rid);
                if !gone.is_empty() {
                    text.push_str(&format!(
                        "\n[This command changed {}, which earlier results showed ({}). Read the files again before an edit.]",
                        output.invalidated.join(", "),
                        gone.join(", ")
                    ));
                }
            }
            if let Some(note) = self.repetition(name, input, output) {
                text.push_str(&format!("\n[{note}]"));
            }
            if self.spec_first() {
                // piton: Chat.specificationFirst
                // Each edit of a specification reports its errors at once.
                // piton: Chat.specificationFirst.validity
                let specified: std::collections::BTreeSet<String> = output.changes.iter().filter(|c| crate::workflow::is_specification(&c.path)).map(|c| c.path.clone()).collect();
                if !specified.is_empty() && !output.is_error {
                    self.workflow.specified = true;
                    if let Err(why) = self.start_specification() {
                        text.push_str(&format!("\n[Harness: {why}]"));
                    }
                    self.spec.unformatted.extend(output.changes.iter().filter(|c| c.action != "deleted" && specified.contains(&c.path)).map(|c| c.path.clone()));
                    let mut errors = self.specification_errors().await;
                    if errors.is_empty() {
                        // piton: SpecificationOnlyMode.behaviour
                        let next = if self.spec_only { String::new() } else { format!(" Call {} when the specification expresses the requested behaviour.", crate::workflow::TRANSITION) };
                        text.push_str(&format!("\n[Specification check: the whole specification has no errors.{next}]"));
                    } else {
                        let changed = |e: &String| specified.iter().any(|f| e.strip_prefix(f.as_str()).is_some_and(|rest| rest.starts_with(':')));
                        errors.sort_by_key(|e| !changed(e));
                        text.push_str(&format!("\n[Specification check: {}]", error_list(&errors)));
                    }
                }
                if self.workflow.reviewing() {
                    if let Some(note) = self.review_progress(name) {
                        text.push_str(&format!("\n[{note}]"));
                    }
                } else if self.workflow.implementing() && planned[index].3.is_ok() {
                    // A refused call did not run, so it is not progress.
                    if let Some(note) = self.record_progress(name, input, output, &recorded.rid, *elapsed) {
                        text.push_str(&format!("\n[{note}]"));
                        if note.starts_with("Harness: the check exited successfully") {
                            if let Some(next) = self.recover("zero-tests", &recorded.rid) {
                                text.push_str(&format!("\n{next}"));
                            }
                        }
                    }
                    for note in self.monitor(name, input, output, *elapsed) {
                        text.push_str(&format!("\n{note}"));
                    }
                }
            }
            // Scoped project instructions arrive with the first result that
            // touches their directory.
            let mut appendix = String::new();
            if self.ctx.scoped_instructions && !output.is_error {
                let paths: Vec<String> = output.observed.iter().map(|(p, _)| p.clone()).collect();
                let files = self.ctx.instructions.take_new(&paths);
                if !files.is_empty() {
                    appendix = crate::instructions::appendix(&files);
                    text.push_str(&appendix);
                    self.event("instructions", json!(files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()));
                }
            }
            // piton: InstructionLibrary.selection
            // A read of a file that the paths of guidance match delivers
            // it once. A search or a list that names the path does not.
            if matches!(name.as_str(), "read" | "find_symbol" | "outline") && !output.is_error {
                let library = self.ctx.library();
                let role = self.current_role();
                let tools = self.tool_names(role);
                for (path, _) in &output.observed {
                    for entry in library.for_path(role, path, Some(&tools)) {
                        let key = format!("{}|{}|path|{}", role.as_str(), self.workflow.handoffs, entry.name);
                        if self.knowledge.delivered.contains(&key) || self.current_system().contains(entry.text_for(role)) {
                            continue;
                        }
                        self.knowledge.delivered.insert(key);
                        let block = format!("\n\n[Harness: guidance for {path}, from {}]\n## {}\n\n{}", entry.origin, crate::guidance::title(&entry.name), entry.text_for(role));
                        text.push_str(&block);
                        appendix.push_str(&block);
                        self.event("guidance", json!({"role": role.as_str(), "path": path, "delivered": entry.name}));
                        self.inspector.lock().unwrap().correction(role.as_str(), &entry.name, "path", path);
                    }
                }
            }
            if let Some(info) = self.conversation.results.get_mut(id) {
                info.appendix = appendix;
                info.elapsed_ms = *elapsed;
                info.is_error = output.is_error;
                if let Some(full) = &output.full {
                    info.full = full.clone();
                }
            }
            let rid = recorded.rid.clone();
            let recalled = crate::tools::Recalled {
                text: output.full.clone().unwrap_or_else(|| output.content.clone()),
                paths: output.observed.iter().map(|(p, _)| p.clone()).collect(),
            };
            self.ctx.recall.lock().unwrap().insert(rid, recalled);
            for change in &output.changes {
                if !self.conversation.changed_files.contains(&change.path) {
                    self.conversation.changed_files.push(change.path.clone());
                }
            }
            self.save(Entry::Result { tool_use_id: id.clone(), info: self.conversation.results[id].clone() });
            content.push(Block::ToolResult { id: id.clone(), content: text, is_error: output.is_error });
            let _ = events.send(AgentEvent::ToolDone { id: id.clone(), name: name.clone(), output: output.clone() });
        }
        for (id, _, _) in calls.iter().skip(results.len()) {
            content.push(Block::ToolResult { id: id.clone(), content: "Not run: the user cancelled the turn.".into(), is_error: true });
        }
        // piton: ContextRenewal.growth
        // The large arguments of a finished edit or command become a
        // reference where the protocol permits it: the file and recall keep
        // them.
        if self.history_rules().edit_open_calls {
            let mut elided = false;
            for (id, name, output, _) in &results {
                if matches!(name.as_str(), "edit" | "run") && !output.is_error {
                    elided |= self.conversation.elide_call(id, OPEN_ARGUMENT_LIMIT);
                }
            }
            if elided {
                self.refresh_recall();
            }
        }
        // piton: ContextRenewal.objectives
        if self.workflow.implementing() && !self.workflow.reviewing() {
            let mut names = crate::renewal::touched_names(&landmarks);
            for (_, name, input) in &calls {
                if name.starts_with("piton_") {
                    for key in ["target", "name", "declaration", "key"] {
                        names.extend(input.get(key).and_then(Value::as_str).map(|t| t.rsplit('#').next().unwrap_or(t).to_string()));
                    }
                    for item in input.get("targets").and_then(Value::as_array).into_iter().flatten() {
                        names.extend(item.as_str().map(|t| t.rsplit('#').next().unwrap_or(t).to_string()));
                    }
                }
            }
            // A call without a landmark shows its subject by its files.
            if names.is_empty() {
                let keys = self.workflow.active.as_ref().map(|a| a.handoff.keys()).unwrap_or_default();
                for (_, name, input) in &calls {
                    for path in crate::renewal::paths_of(name, input) {
                        names.extend(crate::renewal::named_by_path(&keys, &path));
                    }
                }
            }
            self.touch(names);
        }
        let _ = &mut results;
        // piton: Chat.interface
        // Queued messages of the user go to the model with the results, in
        // the specification context only. The implementer never gets them.
        // Changed settings reach the model of each context.
        self.apply_live();
        for note in std::mem::take(&mut self.turn.live_notes) {
            content.push(Block::Text { text: format!("[{note}]") });
        }
        // piton: InstructionLibrary.placement
        // A change of activity in the implementation can need other
        // knowledge: it comes with the results, once.
        if !cancelled && self.workflow.implementing() && !self.workflow.reviewing() {
            let said = self.conversation.messages.iter().rev().find(|m| m.role == Role::Assistant).map(|m| m.text()).unwrap_or_default();
            if let Some(block) = self.activity_guidance(&activity, &landmarks, &said) {
                content.push(Block::Text { text: block });
            }
        }
        if !cancelled && self.workflow.pending.is_none() && !self.workflow.implementing() {
            let queued: Vec<String> = std::mem::take(&mut *self.steer.lock().unwrap());
            if !queued.is_empty() {
                let text = queued.iter().map(|q| format!("[The user sent this while you worked]\n{q}")).collect::<Vec<_>>().join("\n\n");
                content.push(Block::Text { text });
                self.event("steered", json!(queued));
                queued.iter().for_each(|text| self.keep_request(text));
                self.ctx.import.heard.store(true, std::sync::atomic::Ordering::SeqCst);
                let _ = events.send(AgentEvent::Steered(queued));
            }
        }
        let message = Message { role: Role::User, content };
        if self.workflow.pending.is_some() && !cancelled {
            // The results wait: the result of the handoff gets the report
            // of the implementation.
            self.turn.held = Some(message);
        } else {
            self.workflow.pending = None;
            self.conversation.push(message.clone());
            self.save(Entry::Message { message });
        }
        // piton: ContextRenewal.memory
        // The results of this step are recorded: the saved state follows.
        if self.workflow.implementing() {
            self.save_operations();
        }
        !cancelled
    }

    // piton: Chat.loop
    /// A call that failed twice with the same input and diagnostic, and
    /// that came again after the note, does not run.
    pub(super) fn repeated_call(&mut self, name: &str, input: &Value) -> Option<ToolOutput> {
        if !self.config.harness.repetition_notes {
            return None;
        }
        let (count, diagnostic) = self.reliability.blocks(name, input)?;
        self.event("repeated_call", json!({"tool": name, "count": count, "blocked": self.reliability.blocked}));
        let mut text = format!("Not run: this exact call failed {count} times with the same input, and nothing it depends on changed. The last failure: {diagnostic}");
        if let Some((_, next)) = self.ctx.library().recovery("repeated-blocked", Some(&self.tool_names(self.current_role()))) {
            text.push_str(&format!("\n[Harness: {next}]"));
        }
        Some(ToolOutput::error(format!("{name} not run"), text))
    }

    /// A note when the same call failed before with the same result. The
    /// second failure gets the recovery once.
    pub(super) fn repetition(&mut self, name: &str, input: &Value, output: &ToolOutput) -> Option<String> {
        if !self.config.harness.repetition_notes {
            return None;
        }
        let diagnostic = self.reliability.record(name, input, output)?;
        let mut note = format!("Harness: the same call failed twice against the same inputs. Both runs report: {diagnostic}");
        if let Some((_, next)) = self.ctx.library().recovery("repeated-failure", Some(&self.tool_names(self.current_role()))) {
            note.push_str(&format!(" {next}"));
        }
        Some(note)
    }

    // piton: InstructionLibrary.tools
    /// The recovery of an event, once for its role, handoff, event and
    /// subject. `None` when it was delivered or the library has none.
    pub(super) fn recover(&mut self, event: &str, subject: &str) -> Option<String> {
        let key = format!("{}|{}|{event}|{subject}", self.current_role().as_str(), self.workflow.handoffs);
        if self.knowledge.delivered.contains(&key) {
            return None;
        }
        let (name, next) = self.ctx.library().recovery(event, Some(&self.tool_names(self.current_role())))?;
        self.knowledge.delivered.insert(key);
        self.event("recovery", json!({"event": event, "subject": subject, "guidance": name}));
        self.inspector.lock().unwrap().correction(self.current_role().as_str(), &name, event, subject);
        Some(format!("[Harness: {next}]"))
    }
}

/// Marks text from a tool that looks like a note of the harness, so that
/// the model can tell it apart.
/// The size above which the arguments of a finished edit or command
/// become a reference.
pub(super) const OPEN_ARGUMENT_LIMIT: usize = 4000;

pub(super) fn neutralize(text: &str) -> String {
    if !text.contains("[Harness") && !text.contains("[Session note") {
        return text.to_string();
    }
    text.replace("[Harness", "[(tool output) Harness").replace("[Session note", "[(tool output) Session note")
}
