//! The renewal of the context, the operation memory and the objective
//! of the implementer.

use super::*;

/// The renewals and compactions of the context, and the objective of the
/// implementer.
#[derive(Default)]
pub(super) struct RenewalState {
    /// A boundary of the work that can renew the context before the next
    /// request.
    pub(super) boundary: Option<crate::renewal::Trigger>,
    /// Recent declaration names that the work touched, oldest first.
    pub(super) touched: Vec<String>,
    /// The current objective of the implementer, and the objectives that
    /// a transition already renewed for.
    pub(super) objective: Option<String>,
    pub(super) renewed_objectives: std::collections::BTreeSet<String>,
    /// Files that a conversation read before its renewal. A read of one of
    /// them after the renewal counts as a reread.
    pub(super) reread_watch: std::collections::BTreeSet<String>,
    /// The local estimate after the last compaction, and whether it left
    /// too little room. An ineffective compaction does not repeat until the
    /// context grows.
    pub(super) last_compaction: Option<(u64, bool)>,
    /// The superseded tokens at the last pruning that gained nothing.
    pub(super) zero_prune: Option<u64>,
    /// True after a resume restored operational state that the next
    /// handoff has not shown yet.
    pub(super) restored_operations: bool,
}

impl RenewalState {
    /// Records the declaration names that the work touched, and notes a
    /// transition when most recent touches moved to another objective.
    /// `keys` are the declarations of the work that runs. Returns the
    /// change of the objective for the session: the new objective, or
    /// `None` when recent work ended it.
    // piton: ContextRenewal.objectives
    fn touch(&mut self, names: Vec<String>, keys: Option<&[String]>) -> Option<Option<String>> {
        self.touched.extend(names);
        let excess = self.touched.len().saturating_sub(crate::renewal::RECENT);
        self.touched.drain(..excess);
        let keys = keys?;
        let Some(current) = crate::renewal::majority(keys, &self.touched) else {
            // Recent work that never concerns the objective ends it. The
            // next one is unknown until the evidence shows it.
            let stale = self.objective.as_ref().is_some_and(|o| {
                let members = crate::renewal::members(keys, o);
                self.touched.len() >= crate::renewal::RECENT && !self.touched.iter().any(|t| members.iter().any(|m| crate::renewal::objective_of(m) == crate::renewal::objective_of(t)))
            });
            if stale {
                self.objective = None;
                return Some(None);
            }
            return None;
        };
        match &self.objective {
            Some(previous) if *previous == current => None,
            Some(_) => {
                self.boundary = Some(crate::renewal::Trigger::Transition(current.clone()));
                self.objective = Some(current.clone());
                Some(Some(current))
            }
            None => {
                self.objective = Some(current);
                None
            }
        }
    }

    /// The objective of a work with these declarations. A work of one
    /// declaration has that objective. `None` is unknown.
    // piton: ContextRenewal.objectives
    fn objective_of(&self, keys: &[String]) -> Option<String> {
        let groups = crate::renewal::objectives(keys);
        if let [(only, _)] = groups.as_slice() {
            return Some(only.clone());
        }
        self.objective.clone().filter(|o| !crate::renewal::members(keys, o).is_empty())
    }

    /// Sets the objective that the implementer names. True when the
    /// objective changed.
    // piton: ContextRenewal.objectives
    fn focus(&mut self, keys: &[String], found: &str) -> bool {
        self.touched = vec![crate::renewal::members(keys, found).first().cloned().unwrap_or_else(|| found.to_string()); crate::renewal::RECENT / 2];
        if self.objective.as_deref() == Some(found) {
            return false;
        }
        self.boundary = Some(crate::renewal::Trigger::Transition(found.to_string()));
        self.objective = Some(found.to_string());
        true
    }

    /// Starts the objectives of a new implementation.
    pub(super) fn start_work(&mut self, objective: Option<String>) {
        self.objective = objective;
        self.touched.clear();
        self.renewed_objectives.clear();
        self.reread_watch.clear();
    }

    /// Counts a reread of a file that the conversation read before its
    /// renewal. True for the first read of such a file.
    // piton: ContextRenewal.measurement
    pub(super) fn reread(&mut self, path: &str) -> bool {
        self.reread_watch.remove(path)
    }
}

