//! The guidance of a task and of an activity, the discovery of the
//! knowledge tree and the context inspector.

use super::*;

/// The discovery of the task and the deliveries of guidance.
#[derive(Default)]
pub(super) struct Knowledge {
    /// The discovery of the task. Each role, each renewal and a resume use
    /// it until the task or the catalogue changes.
    // piton: InstructionLibrary.assistance
    pub(super) discovery: Option<crate::selector::Discovery>,
    /// False while the current message is another, smaller matter.
    pub(super) discovery_applies: bool,
    /// The knowledge tree of the latest selection.
    // piton: KnowledgeTree
    pub(super) tree: Option<Arc<crate::tree::Tree>>,
    /// The selection of the latest handoff, for the implementer and the
    /// reviewer, with the declarations that the work holds already.
    // piton: KnowledgeTree.roles
    pub(super) work: Option<(crate::selector::Discovery, std::collections::BTreeSet<String>)>,
    /// Recoveries delivered: role, handoff, event and subject.
    pub(super) delivered: std::collections::BTreeSet<String>,
    /// The match of each activity guidance entry that was given, and its
    /// deliveries: by role, handoff and entry.
    pub(super) activity_given: std::collections::HashMap<String, (String, u32)>,
}

impl Knowledge {
    /// The discovery of the task, when it applies to the current message.
    pub(super) fn applying(&self) -> Option<&crate::selector::Discovery> {
        self.discovery.as_ref().filter(|_| self.discovery_applies)
    }

    /// The discovery that this message found, when it applies.
    pub(super) fn of_message(&self, text: &str) -> Option<&crate::selector::Discovery> {
        self.applying().filter(|d| d.task == task_key(text))
    }

    /// The discovery that applies to the current work, without choices
    /// that left the library after it.
    fn task_discovery(&self, library: &crate::guidance::Library) -> Option<crate::selector::Discovery> {
        let mut found = self.applying()?.clone();
        let held = |c: &crate::selector::Choice| library.get(&c.name).is_some() && !library.settings.exclude.contains(&c.name);
        found.primary.retain(held);
        found.supporting.retain(held);
        Some(found)
    }

    /// The guidance choices of the handoff, when it has some.
    fn work_discovery(&self) -> Option<crate::selector::Discovery> {
        self.work.as_ref().map(|(found, _)| found.clone()).filter(|f| !f.primary.is_empty() || !f.supporting.is_empty())
    }

    /// Restores the discovery from an event of the session. Returns the
    /// lines of the inspector.
    fn restore(&mut self, detail: &Value) -> Vec<String> {
        if let Ok(found) = serde_json::from_value::<crate::selector::Discovery>(detail["found"].clone()) {
            self.discovery = Some(found);
        } else if matches!(detail["status"].as_str(), Some("fallback" | "cancelled")) {
            self.discovery = None;
        }
        self.discovery_applies = self.discovery.is_some() && detail["applies"].as_bool().unwrap_or(false);
        std::iter::once("restored from the session".to_string()).chain(self.applying().map(|f| f.lines()).unwrap_or_default()).collect()
    }
}

impl Agent {
    /// The guidance for the task of a user message that the context does
    /// not have yet, and its text for the message.
    // piton: InstructionLibrary.selection
    pub fn task_guidance(&self, text: &str) -> Option<(crate::guidance::Selection, String)> {
        let library = self.ctx.library();
        let role = if self.spec_first() { crate::guidance::Role::Author } else { crate::guidance::Role::Implementer };
        let mut signals = self.task_signals(role, text);
        signals.discovery = self.task_discovery();
        let mut selection = library.select(&signals);
        // A name that the context already lists is not listed again.
        let listed = |name: &str| {
            let line = format!("- {name}: ");
            self.system.contains(&line) || self.conversation.messages.iter().any(|m| m.text().contains(&line))
        };
        selection.catalogue.retain(|name| !listed(name));
        // piton: InstructionLibrary.assistance
        // A selection over the whole list for this message says how it
        // ended, so that the agent knows when to look no further.
        let fresh = signals.discovery.as_ref().filter(|d| d.task == task_key(text));
        let outcome = fresh.and_then(|d| library.get("SelectionOutcome")?.property(if !d.overview.is_empty() { "contents" } else if d.is_empty() { "nothing" } else { "chosen" }));
        let empty = selection.selected.is_empty() && selection.catalogue.is_empty() && selection.unavailable.is_empty() && selection.overview.is_empty();
        if empty && outcome.is_none() {
            return None;
        }
        let parts = [Some(crate::inspect::TASK_GUIDANCE.to_string()), outcome, (!empty).then(|| library.selected_text(&selection))];
        let block = parts.into_iter().flatten().collect::<Vec<_>>().join("\n\n");
        Some((selection, block))
    }

