//! The budget of the context and its compaction.

use super::*;

impl Agent {
    /// The estimated tokens of the system prompt and the tool definitions.
    pub fn fixed_tokens(&self) -> u64 {
        let tools: usize = self.tool_specs().iter().map(|t| t.description.len() + t.schema.to_string().len() + t.name.len()).sum();
        usage::estimate_tokens(self.current_system()) + (tools as u64).div_ceil(4)
    }

    pub fn estimate(&self) -> u64 {
        self.conversation.estimate(self.fixed_tokens())
    }

    /// The sizes of the working context of the context that runs.
    // piton: ContextRenewal.budgets
    pub fn budget(&self) -> crate::renewal::Budget {
        let (_, model, _, _) = self.runtime();
        crate::renewal::Budget::new(&self.config.limits, model.context_window, model.max_output as u64)
    }

    /// The history rules of the provider of the context that runs.
    // piton: ContextRenewal.protocols
    pub fn history_rules(&self) -> crate::provider::HistoryRules {
        crate::provider::history_rules(self.runtime().2.protocol())
    }

    /// The parameters of a compaction: the target, the recent tokens and
    /// exchanges that stay, and whether the first message stays.
    pub(super) fn compaction_plan(&self, deep: bool, local: u64) -> (u64, u64, usize, bool) {
        let budget = self.budget();
        // The low-water mark: the working size, or half of the threshold
        // where that is lower, so that much work can follow.
        let target = if deep { budget.low_water().min(local / 2) } else { budget.low_water() };
        let keep_tokens = if deep { target / 8 } else { target / 3 };
        let keep = if deep { 1 } else { self.config.limits.keep_turns.max(1) };
        // The first message of an implementation or a review is its task.
        (target, keep_tokens, keep, self.workflow.implementing())
    }

    /// Compacts the context. `force` compacts also below the threshold.
    ///
    /// The threshold is a part of the context window, and at most
    /// `compact_tokens`. Thus a large window does not keep old context for
    /// a long time. Before that, superseded results become stubs when they
    /// hold more than `prune_superseded` tokens.
    pub fn compact(&mut self, reason: &str, force: bool) -> Option<CompactionReport> {
        self.compact_with(reason, force, true)
    }

    /// Compacts the context, with the summary step only when
    /// `with_summary` is true.
    pub(super) fn compact_with(&mut self, reason: &str, force: bool, with_summary: bool) -> Option<CompactionReport> {
        let limits = &self.config.limits;
        let budget = self.budget();
        let threshold = budget.threshold;
        let fixed = self.fixed_tokens();
        let local = self.conversation.local_estimate(fixed);
        // piton: Chat.context
        // The trigger takes the larger of the count that the provider
        // reported and the local estimate; the report compares the local
        // estimate before and after, so both sides use one estimator.
        let estimate = self.estimate().max(local);
        let rules = self.history_rules();
        // The hard limit: the window less the output reserve and a margin.
        // It holds also when ordinary compaction gave up.
        let urgent = budget.hard > 0 && estimate >= budget.hard;
        if !force && !urgent && estimate < threshold {
            let superseded = self.conversation.superseded_tokens();
            if limits.prune_superseded > 0 && superseded > limits.prune_superseded {
                // piton: ContextRenewal.growth
                // A pruning that gained nothing does not run again until the
                // superseded results change.
                if self.renewal.zero_prune == Some(superseded) {
                    return None;
                }
                let report = self.conversation.prune(fixed, rules);
                if report.stubbed == 0 && report.after_tokens >= report.before_tokens {
                    self.renewal.zero_prune = Some(superseded);
                    self.event("compaction_skipped", json!({"reason": "a pruning of the superseded results gained nothing; it runs again when they change", "superseded_tokens": superseded}));
                    return None;
                }
                self.renewal.zero_prune = None;
                let snapshot = self.conversation.clone();
                self.save(Entry::Compaction { report: report.clone(), snapshot, partial: false });
                return Some(report);
            }
            return None;
        }
        // A compaction that left too little room does not run again on a
        // context that did not grow by a tenth of the threshold.
        if !force && !urgent {
            if let Some((after, true)) = self.renewal.last_compaction {
                if local < after + threshold / 10 {
                    return None;
                }
            }
        }
        let (target, keep_tokens, keep, keep_first) = self.compaction_plan(force || urgent, local);
        let report = self.conversation.compact_steps(fixed, target, keep_tokens, keep, keep_first, reason, rules, with_summary || urgent);
        let ineffective = report.after_tokens > threshold * 9 / 10;
        self.renewal.last_compaction = Some((report.after_tokens, ineffective));
        // The arguments that left the history stay reachable through recall.
        self.refresh_recall();
        let snapshot = self.conversation.clone();
        self.save(Entry::Compaction { report: report.clone(), snapshot, partial: false });
        Some(report)
    }

    /// The recall store gets the arguments that left the history.
    pub(super) fn refresh_recall(&self) {
        let mut recall = self.ctx.recall.lock().unwrap();
        for info in self.conversation.results.values().filter(|i| i.arguments.is_some()) {
            let paths = info.observed.iter().map(|(p, _)| p.clone()).collect();
            recall.insert(info.rid.clone(), crate::tools::Recalled { text: info.recall_text(), paths });
        }
    }