impl Agent {
    /// The current fingerprint of each declaration of the specification by
    /// its short name. Empty without a specification.
    pub(super) async fn fingerprints(&self) -> BTreeMap<String, String> {
        let Some(snapshot) = self.spec_snapshot().await else { return BTreeMap::new() };
        snapshot
            .declarations
            .iter()
            .map(|(key, d)| (key.rsplit('#').next().unwrap_or(key).to_string(), d.fingerprints.resolved.clone()))
            .collect()
    }

    /// The facts of the harness about the work of the context that runs.
    // piton: ContextRenewal.memory
    pub(super) fn memory_facts(&self, objective: &str, fingerprints: &BTreeMap<String, String>) -> crate::memory::Facts {
        let mut facts = crate::memory::Facts { objective: objective.to_string(), ..Default::default() };
        let root = &self.ctx.root;
        if let Some(active) = self.workflow.active.as_ref() {
            for (key, fingerprint) in &active.handoff.fingerprints {
                let short = key.rsplit('#').next().unwrap_or(key).to_string();
                let then = fingerprint.clone().unwrap_or_else(|| "removed".into());
                let changed = fingerprints.get(&short).is_some_and(|now| *now != then) || (!fingerprints.is_empty() && fingerprint.is_some() && !fingerprints.contains_key(&short));
                facts.governing.push((short, then, changed));
            }
            let progress = &active.progress;
            let mut latest: BTreeMap<&str, bool> = BTreeMap::new();
            for check in progress.settlement.checks.iter().filter(|c| c.revision == progress.settlement.revision) {
                match check.outcome {
                    crate::checks::Outcome::Passed => latest.insert(&check.command, true),
                    crate::checks::Outcome::Failed => latest.insert(&check.command, false),
                    _ => None,
                };
            }
            facts.checks = latest.into_iter().map(|(c, ok)| (c.to_string(), ok)).collect();
            if active.review.is_none() {
                if let Some(round) = active.rounds.last().filter(|_| active.correcting) {
                    facts.findings = round.actionable().iter().map(|f| f.text().replace('\n', " ")).collect();
                }
                // piton: ProgressAwareness.interventions
                facts.patterns = progress.monitor.history.clone();
            }
        }
        let mut changed: Vec<String> = self.conversation.changed_files.clone();
        if let Some(active) = self.workflow.active.as_ref() {
            for path in &active.conversation.changed_files {
                if !changed.contains(path) {
                    changed.push(path.clone());
                }
            }
        }
        // The implementer and the reviewer see the implementation files;
        // the author sees each file.
        let implementation = self.workflow.implementing();
        facts.changed = changed.into_iter().filter(|p| !implementation || self.spec.protected.as_ref().is_none_or(|g| !g.hides(p) && !g.guards(p))).map(|p| {
            let revision = crate::memory::revision_of(root, &p);
            (p, revision)
        }).collect();
        // The active error is an outstanding check. Another failed call, such
        // as a search, a reader or a probe, is a note and no blocker.
        // piton: ExecutionReliability.optional
        let number = |r: &str| r.trim_start_matches('r').parse::<u64>().unwrap_or(0);
        let info = |rid: &str| self.conversation.results.values().find(|r| r.rid == rid);
        if let Some(active) = self.workflow.active.as_ref().filter(|a| a.review.is_none()) {
            let mut open = active.progress.open_failures();
            open.sort_by_key(|c| std::cmp::Reverse(number(&c.rid)));
            for check in open.into_iter().take(3) {
                let diagnostic = info(&check.rid).map(|i| super::dispatch::diagnostic(&i.full)).unwrap_or_default();
                facts.failures.push((check.rid.clone(), active.progress.settlement.describe(check), diagnostic));
            }
        }
        let resolved = |failure: &crate::context::ResultInfo| self.conversation.results.values().any(|later| resolves(failure, later));
        let mut others: Vec<&crate::context::ResultInfo> = self.conversation.results.values().filter(|r| r.is_error && r.tool == "run" && r.superseded_by.is_none() && !is_check_result(r) && !resolved(r)).collect();
        others.sort_by_key(|r| std::cmp::Reverse(number(&r.rid)));
        for other in others.into_iter().take(2) {
            facts.notes.push(format!("A command that is no check ended with an error: {} {} ({}). It blocks nothing by itself.", other.rid, other.summary, super::dispatch::diagnostic(&other.full)));
        }
        if let Some(brief) = &self.workflow.brief {
            facts.notes.push(format!("Execution brief (in your instructions, still in force): {}", brief.summary()));
        }
        facts
    }