    /// The signals of a user message: its words, the declarations and the
    /// technologies that it names, and the technologies of the project as
    /// context.
    // piton: InstructionLibrary.placement
    pub fn task_signals(&self, role: crate::guidance::Role, text: &str) -> crate::guidance::Signals {
        let library = self.ctx.library();
        let earlier = self.earlier_request(&library, text);
        let mut signals = crate::guidance::Signals::of_message(role, &self.ctx, &library, &self.model.id, text, earlier.as_deref());
        signals.tools = Some(self.tool_names(role));
        signals.present = crate::inspect::present(&library, &self.system, &self.conversation.messages);
        signals.window = self.model.context_window;
        signals.working = self.budget().share;
        signals.used = self.request_size(&self.system);
        signals.reserve = self.model.max_output as u64;
        signals
    }

    /// The estimated tokens of a request of the current context without
    /// task guidance: the system prompt, the conversation and the tools.
    // piton: InstructionLibrary.budget
    pub fn request_size(&self, system: &str) -> u64 {
        let messages: u64 = self.conversation.messages.iter().map(|m| crate::usage::estimate_tokens(&m.text())).sum();
        let tools = crate::usage::estimate_tokens(&serde_json::to_string(&self.tool_specs_for(self.workflow.context())).unwrap_or_default());
        crate::usage::estimate_tokens(system) + messages + tools
    }

    /// The earlier substantial request of the conversation, when `text` is
    /// a short follow-up such as "now add undo" or "build it". The words of
    /// a follow-up come from the reference guidance FollowUpRequests.
    pub fn earlier_request(&self, library: &crate::guidance::Library, text: &str) -> Option<String> {
        let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
        let follow = library.get("FollowUpRequests")?;
        if words.len() > 14 || !follow.words.iter().any(|w| words.contains(&w.to_lowercase())) {
            return None;
        }
        // The text of the user, without the notes and blocks of the harness.
        self.conversation.messages.iter().rev().filter(|m| m.role == Role::User).find_map(|m| {
            let own: Vec<&str> = m
                .content
                .iter()
                .filter_map(|b| if let Block::Text { text } = b { Some(text.as_str()) } else { None })
                .filter(|t| !t.starts_with('[') && !t.starts_with(crate::inspect::TASK_GUIDANCE) && !t.starts_with(crate::inspect::ACTIVITY_GUIDANCE))
                .collect();
            let own = own.join(" ").trim().to_string();
            (own.split_whitespace().count() >= 6).then_some(own)
        })
    }

    /// The discovery that applies to the current work, without choices that
    /// left the library after it.
    pub fn task_discovery(&self) -> Option<crate::selector::Discovery> {
        self.knowledge.task_discovery(&self.ctx.library())
    }

    /// Records how the discovery of a message ended, for the session, the
    /// inspector and a resume.
    // piton: ContextInspector.discovery
    pub(super) fn note_discovery(&mut self, status: &str, why: &str) {
        let mode = crate::selector::Mode::of(&self.ctx.library().settings).as_str();
        let found = self.knowledge.applying();
        let mut lines = vec![format!("mode {mode}: {status}{}", if why.is_empty() { String::new() } else { format!(", {why}") })];
        lines.extend(found.map(|f| f.lines()).unwrap_or_default());
        let detail = json!({"mode": mode, "status": status, "why": why, "applies": self.knowledge.discovery_applies, "found": if status == "asked" { json!(found) } else { Value::Null }});
        self.inspector.lock().unwrap().discovery = lines;
        self.event("discovery", detail);
    }

    pub(super) fn restore_discovery(&mut self, detail: &Value) {
        self.inspector.lock().unwrap().discovery = self.knowledge.restore(detail);
    }

