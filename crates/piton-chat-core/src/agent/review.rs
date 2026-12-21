//! The independent review of an implementation.

use super::*;

impl Agent {
    /// The review mode of the next review, and where it comes from.
    // piton: IndependentReview.modes
    pub fn review_mode(&self) -> (crate::review::Mode, String) {
        use crate::review::Mode;
        if let Some(mode) = self.workflow.brief.as_ref().and_then(|b| b.review.as_deref()).and_then(Mode::parse) {
            return (mode, "the execution brief".into());
        }
        if let Some(mode) = self.workflow.review_next {
            return (mode, "/review next".into());
        }
        match self.config.harness.review.mode {
            Some(mode) => (mode, format!("profile {} or review.mode", self.config.harness.name)),
            None => (Mode::Explicit, "the default".into()),
        }
    }

    pub fn review_rounds(&self) -> usize {
        self.config.harness.review.rounds.unwrap_or(crate::review::ROUNDS).max(1)
    }

    /// `submit_review` of the reviewer.
    pub(super) fn submit_review(&mut self, input: &Value) -> ToolOutput {
        match crate::review::parse(input) {
            Ok((summary, findings)) => {
                let count = findings.len();
                // piton: IndependentReview.findings
                let unsupported: Vec<String> = findings.iter().filter(|f| f.standing() == crate::review::Standing::Unsupported).map(|f| f.explanation.clone()).collect();
                if let Some(review) = self.workflow.active.as_mut().and_then(|a| a.review.as_mut()) {
                    review.result = Some((summary, findings));
                }
                let note = if unsupported.is_empty() {
                    "The harness has the review.".to_string()
                } else {
                    format!("The harness has the review. {} finding(s) have no triggering condition or no evidence; the report keeps them as unsupported claims, and they do not reach the implementer: {}. Submit again with the condition and the evidence if you can support them.", unsupported.len(), unsupported.join("; "))
                };
                ToolOutput::ok(format!("review submitted: {count} finding{}", if count == 1 { "" } else { "s" }), note)
            }
            Err(error) => ToolOutput::error(crate::review::TOOL, error),
        }
    }

    /// After a command of the reviewer, the harness compares the files. A
    /// changed source file makes the review invalid.
    pub(super) fn review_progress(&mut self, name: &str) -> Option<String> {
        if name != "run" {
            return None;
        }
        let root = self.ctx.root.clone();
        let now = crate::workflow::files(&root);
        let protected = self.spec.protected.clone();
        let review = self.workflow.active.as_mut()?.review.as_mut()?;
        let mut changed = crate::workflow::changed(&root, &review.files, &now);
        if let Some(protected) = &protected {
            changed.retain(|f| !protected.guards(f));
        }
        // Build output is not a source change.
        changed.retain(|f| !f.starts_with("target/") && !f.contains("/target/") && !f.starts_with("node_modules/") && !f.starts_with("dist/") && !f.starts_with("build/"));
        review.files = now;
        if changed.is_empty() {
            return None;
        }
        let why = format!("a command of the reviewer changed {}", changed.join(", "));
        review.invalid = Some(why.clone());
        Some(format!("Harness: {why}. The reviewer must not change files; this review is not valid."))
    }