    /// The next step after a renewal: the note of the agent, else the step
    /// that the facts show.
    // piton: ContextRenewal.continuation
    /// The facts that let the renewed implementer continue: the project,
    /// the last useful action, the active error, the drafts, the
    /// signatures of the changed files and the commands that worked.
    pub(super) fn continuation(&self, facts: &crate::memory::Facts) -> String {
        let root = &self.ctx.root;
        let mut out = String::from("## Continuation (facts read again at this renewal)\n\n");
        let project = crate::card::facts(root);
        let languages: Vec<String> = project.languages.iter().take(3).map(|(l, n)| format!("{l} ({n})")).collect();
        let manifests: Vec<String> = project.manifests.iter().map(|(m, _)| m.clone()).collect();
        out.push_str(&format!("- Project: {}; languages {}; manifests {}", root.display(), languages.join(", "), if manifests.is_empty() { "none".into() } else { manifests.join(", ") }));
        if !project.entry_points.is_empty() {
            out.push_str(&format!("; entry points {}", project.entry_points.iter().take(4).cloned().collect::<Vec<_>>().join(", ")));
        }
        out.push_str(".\n");
        let progress = self.workflow.active.as_ref().map(|a| &a.progress);
        if let Some(action) = progress.and_then(|p| p.last_action.as_ref()) {
            out.push_str(&format!("- Last useful action: {action}.\n"));
        }
        if let Some((rid, summary, diagnostic)) = facts.failures.first() {
            out.push_str(&format!("- Active error: {rid} {summary}"));
            if !diagnostic.trim().is_empty() {
                out.push_str(&format!(": {}", diagnostic.trim()));
            }
            out.push('\n');
        } else if let Some((summary, diagnostic, _)) = self.memory.operations.failures.first().filter(|_| progress.is_some_and(|p| p.settlement.checks.is_empty())) {
            out.push_str(&format!("- Active error, saved before the interruption: {summary}"));
            if !diagnostic.trim().is_empty() {
                out.push_str(&format!(": {}", diagnostic.trim()));
            }
            out.push('\n');
        }
        for draft in &self.reliability.drafts.drafts {
            out.push_str(&format!("- Unfinished draft: {}.\n", draft.describe()));
        }
        if let Some(progress) = progress {
            if let Some(command) = progress.procedures.get("launch") {
                out.push_str(&format!("- Launch that worked: `{command}`.\n"));
            }
            if let Some(command) = progress.procedures.get("capture") {
                out.push_str(&format!("- Capture that worked: `{command}`.\n"));
            }
            if !progress.inputs.is_empty() {
                out.push_str(&format!("- Other commands that worked while the program ran: {}.\n", progress.inputs.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")));
            }
            if let Some(capture) = &progress.capture {
                out.push_str(&format!("- Last capture: {}.\n", capture.describe(progress.settlement.revision)));
            }
        }
        let mut lines = 0;
        for (path, revision) in &facts.changed {
            let Ok(text) = std::fs::read_to_string(root.join(path)) else { continue };
            let signatures: Vec<&str> = text.lines().filter(|l| is_signature(l)).take(12).collect();
            if signatures.is_empty() || lines >= 40 {
                continue;
            }
            lines += signatures.len();
            out.push_str(&format!("- Signatures of {path} at revision {revision}:\n"));
            for line in signatures {
                out.push_str(&format!("    {}\n", line.trim_end().trim_end_matches('{').trim_end()));
            }
        }
        out.push('\n');
        out
    }

    pub(super) fn next_step(&self, role: &str, facts: &crate::memory::Facts) -> String {
        if let Some(note) = self.memory.of(role).find(|n| n.kind == crate::memory::Kind::Next) {
            return format!("{} (your own note)", note.text);
        }
        if !facts.findings.is_empty() {
            return "Correct the unresolved findings above, then verify the corrections as the brief permits.".into();
        }
        if let Some((rid, summary, _)) = facts.failures.first() {
            return format!("Settle the outstanding check {rid}: {summary}. When the code changed after it, run that check first; change code only for a defect that it shows.");
        }
        if facts.checks.iter().any(|(_, ok)| !ok) {
            return "Make the failing check pass.".into();
        }
        if !facts.changed.is_empty() && facts.checks.is_empty() {
            return "Verify the changes with the checks of the project, as the brief permits.".into();
        }
        // piton: ContextRenewal.continuation
        // Passed checks do not finish the work: the objective and its
        // priorities decide.
        if !facts.checks.is_empty() && facts.failures.is_empty() {
            let mut text = format!(
                "The checks passed after the last change. That alone does not finish the work. Compare the result with the objective{}. Go on while a requested behaviour is missing or defective, a known defect remains, or you know a concrete improvement that the request or its quality priority asks for. Finish when the requested scope works and what remains is speculative refinement, repeated investigation or unrelated work.",
                if facts.objective.is_empty() { String::new() } else { format!(" ({})", facts.objective) }
            );
            if let Some(brief) = &self.workflow.brief {
                if let Some(priority) = brief.priority.as_deref().filter(|p| !p.trim().is_empty()) {
                    text.push_str(&format!(" The user put first: \"{}\".", priority.trim()));
                }
                for note in brief.notes.iter().take(3) {
                    text.push_str(&format!(" The user said: \"{}\".", note.trim()));
                }
            }
            if !facts.patterns.is_empty() {
                text.push_str(" Recent calls repeated without progress: do not go on with that investigation.");
            }
            return text;
        }
        "Continue the remaining work of the task.".into()
    }

    /// The tool results and texts of the last user message, which the new
    /// conversation must still see: the results of the last calls and a
    /// request that waits for its answer.
    pub(super) fn pending_material(&self) -> String {
        let Some(last) = self.conversation.messages.last().filter(|m| m.role == Role::User) else { return String::new() };
        let mut out = String::new();
        for block in &last.content {
            match block {
                // A read shows a file, which an edit must read again: the
                // reference is enough.
                Block::ToolResult { id, .. } if self.conversation.results.get(id).is_some_and(|r| matches!(r.tool.as_str(), "read" | "outline" | "find_symbol") && !r.is_error) => {
                    let info = &self.conversation.results[id];
                    out.push_str(&format!("[{}] {} (read the file again to see it)\n\n", info.rid, info.summary));
                }
                Block::ToolResult { content, .. } => {
                    let content = if content.len() > 3000 {
                        let mut end = 3000;
                        while !content.is_char_boundary(end) {
                            end -= 1;
                        }
                        format!("{}… [shortened; recall gives the rest]", &content[..end])
                    } else {
                        content.clone()
                    };
                    out.push_str(&format!("{content}\n\n"));
                }
                Block::Text { text } if !text.starts_with(crate::renewal::RENEWED) => out.push_str(&format!("{text}\n\n")),
                _ => {}
            }
        }
        out
    }

    /// Renews the conversation of the context that runs: a new conversation
    /// starts from the current state of the work. The earlier conversation
    /// stays in the session file and its results stay reachable.
    // piton: ContextRenewal
    pub async fn renew(&mut self, trigger: crate::renewal::Trigger) -> Result<crate::renewal::RenewalReport, String> {
        use crate::workflow::Context;
        let role = self.current_role().as_str().to_string();
        let fixed = self.fixed_tokens();
        let before = self.conversation.local_estimate(fixed);
        // piton: ContextRenewal.safety
        // Only at a safe boundary: each call of the last response has its
        // result.
        if let Some(last) = self.conversation.messages.last() {
            if last.role == Role::Assistant && !last.tool_uses().is_empty() {
                return Err("a tool call has no result yet".into());
            }
        }
        let fingerprints = self.fingerprints().await;
        let last_rid = self.conversation.results.values().map(|r| r.rid.clone()).max_by_key(|r| r.trim_start_matches('r').parse::<u64>().unwrap_or(0));
        let header = crate::renewal::header(&role, &trigger.describe(), last_rid.as_deref());
        let pending = self.pending_material();
        let budget = self.budget();
        let (text, objective, specification_tokens) = match self.workflow.context() {
            Context::Implementation if self.spec_first() => {
                let active = self.workflow.active.as_ref().ok_or("no implementation runs")?;
                let handoff = active.handoff.clone();
                let keys: Vec<String> = handoff.changed.iter().map(|(k, _)| k.clone()).chain(handoff.governing.iter().cloned()).chain(handoff.affected.iter().cloned()).collect();
                let groups = crate::renewal::objectives(&keys);
                // piton: ContextRenewal.objectives
                // An objective that nobody knows stays unknown.
                let current = self.current_objective().unwrap_or_default();
                // piton: ContextRenewal.specification
                let removed: Vec<&String> = handoff.changed.iter().filter(|(_, s)| s == "removed").map(|(k, _)| k).collect();
                let names: Vec<String> = keys.iter().filter(|k| !removed.contains(k)).cloned().collect();
                let focus = piton_dev::grounding::Focus { constraints: self.understanding.constraints.declarations(), objective: crate::renewal::members(&keys, &current) };
                let (mut shown, mut omitted) = (Vec::new(), 0usize);
                let specification = match self.ctx.piton.clone() {
                    Some(tools) => {
                        let origin = handoff.snapshot.clone();
                        let bytes = budget.specification_bytes();
                        let names = names.clone();
                        match tokio::task::spawn_blocking(move || tools.ground(&origin, "the handoff", false, &names, &focus, bytes)).await {
                            Ok(Ok(grounding)) => {
                                shown = grounding.shown;
                                omitted = grounding.omitted.len();
                                grounding.context
                            }
                            Ok(Err(why)) => format!("(The specification could not compile for this message: {why}. The task of the handoff governs; piton_context gives each declaration.)"),
                            Err(error) => return Err(error.to_string()),
                        }
                    }
                    None => handoff.context.clone(),
                };
                let constraints = self.understanding.constraints.line().map(|l| format!("{l}\n\n")).unwrap_or_default();
                let mut specification = format!("## The specification of this work\n\n{constraints}{specification}");
                self.event("renewal_specification", json!({"objective": current, "shown": shown, "omitted": omitted}));
                let others: Vec<String> = handoff.changed.iter().map(|(k, st)| format!("{} ({st})", k.rsplit('#').next().unwrap_or(k))).chain(handoff.affected.iter().map(|k| format!("{} (affected)", k.rsplit('#').next().unwrap_or(k)))).collect();
                if !others.is_empty() && omitted == 0 {
                    specification.push_str(&format!("\n\nAll declarations of this work: {}. Text that this message does not show: piton_context.\n", others.join(", ")));
                }
                let spec_tokens = usage::estimate_tokens(&specification);
                let facts = self.memory_facts(&current, &fingerprints);
                let memory = self.memory.render(&role, &facts, &self.ctx.root, &fingerprints);
                let next = self.next_step(&role, &facts);
                let memory = format!("{}{memory}", self.continuation(&facts));
                let next = format!("{next} (This is advice from the harness, not an observation. An edit still needs a new read of its file.)");
                let text = crate::renewal::implementation_message(&header, &handoff.summary, &groups, &current, &specification, &memory, &next);
                (text, current, spec_tokens)
            }
            Context::Review => {
                let packet = self.workflow.active.as_ref().and_then(|a| a.review.as_ref()).map(|r| r.packet.clone()).unwrap_or_default();
                let facts = crate::memory::Facts::default();
                let memory = self.memory.render(&role, &facts, &self.ctx.root, &fingerprints);
                let spec_tokens = usage::estimate_tokens(&packet);
                (crate::renewal::review_message(&header, &packet, &memory), "the review".to_string(), spec_tokens)
            }
            _ => {
                let facts = self.memory_facts("", &fingerprints);
                let memory = self.memory.render(&role, &facts, &self.ctx.root, &fingerprints);
                let last_reply = self.conversation.messages.iter().rev().find(|m| m.role == Role::Assistant).map(|m| m.text());
                let text = crate::renewal::author_message(&header, &self.memory.requests, &self.memory.outcomes, &memory, last_reply.as_deref());
                let objective = self.memory.requests.last().map(|r| r.lines().next().unwrap_or("").chars().take(80).collect::<String>()).unwrap_or_default();
                (text, objective, 0)
            }
        };
        let mut text = text;
        if !pending.trim().is_empty() {
            text.push_str(&format!("\n## The results and messages that arrived last\n\n{pending}"));
        }
        // piton: ContextRenewal.policy
        // A renewal that would not make the context smaller does not happen,
        // unless the user asked for it.
        // A renewal of the progress monitor removes the attempts that
        // repeat, so its size does not decide.
        if !matches!(trigger, crate::renewal::Trigger::Request | crate::renewal::Trigger::Monitor(_)) && fixed + usage::estimate_tokens(&text) >= before {
            return Err("a renewal would not make the context smaller".into());
        }
        let memory_tokens = usage::estimate_tokens(&text) - specification_tokens.min(usage::estimate_tokens(&text));
        let read_before = self.conversation.observed_paths();
        let renewed = self.conversation.renewed(Message::user(text));
        let conversation = std::mem::replace(&mut self.conversation, renewed);
        // piton: ContextRenewal.safety
        // Reads of the earlier conversation no longer authorize an edit.
        self.ctx.seen.lock().unwrap().clear();
        self.ctx.partial.lock().unwrap().clear();
        // piton: ProgressAwareness.observation
        // A read of a file that the old conversation read is neutral once.
        if let Some(active) = self.workflow.active.as_mut() {
            active.progress.monitor.renewed(read_before.iter().cloned());
            // piton: ExecutionRecord.end
            if active.review.is_none() {
                active.progress.metrics.renewals += 1;
            }
        }
        self.renewal.reread_watch = read_before;
        self.memory.drop_stale(&role, &self.ctx.root, &fingerprints);
        self.renewal.last_compaction = None;
        if let crate::renewal::Trigger::Transition(objective) = &trigger {
            self.renewal.renewed_objectives.insert(objective.clone());
        }
        if !objective.is_empty() && self.workflow.implementing() && !self.workflow.reviewing() {
            self.renewal.renewed_objectives.insert(objective.clone());
        }
        let after = self.conversation.local_estimate(fixed);
        let request = self.request();
        let report = crate::renewal::RenewalReport {
            trigger,
            role,
            objective,
            before_tokens: before,
            after_tokens: after,
            memory_tokens,
            specification_tokens,
            request_bytes: crate::provider::serialized_bytes(self.runtime().2.protocol(), &request),
            conversation: conversation.renewals.len() + 2,
            rereads: 0,
        };
        self.conversation.renewals.push(report.clone());
        self.event("renewal", json!({"report": report, "previous_messages": conversation.messages.len()}));
        self.save_memory();
        let snapshot = self.conversation.clone();
        self.save(Entry::Renewal { report: report.clone(), snapshot, partial: false });
        self.inspector.lock().unwrap().renewal(&report);
        Ok(report)
    }

    /// Records the memory in the session file.
    // piton: ExecutionReliability.drafts
    /// Keeps the file content of a call that was refused for its shape, and
    /// adds the correction to the refusal. The draft is never applied here.
    pub(super) fn keep_draft(&mut self, name: &str, input: &Value, mut refusal: ToolOutput) -> ToolOutput {
        let Some((path, content)) = crate::drafts::recognize(input) else { return refusal };
        let draft = self.reliability.drafts.keep(name, &path, &content);
        self.event("draft", json!({"id": draft.id, "path": draft.path, "lines": draft.lines(), "tool": name}));
        self.save_drafts();
        refusal.content.push_str(&format!("\n{}", crate::drafts::Drafts::correction(name, &draft)));
        refusal
    }

    pub(super) fn save_drafts(&mut self) {
        let value = serde_json::to_value(&self.reliability.drafts).unwrap_or(Value::Null);
        self.event("drafts", value);
    }

    // piton: ContextRenewal.memory
    /// Saves the operational state of the implementation in the memory,
    /// when it changed. The session records it, and a resume restores it.
    pub(super) fn save_operations(&mut self) {
        let Some(active) = self.workflow.active.as_ref() else { return };
        let objective = self.renewal.objective.clone().unwrap_or_else(|| active.handoff.summary.clone());
        let facts = self.memory_facts(&objective, &BTreeMap::new());
        let active = self.workflow.active.as_ref().expect("an implementation runs");
        let progress = &active.progress;
        let short = |k: &String| k.rsplit('#').next().unwrap_or(k).to_string();
        let mut operations = crate::memory::Operations {
            objective,
            open: active.handoff.keys().iter().map(short).collect(),
            last_action: progress.last_action.clone(),
            // A saved failure stays until a check runs again.
            failures: if facts.failures.is_empty() && progress.settlement.checks.is_empty() {
                self.memory.operations.failures.clone()
            } else {
                facts.failures.iter().map(|(_, summary, diagnostic)| (summary.clone(), diagnostic.clone(), facts.changed.clone())).collect()
            },
            patterns: progress.monitor.history.clone(),
            declarations: active.handoff.fingerprints.iter().filter_map(|(k, f)| f.clone().map(|f| (short(k), f))).collect(),
            launch: progress.procedures.get("launch").cloned(),
            capture: progress.procedures.get("capture").cloned(),
            inputs: progress.inputs.clone(),
            last_capture: progress.capture.as_ref().map(|c| (c.path.clone(), c.revision == Some(progress.settlement.revision))),
            environment: self.memory.operations.environment.clone(),
        };
        if (operations.launch.is_some() || operations.capture.is_some()) && (operations.environment.is_empty() || operations.launch != self.memory.operations.launch || operations.capture != self.memory.operations.capture) {
            operations.environment = crate::memory::environment(&self.ctx.root);
        }
        operations.bound();
        if operations != self.memory.operations {
            self.memory.operations = operations;
            self.save_memory();
        }
    }

    pub(super) fn save_memory(&mut self) {
        let value = serde_json::to_value(&self.memory).unwrap_or(Value::Null);
        self.event("memory", value);
    }

    /// Records the declaration names that the work touched, and notes a
    /// transition when most recent touches moved to another objective.
    // piton: ContextRenewal.objectives
    pub(super) fn touch(&mut self, names: Vec<String>) {
        if names.is_empty() {
            return;
        }
        let keys: Option<Vec<String>> = self.workflow.active.as_ref().map(|active| active.handoff.changed.iter().map(|(k, _)| k.clone()).chain(active.handoff.governing.iter().cloned()).chain(active.handoff.affected.iter().cloned()).collect());
        if let Some(change) = self.renewal.touch(names, keys.as_deref()) {
            self.event("objective", json!(change));
        }
    }

    /// The current objective of the implementer, for the context view. A
    /// work of one declaration has that objective. `None` is unknown.
    // piton: ContextRenewal.objectives
    pub fn current_objective(&self) -> Option<String> {
        let keys = self.workflow.active.as_ref()?.handoff.keys();
        self.renewal.objective_of(&keys)
    }

    /// Sets the objective that the implementer names. The evidence of later
    /// work can still move it.
    // piton: ContextRenewal.objectives
    pub(super) fn set_focus(&mut self, input: &Value) -> ToolOutput {
        let Some(active) = self.workflow.active.as_ref() else {
            return ToolOutput::error(crate::memory::TOOL, "a focus belongs to an implementation");
        };
        let keys = active.handoff.keys();
        let mut named: Vec<String> = input.get("declarations").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        named.extend(input.get("text").and_then(Value::as_str).map(str::to_string));
        let Some(found) = named.iter().find_map(|n| crate::renewal::resolve(&keys, n)) else {
            let groups: Vec<String> = crate::renewal::objectives(&keys).into_iter().map(|(g, _)| g).collect();
            return ToolOutput::error(crate::memory::TOOL, format!("no declaration of this work has that name. Name one in `declarations`: {}", groups.join(", ")));
        };
        if self.renewal.focus(&keys, &found) {
            self.event("objective", json!(found));
        }
        ToolOutput::ok(format!("focus: {found}"), format!("The current objective is {found}. A renewal of the context shows its specification first."))
    }

    /// Records a note of the agent in the operation memory.
    // piton: ContextRenewal.memory
    pub(super) fn take_note(&mut self, input: &Value) -> ToolOutput {
        if input.get("kind").and_then(Value::as_str) == Some("focus") {
            return self.set_focus(input);
        }
        let role = self.current_role().as_str().to_string();
        let fingerprints: BTreeMap<String, String> = self
            .workflow
            .active
            .as_ref()
            .map(|a| a.handoff.fingerprints.iter().filter_map(|(k, f)| f.clone().map(|f| (k.rsplit('#').next().unwrap_or(k).to_string(), f))).collect())
            .unwrap_or_default();
        let output = self.memory.record(&role, input, &self.ctx.root, &fingerprints);
        if !output.is_error {
            self.save_memory();
        }
        output
    }
}

/// True for the result of a command that checks the work.
pub(super) fn is_check_result(info: &crate::context::ResultInfo) -> bool {
    info.tool == "run" && info.summary.split('`').nth(1).is_some_and(crate::workflow::is_check)
}

/// True for a line that declares an item at the top level of a source file.
pub(super) fn is_signature(line: &str) -> bool {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 4 {
        return false;
    }
    let trimmed = trimmed.strip_prefix("pub(crate) ").or_else(|| trimmed.strip_prefix("pub ")).unwrap_or(trimmed);
    ["fn ", "struct ", "enum ", "trait ", "impl ", "impl<", "mod ", "type ", "async fn ", "def ", "class ", "function ", "export function ", "export class "].iter().any(|k| trimmed.starts_with(k))
}