    /// Finds the expertise of a user message with one request, or reuses
    /// the discovery of the task. Any failure leaves the deterministic
    /// selection. Nothing else in a session makes this request.
    // piton: InstructionLibrary.assistance
    pub(super) async fn discover(&mut self, text: &str, events: &UnboundedSender<AgentEvent>) {
        use crate::selector::{self, End, Mode};
        let library = self.ctx.library();
        let mode = Mode::of(&library.settings);
        self.knowledge.discovery_applies = false;
        if mode == Mode::Deterministic {
            self.inspector.lock().unwrap().discovery = vec!["mode deterministic: no request".into()];
            return;
        }
        let role = if self.spec_first() { crate::guidance::Role::Author } else { crate::guidance::Role::Implementer };
        let signals = self.task_signals(role, text);
        let key = selector::key(&signals, &library);
        let task = task_key(text);
        // A question does not replace the discovery of the task. The next
        // message continues from the task.
        if let Some(before) = self.knowledge.discovery.as_ref().filter(|d| d.question && d.task != task).map(|d| d.before.clone()) {
            self.knowledge.discovery = before.map(|d| *d);
        }
        let selection = library.select(&signals);
        let asked = selector::decide(mode, &signals, &selection);
        if let Some(found) = self.knowledge.discovery.as_ref().filter(|d| d.key == key) {
            // A repeated request, and a follow-up within the disciplines of
            // the task, continue the task.
            let follow = text.split_whitespace().count() <= 3 || self.earlier_request(&library, text).is_some();
            let novel = selection.disciplines.iter().any(|d| d.strength == crate::guidance::Strength::Task && !library.covers(found, &d.name));
            if found.task == task || follow && !(novel && asked.is_ok()) {
                self.knowledge.discovery_applies = true;
                self.note_discovery("reused", "the message continues the task");
                return;
            }
        }
        let why = match asked {
            Ok(why) => why,
            Err(why) => return self.note_discovery("not asked", &why),
        };
        let before = self.knowledge.discovery.take().filter(|_| signals.question);
        if let (Some(limit), Some(cost)) = (self.config.limits.max_cost, self.session_cost()) {
            if cost >= limit {
                return self.note_discovery("fallback", "the cost budget is spent");
            }
        }
        match self.choose(role, &signals, selector::Task::Message(text), events).await {
            End::Found(mut found) => {
                found.key = key;
                found.task = task;
                found.why = why;
                found.question = signals.question;
                found.before = before.map(Box::new);
                self.knowledge.discovery = Some(found);
                self.knowledge.discovery_applies = true;
                self.note_discovery("asked", "");
            }
            End::Fallback(error) => {
                // The task keeps its discovery when a question fails.
                self.knowledge.discovery = before;
                self.note_discovery("fallback", &error);
            }
            End::Cancelled => self.note_discovery("cancelled", ""),
        }
    }

    /// Selects from the knowledge tree for a role, and records each request.
    // piton: KnowledgeTree.selection
    pub(super) async fn choose(&mut self, role: crate::guidance::Role, signals: &crate::guidance::Signals, task: crate::selector::Task<'_>, events: &UnboundedSender<AgentEvent>) -> crate::selector::End {
        use crate::selector::{self, End};
        let library = self.ctx.library();
        let (name, model, provider) = match &library.settings.selection_model {
            Some(name) => {
                let Some(model) = self.config.models.get(name).cloned() else {
                    return End::Fallback(format!("selection_model {name} is not configured"));
                };
                match provider_for(&self.config, &model) {
                    Ok(provider) => (name.clone(), model, provider),
                    Err(error) => return End::Fallback(error),
                }
            }
            None => {
                let (name, model) = self.role_model(role);
                let provider = self.role_models.get(role.as_str()).map(|r| r.provider.clone()).unwrap_or_else(|| self.provider.clone());
                (name, model, provider)
            }
        };
        self.show("knowledge selection", events);
        let tree = crate::tree::current(&self.ctx, crate::tree::WAIT).await;
        self.knowledge.tree = Some(tree.clone());
        let settings = crate::inference::resolve(&self.config, &model, &crate::profile::ReasoningChoice { enabled: Some(false), effort: Some("low".into()) });
        let call = selector::Call { provider: provider.as_ref(), model: model.id.clone(), max_tokens: settings.max_tokens.clamp(256, 2048), params: settings.params, options: settings.options, cancel: self.turn.turn_cancel.clone(), timeout: selector::TIMEOUT };
        let mut answer = selector::discover(&call, &library, &tree, signals, task).await;
        let (mut total, mut reported) = (Usage::default(), true);
        let mut spent = Some(0.0);
        let last = answer.steps.len();
        for (n, step) in answer.steps.iter().enumerate() {
            let usage = step.usage.clone().unwrap_or_default();
            let known = usage.is_reported();
            let outcome = match (&answer.end, &step.usage) {
                (End::Cancelled, _) if n + 1 == last => Outcome::Cancelled,
                (_, Some(_)) => Outcome::Completed,
                _ => Outcome::Failed,
            };
            let cost = known.then(|| usage::cost(&usage, model.pricing.as_ref())).flatten();
            reported &= known;
            spent = spent.zip(cost).map(|(a, b)| a + b);
            total.input = Some(total.input.unwrap_or(0) + usage.total_input());
            total.output = Some(total.output.unwrap_or(0) + usage.output.unwrap_or(0));
            let counted = if known { usage } else { Usage { input: Some(step.size), ..Usage::default() } };
            let record = Record { model: name.clone(), usage: counted, estimated: !known, outcome, elapsed_ms: step.elapsed_ms, first_event_ms: None, cost, role: Some("guidance selection".into()), handoff: None };
            self.finish_request(record, events);
        }
        let elapsed = answer.elapsed_ms;
        if let End::Found(found) = &mut answer.end {
            found.model = name;
            found.elapsed_ms = elapsed;
            found.input = total.input.filter(|_| reported);
            found.output = total.output.filter(|_| reported);
            found.cost = spent.filter(|_| reported);
        }
        answer.end
    }