    /// The estimate after the reductions of a compaction short of a
    /// summary, on a copy of the conversation. It asks no model, so it
    /// costs little.
    pub(super) fn trial_compaction(&self) -> u64 {
        let fixed = self.fixed_tokens();
        let local = self.conversation.local_estimate(fixed);
        let budget = self.budget();
        let deep = budget.hard > 0 && local >= budget.hard;
        let (target, keep_tokens, keep, keep_first) = self.compaction_plan(deep, local);
        let mut trial = self.conversation.clone();
        trial.compact_steps(fixed, target, keep_tokens, keep, keep_first, "trial", self.history_rules(), false).after_tokens
    }

    /// Keeps the context in its budget before a request: a renewal when one
    /// is due, else an ordinary compaction. Neither starts the other.
    // piton: ContextRenewal.policy
    pub(super) async fn maintain(&mut self, events: &UnboundedSender<AgentEvent>) {
        let budget = self.budget();
        let fixed = self.fixed_tokens();
        let local = self.conversation.local_estimate(fixed);
        let estimate = self.estimate().max(local);
        let requested = std::mem::take(&mut self.renew_requested);
        let boundary = self.renewal.boundary.take().filter(|b| match b {
            crate::renewal::Trigger::Transition(objective) => !self.renewal.renewed_objectives.contains(objective),
            _ => true,
        });
        let over = estimate >= budget.threshold || (budget.hard > 0 && estimate >= budget.hard);
        let situation = crate::renewal::Situation {
            estimate,
            trial: over.then(|| self.trial_compaction()),
            last_renewal: self.conversation.renewals.last().map(|r| r.after_tokens),
            boundary,
            requested,
        };
        // piton: ContextRenewal.policy
        // The summary step of a compaction is the fallback when a renewal
        // failed. The hard limit forces it too.
        let mut with_summary = false;
        if let Some(trigger) = crate::renewal::decide(&budget, &situation) {
            match self.renew(trigger).await {
                Ok(report) => {
                    // A renewal that changes little is not shown.
                    if report.trigger == crate::renewal::Trigger::Request || report.reclaimed() >= budget.working / 10 {
                        let _ = events.send(AgentEvent::Renewed(report));
                    }
                    return;
                }
                Err(why) => {
                    with_summary = true;
                    self.event("renewal_failed", json!(why));
                    let _ = events.send(AgentEvent::Workflow(format!("the context could not renew ({why}); it continues with compaction")));
                }
            }
        }
        if let Some(report) = self.compact_with("the context passed the threshold", false, with_summary) {
            if report.summarized_messages > 0 {
                self.resume_note();
            }
            // piton: Chat.context
            // The transcript shows a compaction that reclaimed a
            // meaningful part, or one that could not; not a repeat.
            if report.reclaimed() >= budget.threshold / 20 || report.shortfall.is_some() {
                let _ = events.send(AgentEvent::Compacted(report));
            }
        }
    }

    // piton: Chat.context
    /// After a compaction, the next request holds the state of the work
    /// once: the task, the governing declarations, the brief, the last
    /// decisive result and the next step.
    pub(super) fn resume_note(&mut self) {
        let mut facts = Vec::new();
        match self.workflow.active.as_ref() {
            Some(active) => {
                facts.push(format!("Task: the {} in the first message ({}).", if active.review.is_some() { "review packet" } else { "implementation task" }, active.handoff.summary));
                let governing: Vec<String> = active
                    .handoff
                    .fingerprints
                    .iter()
                    .map(|(k, f)| format!("{} @{}", k.rsplit('#').next().unwrap_or(k), f.as_deref().map(|f| &f[..f.len().min(10)]).unwrap_or("removed")))
                    .collect();
                if !governing.is_empty() {
                    facts.push(format!("Governing declarations and revisions: {}.", governing.join(", ")));
                }
                if let Some((command, passed)) = active.progress.settlement.results().pop() {
                    facts.push(format!("Last check: `{command}` {}.", if passed { "passed" } else { "failed" }));
                }
            }
            None => facts.push("Task: the latest request of the user.".into()),
        }
        if let Some(brief) = &self.workflow.brief {
            facts.push(format!("Execution brief: {}.", brief.summary()));
        }
        let failed = self.conversation.results.values().filter(|r| r.is_error).max_by_key(|r| r.rid.trim_start_matches('r').parse::<u64>().unwrap_or(0));
        if let Some(info) = failed {
            facts.push(format!("Last failure: {} {}.", info.rid, super::dispatch::diagnostic(&info.full)));
        }
        let mut text = format!("[Harness: the context was compacted. {}", facts.join(" "));
        if let Some(next) = self.recover("resume", &self.turn.requests.to_string()) {
            text.push(' ');
            text.push_str(next.trim_start_matches("[Harness: ").trim_end_matches(']'));
        }
        text.push(']');
        self.event("resume_note", json!(text));
        match self.conversation.messages.last_mut() {
            Some(message) if message.role == Role::User => message.content.push(Block::Text { text }),
            _ => self.conversation.push(Message { role: Role::User, content: vec![Block::Text { text }] }),
        }
    }

    /// The token estimate at which a compaction starts.
    pub fn threshold(&self) -> u64 {
        self.budget().threshold
    }
}
