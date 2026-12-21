//! The turn loop: one user message to the end of the turn.

use super::*;

/// The state of the turn loop.
pub(super) struct TurnState {
    /// Notes for the model that join the next user message, such as a
    /// change of the permission mode. The system prompt stays the same.
    pub(super) notes: Vec<String>,
    /// Notes about changed settings for the next tool results.
    pub(super) live_notes: Vec<String>,
    /// The requests of the session, for the request log and the inspector.
    pub(super) requests: usize,
    /// The retries of a transient failure in a row.
    pub(super) retries: u32,
    /// The cancel of the turn that runs, for the model calls of the harness.
    pub(super) turn_cancel: Cancel,
    /// The results of a response that called a handoff. They wait for the
    /// end of the implementation.
    pub(super) held: Option<Message>,
    /// The label and the evidence of a turn that the menu writes. The label
    /// stands for the message in the memory.
    // piton: CodebaseImport.routes
    pub(super) attached: Option<(String, String)>,
    /// True after the note about an area without an end in this turn.
    pub(super) import_nudged: bool,
}

impl TurnState {
    pub(super) fn new(notes: Vec<String>) -> TurnState {
        TurnState { notes, live_notes: Vec::new(), requests: 0, retries: 0, turn_cancel: Cancel::new(), held: None, attached: None, import_nudged: false }
    }
}

// piton: ChatLimits.retries
/// The retries of a transient failure in a row.
pub(super) const RETRIES: u32 = crate::limits::RETRIES_ATTEMPTS;

// piton: ExecutionReliability.retries
/// True for a failure that a later attempt can fix.
pub(super) fn transient(error: &ProviderError) -> bool {
    match error {
        ProviderError::Network(_) | ProviderError::Protocol(_) => true,
        ProviderError::Http { retryable, status, .. } => *retryable || crate::provider::retryable(*status),
        ProviderError::Credentials(_) | ProviderError::Cancelled { .. } => false,
        ProviderError::Interrupted { error, .. } => transient(error),
    }
}

impl Agent {
    /// The request for the current conversation.
    pub fn request(&self) -> Request {
        let (_, model, _, settings) = self.runtime();
        Request {
            model: model.id.clone(),
            system: self.current_system().to_string(),
            tools: self.tool_specs(),
            messages: self.conversation.messages.clone(),
            max_tokens: settings.max_tokens,
            params: settings.params.clone(),
            options: settings.options.clone(),
        }
    }

    /// The user message for a text: the pending session notes, the
    /// localization note, and the text. `piton chat --dump-request` uses it
    /// too, so the dump shows what a real request sends.
    pub fn prepare_user_message(&self, text: &str) -> Message {
        self.prepare(text).0
    }

    /// The user message for a text, and the task guidance in it.
    pub fn prepare(&self, text: &str) -> (Message, Option<crate::guidance::Selection>) {
        let mut content = Vec::new();
        let mut notes = self.turn.notes.clone();
        notes.extend(self.spec_only_note());
        notes.extend(self.blank_note());
        if self.config.harness.localize {
            if let Some(note) = crate::localize::note(&self.ctx, text) {
                notes.push(note);
            }
        }
        for note in notes {
            content.push(Block::Text { text: format!("[{note}]") });
        }
        let guidance = self.task_guidance(text);
        if let Some((_, block)) = &guidance {
            content.push(Block::Text { text: block.clone() });
        }
        // piton: KnowledgeTree.delivery
        let fresh = self.knowledge.of_message(text);
        if let Some(items) = fresh.zip(self.knowledge.tree.as_ref()).and_then(|(d, tree)| crate::deliver::block(&self.ctx, tree, d, &Default::default())) {
            content.push(Block::Text { text: items });
        }
        content.push(Block::Text { text: text.to_string() });
        if let Some((_, evidence)) = &self.turn.attached {
            content.push(Block::Text { text: evidence.clone() });
        }
        (Message { role: Role::User, content }, guidance.map(|(selection, _)| selection))
    }

    /// The pending notes, for inspection.
    pub fn pending_notes(&self) -> &[String] {
        &self.turn.notes
    }