    /// Selects for the implementer and the reviewer of a handoff. A repair
    /// of the same work reuses the selection. `held` names the declarations
    /// that the task text holds.
    // piton: KnowledgeTree.roles
    pub(super) async fn choose_work(&mut self, signals: &crate::guidance::Signals, task: &str, held: std::collections::BTreeSet<String>, events: &UnboundedSender<AgentEvent>) {
        use crate::selector::{self, End, Mode};
        let library = self.ctx.library();
        let id = piton_source::revision(held.iter().map(|h| format!("{h}\n")).collect::<String>().as_bytes());
        let key = selector::key(signals, &library);
        if Mode::of(&library.settings) == Mode::Deterministic {
            self.knowledge.work = None;
            return;
        }
        if self.knowledge.work.as_ref().is_some_and(|(found, _)| found.task == id && found.key == key) {
            return;
        }
        self.knowledge.work = None;
        if let (Some(limit), Some(cost)) = (self.config.limits.max_cost, self.session_cost()) {
            if cost >= limit {
                return;
            }
        }
        match self.choose(crate::guidance::Role::Implementer, signals, selector::Task::Work(task), events).await {
            End::Found(mut found) => {
                found.key = key;
                found.task = id;
                found.why = "a handoff".into();
                self.event("work_discovery", json!({"status": "asked", "found": found}));
                self.knowledge.work = Some((found, held));
            }
            End::Fallback(why) => self.event("work_discovery", json!({"status": "fallback", "why": why})),
            End::Cancelled => self.event("work_discovery", json!({"status": "cancelled"})),
        }
    }

    /// The items of the project that the selection of the handoff chose, as
    /// they are now.
    pub(super) fn work_items(&self) -> Option<Block> {
        let (found, held) = self.knowledge.work.as_ref()?;
        crate::deliver::block(&self.ctx, self.knowledge.tree.as_ref()?, found, held).map(|text| Block::Text { text })
    }

    /// The guidance choices of the handoff, else those of the task.
    pub(super) fn work_discovery(&self) -> Option<crate::selector::Discovery> {
        self.knowledge.work_discovery().or_else(|| self.task_discovery())
    }