    /// Starts the review context: a new conversation whose first message
    /// the harness assembles from facts. The implementer conversation
    /// waits.
    pub(super) async fn start_review(&mut self, mode: crate::review::Mode, reason: String, files: Vec<String>, events: &UnboundedSender<AgentEvent>) {
        self.retire_view("reviewer", "earlier reviewer");
        let Some(active) = self.workflow.active.as_mut() else { return };
        // The accounting of the implementer ended. A review has its own checks.
        active.progress.reporting = false;
        let round = active.rounds.len() + 1;
        let earlier: Vec<crate::review::Finding> = active.rounds.last().map(|r| r.actionable().into_iter().cloned().collect()).unwrap_or_default();
        let checks: Vec<(String, bool)> = active.progress.settlement.results();
        let handoff = active.handoff.clone();
        let facts = check_facts(&active.progress);
        let originals = active.originals.clone();
        let root = self.ctx.root.clone();
        let changes = {
            let files = files.clone();
            tokio::task::spawn_blocking(move || crate::review::changes(&root, &files, &originals, crate::review::CHANGES_LIMIT).0).await.unwrap_or_default()
        };
        // piton: IndependentReview.context
        // The task of the reviewer comes from the facts of this moment: the
        // landmarks that the implementer added count, and the instruction
        // to implement does not reach the reviewer.
        let landmarks = crate::tools::piton::landmarks(&self.ctx, &handoff.scope);
        let specification = review_specification(&handoff, &landmarks);
        let packet = crate::review::Packet { round, mode, brief: self.workflow.brief.as_ref(), specification: &specification, changes: &changes, checks: &checks, facts: &facts, earlier: &earlier };
        let first = packet.text();
        let (name, model) = self.role_model(crate::guidance::Role::Reviewer);
        let mut signals = self.signals_for(crate::guidance::Role::Reviewer, &model.id);
        // piton: IndependentReview.context
        // The guidance of the reviewer comes from its own task: the
        // resolved specification, the changes and the checks.
        let review_words = format!("{specification}\n{facts}");
        signals.add_words(&crate::guidance::specification_words(&review_words));
        signals.scope = files.len();
        signals.add_words(&files.join(" "));
        // piton: spec/scope/tooling/cli/ChatGuidance.pi#ProjectGuidance.association
        signals.add_declarations(&specification, &self.ctx.library());
        signals.add_landmarks(&specification);
        let objectives = crate::guidance::intent::of_work(&self.ctx.library(), &specification, self.workflow.brief.as_ref().and_then(|b| b.priority.as_deref()));
        signals.set_objectives(objectives);
        for file in &files {
            if let Ok(text) = std::fs::read_to_string(self.ctx.root.join(file)) {
                signals.add_landmarks(&text);
            }
        }
        if mode == crate::review::Mode::Adversarial {
            signals.tasks.insert("adversarial".into());
        }
        signals.reserve = model.max_output as u64;
        signals.discovery = self.work_discovery();
        self.inspector.lock().unwrap().selection("reviewer", &self.ctx.library().select(&signals));
        let system = {
            let assembly = crate::prompt::assemble(&self.config, &self.ctx, &name, &model, crate::guidance::Role::Reviewer, Some(signals), self.workflow.brief.as_ref());
            self.event("guidance", json!({"role": "reviewer", "selected": assembly.selection.selected.iter().map(|s| json!({"name": s.name, "reason": s.reason, "tokens": s.tokens})).collect::<Vec<_>>(), "fingerprint": piton_source::revision(assembly.text().as_bytes())}));
            let text = assembly.text();
            self.assemblies.insert("reviewer".into(), assembly);
            text
        };
        let successor = self.conversation.successor();
        let conversation = std::mem::replace(&mut self.conversation, successor);
        let recall = std::mem::take(&mut *self.ctx.recall.lock().unwrap());
        self.ctx.seen.lock().unwrap().clear();
        self.ctx.web_seen.lock().unwrap().clear();
        self.ctx.partial.lock().unwrap().clear();
        let root = self.ctx.root.clone();
        let snapshot = tokio::task::spawn_blocking(move || crate::workflow::files(&root)).await.unwrap_or_default();
        if let Some(active) = self.workflow.active.as_mut() {
            active.review = Some(crate::workflow::Reviewing {
                round,
                mode,
                reason: reason.clone(),
                conversation,
                recall,
                system,
                result: None,
                nudged: false,
                files: snapshot,
                invalid: None,
                packet: first.clone(),
            });
        }
        self.event("review_start", json!({"round": round, "mode": mode.as_str(), "reason": reason, "files": files}));
        let _ = events.send(AgentEvent::Workflow(format!("independent review round {round} · {reason}")));
        let mut content = vec![Block::Text { text: first }];
        content.extend(self.work_items());
        let message = Message { role: Role::User, content };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        self.show(crate::workflow::Context::Review.label(), events);
    }

    /// Ends the review context and gives the implementer conversation
    /// back. Returns the review, without the result of a stopped review.
    pub(super) fn close_review(&mut self, stopped: Option<String>) -> Option<crate::review::Round> {
        let active = self.workflow.active.as_mut()?;
        let review = active.review.take()?;
        let reviewer = std::mem::replace(&mut self.conversation, review.conversation);
        self.conversation.continue_ids(&reviewer);
        *self.ctx.recall.lock().unwrap() = review.recall;
        self.ctx.seen.lock().unwrap().clear();
        self.ctx.web_seen.lock().unwrap().clear();
        self.ctx.partial.lock().unwrap().clear();
        let previous: std::collections::BTreeSet<String> = active.rounds.last().map(|r| r.actionable().into_iter().map(|f| f.key()).collect()).unwrap_or_default();
        let (summary, mut findings) = review.result.unwrap_or_default();
        // piton: IndependentReview.findings
        // A finding keeps the id of the same finding of an earlier round;
        // a new finding gets the next id.
        let earlier: Vec<(String, String)> = active.rounds.iter().flat_map(|r| r.findings.iter()).map(|f| (f.key(), f.id.clone())).collect();
        let mut next = earlier.len();
        for finding in findings.iter_mut() {
            finding.id = match earlier.iter().find(|(k, _)| *k == finding.key()) {
                Some((_, id)) => id.clone(),
                None => {
                    next += 1;
                    format!("F{next}")
                }
            };
        }
        let verdict = if let Some(why) = stopped.or(review.invalid) {
            crate::review::Verdict::Incomplete(why)
        } else if summary.is_empty() && findings.is_empty() {
            crate::review::Verdict::Incomplete(format!("the reviewer gave no result with {}", crate::review::TOOL))
        } else if findings.iter().any(|f| f.actionable()) {
            crate::review::Verdict::Findings
        } else {
            crate::review::Verdict::Clean
        };
        let repeated = findings.iter().filter(|f| f.actionable() && previous.contains(&f.key())).cloned().collect();
        let round = crate::review::Round { number: review.round, reason: review.reason, summary, findings, verdict, repeated };
        active.rounds.push(round.clone());
        Some(round)
    }

