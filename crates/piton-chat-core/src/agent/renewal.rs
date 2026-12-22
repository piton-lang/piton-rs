//! The renewal of the context, the operation memory and the drafts.

use super::*;

/// The renewals and compactions of the context.
#[derive(Default)]
pub(super) struct RenewalState {
    /// True after a resume, until the next request.
    pub(super) resumed: bool,
    /// Files that a conversation read before its renewal. A read of one of
    /// them after the renewal counts as a reread.
    pub(super) reread_watch: std::collections::BTreeSet<String>,
    /// The local estimate after the last compaction, and whether it left
    /// too little room. An ineffective compaction does not repeat until the
    /// context grows.
    pub(super) last_compaction: Option<(u64, bool)>,
    /// The superseded tokens at the last pruning that gained nothing.
    pub(super) zero_prune: Option<u64>,
}

impl RenewalState {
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

    /// The facts of the harness for a renewed conversation: the changed
    /// files and the last failures that no later call resolved.
    // piton: ContextRenewal.memory
    pub(super) fn memory_facts(&self) -> crate::memory::Facts {
        let number = |r: &str| r.trim_start_matches('r').parse::<u64>().unwrap_or(0);
        let results = &self.conversation.results;
        let resolved = |failure: &crate::context::ResultInfo| results.values().any(|later| resolves(failure, later));
        let mut failures: Vec<&crate::context::ResultInfo> = results.values().filter(|r| r.is_error && r.tool == "run" && r.superseded_by.is_none() && !resolved(r)).collect();
        failures.sort_by_key(|r| std::cmp::Reverse(number(&r.rid)));
        crate::memory::Facts {
            changed: self.conversation.changed_files.iter().map(|p| (p.clone(), crate::memory::revision_of(&self.ctx.root, p))).collect(),
            failures: failures.into_iter().take(3).map(|f| (f.rid.clone(), f.summary.clone(), super::dispatch::diagnostic(&f.full))).collect(),
        }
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

    /// Renews the conversation: a new one starts from the current state of
    /// the work. The earlier conversation stays in the session file and its
    /// results stay reachable.
    // piton: ContextRenewal
    pub async fn renew(&mut self, trigger: crate::renewal::Trigger) -> Result<crate::renewal::RenewalReport, String> {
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
        let mut memory = self.memory.render(&role, &self.memory_facts(), &self.ctx.root, &fingerprints);
        // piton: ExecutionReliability.drafts
        for draft in &self.reliability.drafts.drafts {
            memory.push_str(&format!("Unfinished draft: {}.\n\n", draft.describe()));
        }
        let last_reply = self.conversation.messages.iter().rev().find(|m| m.role == Role::Assistant).map(|m| m.text());
        let mut text = crate::renewal::author_message(&header, &self.memory.requests, &memory, last_reply.as_deref());
        let objective = self.memory.requests.last().map(|r| r.lines().next().unwrap_or("").chars().take(80).collect::<String>()).unwrap_or_default();
        let pending = self.pending_material();
        if !pending.trim().is_empty() {
            text.push_str(&format!("\n## The results and messages that arrived last\n\n{pending}"));
        }
        // piton: ContextRenewal.policy
        // A renewal that would not make the context smaller does not happen,
        // unless the user asked for it.
        let memory_tokens = usage::estimate_tokens(&text);
        if trigger != crate::renewal::Trigger::Request && fixed + memory_tokens >= before {
            return Err("a renewal would not make the context smaller".into());
        }
        let read_before = self.conversation.observed_paths();
        let renewed = self.conversation.renewed(Message::user(text));
        let conversation = std::mem::replace(&mut self.conversation, renewed);
        // piton: ContextRenewal.safety
        // Reads of the earlier conversation no longer authorize an edit.
        self.ctx.seen.lock().unwrap().clear();
        self.ctx.partial.lock().unwrap().clear();
        self.renewal.reread_watch = read_before;
        self.memory.drop_stale(&role, &self.ctx.root, &fingerprints);
        self.renewal.last_compaction = None;
        let after = self.conversation.local_estimate(fixed);
        let request = self.request();
        let report = crate::renewal::RenewalReport {
            trigger,
            role,
            objective,
            before_tokens: before,
            after_tokens: after,
            memory_tokens,
            request_bytes: crate::provider::serialized_bytes(self.provider.protocol(), &request),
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

    /// Records the memory in the session file.
    pub(super) fn save_memory(&mut self) {
        let value = serde_json::to_value(&self.memory).unwrap_or(Value::Null);
        self.event("memory", value);
    }

    /// Records a note of the agent in the operation memory.
    // piton: ContextRenewal.memory
    pub(super) async fn take_note(&mut self, input: &Value) -> ToolOutput {
        let role = self.current_role().as_str().to_string();
        let fingerprints = if input.get("declarations").is_some() { self.fingerprints().await } else { BTreeMap::new() };
        let output = self.memory.record(&role, input, &self.ctx.root, &fingerprints);
        if !output.is_error {
            self.save_memory();
        }
        output
    }
}