    /// The guidance for the current activity of the implementation: what
    /// the implementer says that it does next, the diagnostics of a failed
    /// command and the files that it changed. Only entries that this
    /// activity matches come in, once each. No model call.
    // piton: InstructionLibrary.placement
    pub(crate) fn activity_guidance(&mut self, events: &str, landmarks: &str, said: &str) -> Option<String> {
        if events.trim().is_empty() && landmarks.trim().is_empty() {
            return None;
        }
        let library = self.ctx.library();
        let role = self.current_role();
        let mut signals = crate::guidance::Signals::new(role);
        signals.task_only = true;
        signals.activity = true;
        signals.add_words(events);
        signals.add_landmarks(landmarks);
        signals.add_landmarks(events);
        // The declarations that the landmarks name bring their resolved
        // specification: the target of the code that the agent writes.
        let named: Vec<String> = signals.declarations.iter().cloned().collect();
        if !named.is_empty() {
            let (spec, _) = crate::guidance::specification_context(&self.ctx.root, &named, None, 4);
            signals.add_words(&spec);
        }
        // piton: InstructionLibrary.placement
        // The prose of the agent is weak: it selects only within a discipline
        // that the events recognized.
        signals.weak = said.to_string();
        signals.tools = Some(self.tool_names(role));
        signals.discovery = if role == crate::guidance::Role::Author { self.task_discovery() } else { self.work_discovery() };
        // An entry that the context still has is not sent again. One that
        // compaction removed comes again when the work needs it.
        signals.present = crate::inspect::present(&library, self.current_system(), &self.conversation.messages);
        signals.window = self.role_model(role).1.context_window;
        signals.working = self.budget().share;
        signals.used = self.request_size(self.current_system());
        // piton: InstructionLibrary.intent
        // The objectives of the operation rank the knowledge of an activity
        // too. They add no words: a compiler error brings what it needs,
        // and the knowledge of the objective stays in the system prompt.
        if let Some(assembly) = self.assemblies.get(role.as_str()) {
            signals.objectives = assembly.selection.objectives.clone();
        }
        let mut selection = library.select(&signals);
        // The entry points of a discipline that the events recognized count;
        // those of the technologies of the project are in the context already.
        selection.selected.retain(|s| crate::guidance::strong(&s.reason) || !s.reason.contains("the project uses"));
        if selection.selected.is_empty() {
            return None;
        }
        let handoffs = self.workflow.handoffs;
        // piton: ContextRenewal.growth
        // An entry comes again only when its match changed. Otherwise one
        // line names it, and guidance_query gives its text.
        let mut held: Vec<String> = Vec::new();
        // The first delivery, and one more after the entry left the
        // context, pass.
        selection.selected.retain(|s| {
            let key = format!("{}|{handoffs}|{}", role.as_str(), s.name);
            match self.knowledge.activity_given.get_mut(&key) {
                Some((matched, count)) if *matched == s.reason && *count >= 2 => {
                    held.push(s.name.clone());
                    false
                }
                Some((matched, count)) if *matched == s.reason => {
                    *count += 1;
                    true
                }
                _ => {
                    self.knowledge.activity_given.insert(key, (s.reason.clone(), 1));
                    true
                }
            }
        });
        if let Some(progress) = self.workflow.active.as_mut().map(|a| &mut a.progress) {
            progress.metrics.guidance_deliveries += selection.selected.len() as u64;
            progress.metrics.guidance_held += held.len() as u64;
        }
        let held_line = (!held.is_empty()).then(|| format!("Guidance given earlier in this work, for the same match: {}. guidance_query gives its text.", held.join(", ")));
        if !held.is_empty() {
            self.event("guidance_held", json!({"role": role.as_str(), "entries": held}));
        }
        if selection.selected.is_empty() {
            return held_line;
        }
        for s in &selection.selected {
            let again = !self.knowledge.delivered.insert(format!("{}|{handoffs}|activity|{}", role.as_str(), s.name));
            let why = if again { format!("{} (delivered again: the context no longer has it)", s.reason) } else { s.reason.clone() };
            self.inspector.lock().unwrap().correction(role.as_str(), &s.name, "activity", &why);
        }
        selection.catalogue.clear();
        selection.unavailable.clear();
        self.event("guidance", json!({"role": role.as_str(), "activity": selection.selected.iter().map(|s| json!({"name": s.name, "reason": s.reason, "tokens": s.tokens})).collect::<Vec<_>>()}));
        let mut text = format!("{}\n\n{}", crate::inspect::ACTIVITY_GUIDANCE, library.selected_text_plain(&selection));
        if let Some(line) = held_line {
            text.push_str(&format!("\n\n{line}"));
        }
        Some(text)
    }

    /// Updates the inspector from a request as the provider gets it.
    // piton: ContextInspector.grounding
    pub fn observe(&self, request: &Request) {
        let library = self.ctx.library();
        let key = if self.spec_first() { self.current_role().as_str() } else { "author" };
        let assembly = self.assemblies.get(key).filter(|a| a.text() == request.system);
        let role = assembly.map(|a| a.role).unwrap_or_else(|| self.current_role());
        let retrieved = self.ctx.retrieved.lock().unwrap().clone();
        let mut inspector = self.inspector.lock().unwrap();
        let task = inspector.task.get(role.as_str()).cloned();
        let previous = inspector.view(role.as_str()).cloned();
        let protocol = self.runtime().2.protocol();
        let (model, _, _, _) = self.runtime();
        let mut view = crate::inspect::observe(
            &library,
            request,
            protocol,
            crate::inspect::Facts { role, model, request: self.turn.requests, assembly, task: task.as_ref(), retrieved: &retrieved, previous: previous.as_ref() },
        );
        if assembly.is_none() {
            view.notes.push("the system prompt does not match a recorded assembly; its parts are measured as one".into());
        }
        inspector.set(view, library);
    }

    /// Keeps the view of an earlier context of a role apart from the next
    /// one, so the views never merge.
    pub(super) fn retire_view(&self, role: &str, label: &str) {
        let mut inspector = self.inspector.lock().unwrap();
        if let Some(view) = inspector.views.iter_mut().find(|v| v.role == role) {
            view.role = label.to_string();
        }
        inspector.task.remove(role);
    }
}