    /// The cost of the session, if every request has a known price.
    pub(super) fn session_cost(&self) -> Option<f64> {
        let totals = self.ledger.totals();
        (totals.requests > totals.unknown_cost).then_some(totals.known_cost)
    }

    pub(super) fn log_request(&self, request: &Request) {
        self.log_request_as(request, "");
    }

    /// Writes a request with a suffix in its name, for requests that run at
    /// the same time.
    pub(super) fn log_request_as(&self, request: &Request, suffix: &str) {
        let Some(dir) = &self.config.log_requests else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let session = self.session.as_ref().map(|s| s.id.clone()).unwrap_or_else(|| "nosession".into());
        let body = crate::provider::serialize(self.runtime().2.protocol(), request);
        let text = crate::secrets::redact(&body.to_string(), &self.ctx.secret_values);
        let _ = std::fs::write(dir.join(format!("{session}-{:04}{suffix}.json", self.turn.requests)), text);
    }

    /// Runs one user message to the end of the turn.
    pub async fn run(&mut self, text: &str, cancel: &Cancel, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> TurnEnd {
        self.turn.turn_cancel = cancel.clone();
        let end = self.run_turn(text, cancel, events, approver).await;
        // piton: ExecutionReliability.processes
        if matches!(end, TurnEnd::Cancelled) {
            self.ctx.processes.stop_strays();
        }
        // piton: Chat.specificationFirst
        // An implementation that a cancel, a limit or an error stopped ends
        // here, so that the conversation with the user stays complete.
        if self.workflow.implementing() {
            let why = match &end {
                TurnEnd::Cancelled => "the user cancelled".to_string(),
                TurnEnd::Limit(why) => why.clone(),
                TurnEnd::Refused => "the model declined".to_string(),
                TurnEnd::Failed { error, .. } => error.clone(),
                TurnEnd::Done => "the turn ended".to_string(),
            };
            if self.workflow.reviewing() {
                self.close_review(Some(why.clone()));
            }
            self.end_implementation(Some(why), String::new(), events).await;
        }
        self.close_brief(matches!(end, TurnEnd::Done)).await;
        self.keep_waiting(events);
        self.format_specification(events).await;
        if self.ctx.import.running() {
            self.settle_import().await;
        }
        if self.spec_first() && !matches!(&end, TurnEnd::Failed { message, .. } if !message.is_empty()) {
            self.report_turn(events).await;
        }
        end
    }

    pub(super) async fn run_turn(&mut self, text: &str, cancel: &Cancel, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> TurnEnd {
        // piton: ContextInspector.updates
        // A change of the project guidance loads the library again. The
        // stable prompts change only then.
        let ctx = self.ctx.clone();
        if tokio::task::spawn_blocking(move || ctx.reload_guidance()).await.unwrap_or(false) {
            self.rebuild_prompts();
            let library = self.ctx.library();
            self.event("guidance", json!({"reloaded": library.packages.iter().map(|(n, v, c)| json!({"name": n, "version": v, "entries": c})).collect::<Vec<_>>(), "entries": library.entries.len()}));
        }
        self.ask_window();
        // piton: InstructionLibrary.assistance
        self.discover(text, events).await;
        // The note about open obligations joins this message.
        self.note_obligations().await;
        self.note_import().await;
        self.turn.import_nudged = false;
        let (mut message, task) = self.prepare(text);
        // piton: RequestBrief.control
        // The brief comes first, and the strategies start from it.
        let understood = self.understand(text, &message, events, approver).await;
        let nothing = matches!(understood, understand::Understood::Nothing);
        if let understand::Understood::Block(block) = understood {
            message.content.push(Block::Text { text: block });
        }
        // piton: StrategyComparison.moment
        if !nothing {
            if let Some(block) = self.compare_strategies(text, &message, events).await {
                message.content.push(Block::Text { text: block });
            }
        }
        if let Some(selection) = &task {
            let role = if self.spec_first() { "author" } else { "implementer" };
            self.event("guidance", json!({"role": role, "task": true, "selected": selection.selected.iter().map(|s| json!({"name": s.name, "reason": s.reason, "tokens": s.tokens})).collect::<Vec<_>>()}));
            self.inspector.lock().unwrap().task(role, selection);
        }
        // piton: ImplementationLifecycle.readiness
        // The last message of the author can hold a question that this
        // message answers.
        let question = self.conversation.messages.iter().rev().find(|m| m.role == Role::Assistant).map(|m| m.text()).filter(|t| t.contains('?'));
        let question: Vec<String> = question.iter().flat_map(|t| t.split_inclusive(['.', '!', '?', '\n'])).filter(|s| s.contains('?')).map(str::to_string).collect();
        // A new user message starts new corrections and loop counts.
        self.knowledge.delivered.clear();
        self.reliability.new_turn();
        if self.spec_first() {
            let start = self.spec_snapshot().await;
            self.workflow.begin(start);
            self.show(crate::workflow::Context::Specification.label(), events);
        }
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        // piton: ContextRenewal.roles
        match &self.turn.attached {
            Some((label, _)) => self.memory.add_request(label),
            None => {
                self.memory.add_request(text);
                self.understanding.requested.push(text.to_string());
                self.keep_request(text);
            }
        }
        self.understanding.answered.extend(question);
        self.save_memory();
        let notes = std::mem::take(&mut self.turn.notes);
        let mut first = true;
        let mut limited = false;

        // piton: Chat.loop
        // A turn has no limit of requests; the cost budget is the only stop.
        loop {
            if cancel.is_cancelled() {
                return TurnEnd::Cancelled;
            }
            self.apply_live();
            self.publish();
            if let Some(note) = self.window.window_note.take() {
                let _ = events.send(AgentEvent::Notice(note));
            }
            if let (Some(limit), Some(cost)) = (self.config.limits.max_cost, self.session_cost()) {
                if cost >= limit {
                    return TurnEnd::Limit(format!("the session cost ${cost:.4} reached the budget of ${limit:.2} (limits.max_cost); raise it to continue"));
                }
            }
            self.maintain(events).await;
            let request = self.request();
            self.turn.requests += 1;
            self.log_request(&request);
            self.observe(&request);
            let _ = events.send(AgentEvent::Context);
            let started = Instant::now();
            let mut first_event: Option<u64> = None;
            let sender = events.clone();
            let mut on_event = |event: Event| {
                first_event.get_or_insert_with(|| started.elapsed().as_millis() as u64);
                let _ = sender.send(match event {
                    Event::Text(text) => AgentEvent::Text(text),
                    Event::Thinking(text) => AgentEvent::Thinking(text),
                    Event::ToolStart { id, name } => AgentEvent::ToolStreaming { id, name },
                    Event::ToolInput { id, delta } => AgentEvent::ToolInputBytes { id, bytes: delta.len() },
                    Event::Retry { attempt, wait_ms, reason } => AgentEvent::Retry { attempt, wait_ms, reason },
                });
            };
            let timeout = std::time::Duration::from_secs(self.config.limits.request_timeout.max(1));
            let (runtime_name, runtime_model, runtime_provider, _) = self.runtime();
            let (runtime_name, pricing, provider) = (runtime_name.to_string(), runtime_model.pricing, runtime_provider.clone());
            let role = self.spec_first().then(|| self.current_role().as_str().to_string());
            let result = match tokio::time::timeout(timeout, provider.stream(&request, cancel, &mut on_event)).await {
                Ok(result) => result,
                Err(_) => Err(ProviderError::Network(format!(
                    "the request took longer than {} s (limits.request_timeout)",
                    self.config.limits.request_timeout
                ))),
            };
            self.last_request = Some(request);
            let elapsed = started.elapsed().as_millis() as u64;
            match result {
                Ok(response) => {
                    self.turn.retries = 0;
                    let cost = usage::cost(&response.usage, pricing.as_ref());
                    let record = Record {
                        model: runtime_name.clone(),
                        usage: response.usage.clone(),
                        estimated: !response.usage.is_reported(),
                        outcome: Outcome::Completed,
                        elapsed_ms: elapsed,
                        first_event_ms: first_event,
                        cost,
                        role: role.clone(),
                        handoff: None,
                    };
                    self.finish_request(record, events);
                    self.last = LastRequest {
                        model: response.model.clone(),
                        request_id: response.request_id.clone(),
                        elapsed_ms: elapsed,
                        first_event_ms: first_event,
                        usage: response.usage.clone(),
                        stop: Some(response.stop),
                    };
                    if response.usage.is_reported() {
                        self.conversation.note_usage(response.usage.total_input());
                    }
                    self.inspector.lock().unwrap().sent(response.usage.is_reported().then(|| response.usage.total_input()));
                    let _ = events.send(AgentEvent::Context);
                    let message = response.message;
                    let final_text = message.text();
                    let calls: Vec<(String, String, Value)> =
                        message.tool_uses().into_iter().map(|(id, name, input)| (id.to_string(), name.to_string(), input.clone())).collect();
                    if !message.content.is_empty() {
                        self.conversation.push(message.clone());
                        self.save(Entry::Message { message });
                    }
                    first = false;
                    match response.stop {
                        Stop::ToolUse if !calls.is_empty() => {}
                        Stop::MaxTokens if !calls.is_empty() => {
                            // A call that the limit cut has input that is not
                            // complete. The calls get an error each.
                            self.conversation.close_open_calls("the response reached the output limit before this call was complete; make the call again with smaller input");
                            continue;
                        }
                        // piton: ExecutionReliability.retries
                        Stop::MaxTokens if !std::mem::replace(&mut limited, true) => {
                            let next = self.ctx.library().recovery("output-limit", None).map(|(_, next)| format!(" {next}")).unwrap_or_default();
                            let _ = events.send(AgentEvent::Notice("The model used its whole output limit before it did anything. It gets one more try in small steps.".into()));
                            let message = Message { role: Role::User, content: vec![Block::Text { text: format!("[Harness: your last response reached the output limit and called no tool.{next}]") }] };
                            self.conversation.push(message.clone());
                            self.save(Entry::Message { message });
                            continue;
                        }
                        Stop::MaxTokens => return TurnEnd::Limit("the response reached the output token limit".into()),
                        Stop::Refusal => return TurnEnd::Refused,
                        _ if calls.is_empty() && self.workflow.reviewing() => {
                            // piton: IndependentReview.flow
                            // A reviewer that stops without a result gets one
                            // reminder. Then the review is incomplete.
                            let review = self.workflow.active.as_mut().and_then(|a| a.review.as_mut()).unwrap();
                            if review.result.is_none() && !review.nudged {
                                review.nudged = true;
                                let message = Message { role: Role::User, content: vec![Block::Text { text: format!("[Harness: the review ends only with {}. Call it now with your summary and findings; an empty list of findings is valid.]", crate::review::TOOL) }] };
                                self.conversation.push(message.clone());
                                self.save(Entry::Message { message });
                            } else {
                                self.end_review(events).await;
                            }
                            continue;
                        }
                        _ if calls.is_empty() && self.workflow.implementing() => {
                            // The implementer finished. A review can follow;
                            // else the work goes back to the specification
                            // context.
                            self.implementer_done(final_text, events).await;
                            continue;
                        }
                        _ if calls.is_empty() && self.author_left_errors(events).await => continue,
                        _ if calls.is_empty() && self.author_left_gaps(events).await => continue,
                        _ if calls.is_empty() && self.author_left_brief(events).await => continue,
                        _ if calls.is_empty() && self.author_left_import().await => continue,
                        _ if calls.is_empty() && self.author_missing_outcome().await => continue,
                        _ if calls.is_empty() => return TurnEnd::Done,
                        _ => {}
                    }
                    if !self.dispatch(calls, cancel, events, approver).await {
                        return TurnEnd::Cancelled;
                    }
                    // piton: Chat.specificationFirst
                    if self.workflow.pending.is_some() {
                        self.start_implementation(events).await;
                    } else if self.workflow.active.as_ref().and_then(|a| a.review.as_ref()).is_some_and(|r| r.result.is_some()) {
                        self.end_review(events).await;
                    } else if let Some(why) = self.workflow.active.as_ref().filter(|a| a.review.is_none()).and_then(|a| a.progress.monitor.stopped.clone()) {
                        // piton: ProgressAwareness.interventions
                        self.end_implementation(Some(why), String::new(), events).await;
                    } else if self.workflow.active.as_ref().is_some_and(|a| a.review.is_none() && (a.progress.returned.is_some() || a.progress.invalidated.is_some())) {
                        self.end_implementation(None, String::new(), events).await;
                    }
                }
                Err(ProviderError::Cancelled { partial, usage }) => {
                    let reported = usage.is_reported();
                    let estimated = if reported {
                        usage
                    } else {
                        Usage { output: Some(usage::estimate_tokens(&partial.text())), ..Usage::default() }
                    };
                    let record = Record {
                        model: runtime_name.clone(),
                        cost: if reported { usage::cost(&estimated, pricing.as_ref()) } else { None },
                        usage: estimated,
                        estimated: !reported,
                        outcome: Outcome::Cancelled,
                        elapsed_ms: elapsed,
                        first_event_ms: first_event,
                        role: role.clone(),
                        handoff: None,
                    };
                    self.finish_request(record, events);
                    // The partial text stays, so the user and the model see
                    // what was said. Tool calls in it never ran.
                    let mut partial = partial;
                    partial.content.retain(|b| matches!(b, Block::Text { .. }));
                    if !partial.content.is_empty() {
                        partial.content.push(Block::Text { text: "\n[cancelled by the user]".into() });
                        self.conversation.push(partial.clone());
                        self.save(Entry::Message { message: partial });
                    }
                    return TurnEnd::Cancelled;
                }
                Err(error) => {
                    // The usage of a stream that broke still counts toward
                    // max_cost, as the provider charges for it.
                    let usage = error.usage().cloned().unwrap_or_default();
                    let record = Record {
                        model: runtime_name.clone(),
                        cost: if usage.is_reported() { usage::cost(&usage, pricing.as_ref()) } else { None },
                        usage,
                        estimated: false,
                        outcome: Outcome::Failed,
                        elapsed_ms: elapsed,
                        first_event_ms: first_event,
                        role: role.clone(),
                        handoff: None,
                    };
                    self.finish_request(record, events);
                    // piton: ExecutionReliability.retries
                    // The partial response is dropped, so its calls never ran.
                    if transient(&error) && self.turn.retries < RETRIES {
                        self.turn.retries += 1;
                        // piton: ChatLimits.retries
                        // The wait doubles with each retry. Tests wait a thousandth of the time.
                        let unit = if cfg!(test) { 1u64 } else { 1000u64 };
                        let wait = (unit * crate::limits::RETRIES_FIRST_WAIT_SECONDS) << (self.turn.retries - 1);
                        let reason = format!("{error}; the request goes again");
                        self.event("retry", json!({"attempt": self.turn.retries, "wait_ms": wait, "reason": error.to_string()}));
                        let _ = events.send(AgentEvent::Retry { attempt: self.turn.retries, wait_ms: wait, reason });
                        tokio::select! {
                            _ = tokio::time::sleep(std::time::Duration::from_millis(wait)) => {}
                            _ = cancel.cancelled() => return TurnEnd::Cancelled,
                        }
                        continue;
                    }
                    self.turn.retries = 0;
                    if first {
                        // Nothing came back: the message goes back to the user.
                        self.conversation.messages.pop();
                        self.turn.notes = notes;
                        self.event("failed", json!(error.to_string()));
                        return TurnEnd::Failed { error: error.to_string(), message: text.to_string() };
                    }
                    self.event("failed", json!(error.to_string()));
                    return TurnEnd::Failed { error: error.to_string(), message: String::new() };
                }
            }
        }
    }

    // piton: ExecutionRecord.usage
    /// Gives a usage record the number of the handoff that runs.
    pub(super) fn tag(&self, mut record: Record) -> Record {
        if self.workflow.implementing() {
            record.handoff = Some(self.workflow.handoffs);
        }
        record
    }

    pub(super) fn finish_request(&mut self, record: Record, events: &UnboundedSender<AgentEvent>) {
        let record = self.tag(record);
        let _ = events.send(AgentEvent::Usage(record.clone()));
        self.ledger.push(record.clone());
        self.save(Entry::Usage { record });
    }
}