    /// Ends a review. Actionable findings go back to the implementer within
    /// the round limit; else the work goes to the author.
    // piton: IndependentReview.flow
    pub(super) async fn end_review(&mut self, events: &UnboundedSender<AgentEvent>) {
        let Some(round) = self.close_review(None) else { return };
        self.event("review", serde_json::to_value(&round).unwrap_or(Value::Null));
        let line = match &round.verdict {
            crate::review::Verdict::Clean => format!("review round {}: no actionable finding", round.number),
            crate::review::Verdict::Findings => format!("review round {}: {} actionable finding(s)", round.number, round.actionable().len()),
            crate::review::Verdict::Incomplete(why) => format!("review round {}: incomplete ({why})", round.number),
        };
        let _ = events.send(AgentEvent::Workflow(line));
        let limit = self.review_rounds();
        let message = self.workflow.active.as_ref().map(|a| a.last_message.clone()).unwrap_or_default();
        if round.verdict == crate::review::Verdict::Findings && round.repeated.is_empty() && round.number < limit && !self.workflow.ended_by_user() {
            let mut text = format!(
                "[Harness: independent review round {}. A separate reviewer examined your changes against the specification. It saw the specification, the changes and the recorded checks, not this conversation.]\n\nCorrect each finding below. Verify the corrections as the brief permits. When a finding is wrong, do not change the code for it; say why in your final message. When a finding shows that the specification is missing or contradictory, call {}.\n\n",
                round.number,
                crate::workflow::RETURN
            );
            for finding in round.actionable() {
                text.push_str(&format!("- {}\n", finding.text().replace('\n', "\n  ")));
            }
            if let Some(active) = self.workflow.active.as_mut() {
                active.correcting = true;
                // The findings open the work again.
                active.progress.reporting = false;
            }
            // piton: ContextRenewal.policy
            // A correction starts from the findings: a large implementer
            // conversation renews before it.
            self.renewal.boundary = Some(crate::renewal::Trigger::Correction);
            let message = Message { role: Role::User, content: vec![Block::Text { text }] };
            self.conversation.push(message.clone());
            self.save(Entry::Message { message });
            self.show(crate::workflow::CORRECTING, events);
            return;
        }
        if !round.repeated.is_empty() {
            let _ = events.send(AgentEvent::Workflow(format!("review blockers: {} finding(s) came back after a correction", round.repeated.len())));
        } else if round.verdict == crate::review::Verdict::Findings {
            let _ = events.send(AgentEvent::Workflow(format!("review: {limit} round(s) reached (review.rounds); the findings stay unresolved")));
        }
        self.end_implementation(None, message, events).await;
    }
}

/// The facts of the checks that the reviewer cannot see in the list of
/// checks: a check whose runner selected zero tests.
// piton: IndependentReview.context
pub(super) fn check_facts(progress: &crate::workflow::Progress) -> String {
    progress.settlement.not_run().iter().map(|c| format!("- {}\n", progress.settlement.describe(c))).collect()
}

/// The specification of the work as the reviewer gets it, rendered when
/// the round starts: the requirement to examine, with no instruction to
/// implement it, and the code landmarks as they are now.
// piton: IndependentReview.context
pub(super) fn review_specification(handoff: &crate::workflow::Handoff, landmarks: &str) -> String {
    let short = |key: &String| key.rsplit('#').next().unwrap_or(key).to_string();
    let mut text = String::from("## The specification of this work\n\nThe resolved specification below is the requirement that the implementation must meet. Examine the implementation against it.\n\n");
    if !handoff.changed.is_empty() {
        text.push_str(&format!("Changed declarations: {}.\n", handoff.changed.iter().map(|(k, s)| format!("{} ({s})", short(k))).collect::<Vec<_>>().join(", ")));
    }
    if !handoff.affected.is_empty() {
        text.push_str(&format!("Affected through other declarations: {}.\n", handoff.affected.iter().map(short).collect::<Vec<_>>().join(", ")));
    }
    if !handoff.governing.is_empty() {
        text.push_str(&format!("Declarations that the code must obey: {}.\n", handoff.governing.iter().map(short).collect::<Vec<_>>().join(", ")));
    }
    text.push('\n');
    text.push_str(&handoff.context);
    text.push_str(landmarks);
    text
}
