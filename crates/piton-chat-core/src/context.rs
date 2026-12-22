//! The conversation, and the context as a resource.
//!
//! Each tool result has an id (`r1`, `r2`, ...) that the model sees. The
//! store keeps the full text of each result. A result that read or changed
//! a file records the revision of the file. When a later result observes
//! the same file, the earlier result is superseded: it shows an old state.
//! The later result says so in its own text ("Supersedes r3"). Thus the
//! model knows at once, and the earlier messages do not change. A command
//! that changed a file that the agent read also supersedes the results of
//! that file.
//!
//! The history that goes to the model changes only at a compaction. Thus
//! each request starts with the last request. The provider cache stays
//! valid between compactions. A compaction is
//! deterministic and has two steps:
//!
//! 1. Superseded results, and large results before the recent turns,
//!    become short stubs. The `recall` tool shows a stubbed result again.
//!    A prune does only this step for superseded results, when they hold
//!    much of the context.
//! 2. If the context is still too large, the turns before the recent ones
//!    become one summary. The summary keeps each request of the user word
//!    for word, to a limit. It keeps the tool outcomes as the harness saw
//!    them. It marks the statements of the assistant as its own account.
//!    It names the files that changed.
//!
//! The history rules of the protocol limit a compaction. DeepSeek needs the
//! reasoning of each kept assistant message back, unchanged, when the
//! request has tools. Anthropic needs the signed thinking of the open tool
//! exchange unchanged. A compaction never edits reasoning. It removes only
//! the reasoning that the protocol lets go, and only whole blocks. When the
//! required reasoning keeps the history large, the harness renews the
//! conversation instead (see `crate::renewal`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::provider::{Block, HistoryRules, Message, Role};
use crate::usage::estimate_tokens;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultInfo {
    /// The id that the model sees, such as `r12`.
    pub rid: String,
    pub tool: String,
    /// One line that tells what the call did.
    pub summary: String,
    pub full: String,
    /// The files that the result shows, with their revisions.
    pub observed: Vec<(String, String)>,
    pub superseded_by: Option<String>,
    pub stubbed: bool,
    /// Text after the result that a stub keeps, such as scoped project
    /// instructions.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub appendix: String,
    /// The time that the tool ran, in milliseconds.
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub is_error: bool,
    /// The arguments of the call, kept here when a compaction replaced
    /// large arguments in the history with a reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
}

impl ResultInfo {
    /// The text that recall gives: the output, and the arguments of the
    /// call when a compaction replaced them.
    pub fn recall_text(&self) -> String {
        match &self.arguments {
            Some(arguments) => format!("{}\n[The arguments of the call, which the history no longer holds:]\n{arguments}", self.full),
            None => self.full.clone(),
        }
    }
}

// piton: Chat.context
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionReport {
    pub reason: String,
    /// The local estimate of the request before and after, with one
    /// estimator for both.
    pub before_tokens: u64,
    pub after_tokens: u64,
    /// Results replaced with references.
    pub stubbed: usize,
    pub summarized_messages: usize,
    /// Tool calls whose large arguments became references.
    #[serde(default)]
    pub elided_calls: usize,
    /// Guidance blocks of earlier requests that left the history.
    #[serde(default)]
    pub guidance_removed: usize,
    /// Older reasoning blocks that left whole. Older sessions used this
    /// field for shortened blocks.
    #[serde(default)]
    pub reasoning_shortened: usize,
    /// Why the compaction could not reach its target, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortfall: Option<String>,
}

impl CompactionReport {
    /// The tokens that the compaction reclaimed.
    pub fn reclaimed(&self) -> u64 {
        self.before_tokens.saturating_sub(self.after_tokens)
    }

    /// One line for the transcript.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.stubbed > 0 {
            parts.push(format!("{} results replaced with references", self.stubbed));
        }
        if self.elided_calls > 0 {
            parts.push(format!("{} call arguments replaced with references", self.elided_calls));
        }
        if self.guidance_removed > 0 {
            parts.push(format!("{} earlier guidance blocks removed", self.guidance_removed));
        }
        if self.reasoning_shortened > 0 {
            parts.push(format!("{} older reasoning blocks removed", self.reasoning_shortened));
        }
        if self.summarized_messages > 0 {
            parts.push(format!("{} messages summarized", self.summarized_messages));
        }
        let what = if parts.is_empty() { "nothing to replace".to_string() } else { parts.join(", ") };
        let tokens = |n: u64| if n >= 1000 { format!("{}k", n / 1000) } else { n.to_string() };
        match &self.shortfall {
            Some(why) => format!("compaction could not reclaim enough context ({}): ~{} → ~{} tokens, {what}; {why}", self.reason, tokens(self.before_tokens), tokens(self.after_tokens)),
            None => format!("compacted the context ({}): ~{} → ~{} tokens; {what}", self.reason, tokens(self.before_tokens), tokens(self.after_tokens)),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Conversation {
    pub messages: Vec<Message>,
    /// By tool use id.
    pub results: BTreeMap<String, ResultInfo>,
    next_rid: usize,
    /// The latest result id that observed each file.
    latest: BTreeMap<String, String>,
    /// The input tokens of the last request, as the provider reported them,
    /// and the count of messages at that request.
    reported: Option<(u64, usize)>,
    pub compactions: Vec<CompactionReport>,
    /// The files that the session changed, for summaries and `/changes`.
    pub changed_files: Vec<String>,
    /// The renewals of this context, oldest first.
    #[serde(default)]
    pub renewals: Vec<crate::renewal::RenewalReport>,
}

/// A recorded result, as the model sees it.
pub struct Recorded {
    pub rid: String,
    /// The text for the model: the id, the content, and a supersession
    /// line when the result supersedes others.
    pub text: String,
    pub superseded: Vec<String>,
}

fn rid_number(rid: &str) -> usize {
    rid.trim_start_matches('r').parse().unwrap_or(0)
}

impl Conversation {
    pub fn push(&mut self, message: Message) {
        self.messages.push(message);
    }

    /// Records a tool result.
    /// A new, empty conversation whose result ids continue after the ids
    /// of this one.
    pub fn successor(&self) -> Conversation {
        Conversation { next_rid: self.next_rid, ..Conversation::default() }
    }

    /// Continues the result ids after the ids of another conversation.
    pub fn continue_ids(&mut self, other: &Conversation) {
        self.next_rid = self.next_rid.max(other.next_rid);
    }

    pub fn record(&mut self, tool_use_id: &str, tool: &str, summary: &str, content: &str, observed: Vec<(String, String)>) -> Recorded {
        self.next_rid += 1;
        let rid = format!("r{}", self.next_rid);
        let mut superseded = Vec::new();
        let mut paths = Vec::new();
        for (path, revision) in &observed {
            self.latest.insert(path.clone(), rid.clone());
            // Each earlier result that shows another revision of the file
            // is out of date. A result with the same revision stays valid.
            let mut earlier: Vec<&mut ResultInfo> = self
                .results
                .values_mut()
                .filter(|info| info.superseded_by.is_none() && info.observed.iter().any(|(p, r)| p == path && r != revision))
                .collect();
            earlier.sort_by_key(|info| rid_number(&info.rid));
            for info in earlier {
                info.superseded_by = Some(rid.clone());
                if !superseded.contains(&info.rid) {
                    superseded.push(info.rid.clone());
                }
                if !paths.contains(path) {
                    paths.push(path.clone());
                }
            }
        }
        self.results.insert(
            tool_use_id.to_string(),
            ResultInfo {
                rid: rid.clone(),
                tool: tool.to_string(),
                summary: summary.to_string(),
                full: content.to_string(),
                observed,
                superseded_by: None,
                stubbed: false,
                appendix: String::new(),
                elapsed_ms: 0,
                is_error: false,
                arguments: None,
            },
        );
        let mut text = format!("[{rid}] {content}");
        if !superseded.is_empty() {
            text.push_str(&format!(
                "\n[Supersedes {} ({}): those results show an earlier state.]",
                superseded.join(", "),
                paths.join(", ")
            ));
        }
        Recorded { rid, text, superseded }
    }

    /// Records a result and returns only the text. For tests and callers
    /// that do not need the rest.
    pub fn record_result(&mut self, tool_use_id: &str, tool: &str, summary: &str, content: &str, observed: Vec<(String, String)>) -> String {
        self.record(tool_use_id, tool, summary, content, observed).text
    }

    /// Marks the results of files that changed outside the edit tool as
    /// superseded by `by`. Returns the ids, in order.
    pub fn invalidate(&mut self, paths: &[String], by: &str) -> Vec<String> {
        let mut out = Vec::new();
        for path in paths {
            self.latest.remove(path);
            for info in self.results.values_mut() {
                if info.superseded_by.is_none() && info.rid != by && info.observed.iter().any(|(p, _)| p == path) {
                    info.superseded_by = Some(by.to_string());
                    out.push(info.rid.clone());
                }
            }
        }
        out.sort_by_key(|rid| rid_number(rid));
        out.dedup();
        out
    }

    pub fn by_rid(&self, rid: &str) -> Option<&ResultInfo> {
        let rid = rid.trim().trim_start_matches('[').trim_end_matches(']');
        self.results.values().find(|info| info.rid == rid)
    }

    /// The latest result of each observed file, with its revision. A
    /// resume checks them against the files on disk.
    pub fn latest_observations(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        for (path, rid) in &self.latest {
            if let Some(info) = self.by_rid(rid) {
                if let Some((_, revision)) = info.observed.iter().find(|(p, _)| p == path) {
                    out.push((path.clone(), revision.clone(), rid.clone()));
                }
            }
        }
        out
    }

    /// Rebuilds the derived state from the results. This state is the next
    /// id, the latest result of each file, the supersessions and the
    /// changed files. A resume calls it, because the session file records each
    /// result once, before a later result can supersede it.
    pub fn rebuild(&mut self) {
        let mut infos: Vec<(usize, String)> = self.results.iter().map(|(id, info)| (rid_number(&info.rid), id.clone())).collect();
        infos.sort();
        self.next_rid = self.next_rid.max(infos.last().map(|(n, _)| *n).unwrap_or(0));
        let mut latest: BTreeMap<String, String> = BTreeMap::new();
        // The revisions of each file in id order. The first later result
        // that shows another revision supersedes a result.
        let mut shown: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for (_, id) in &infos {
            let (rid, observed, tool, is_error) = {
                let info = &self.results[id];
                (info.rid.clone(), info.observed.clone(), info.tool.clone(), info.is_error)
            };
            for (path, revision) in &observed {
                latest.insert(path.clone(), rid.clone());
                for (earlier, earlier_revision) in shown.entry(path.clone()).or_default().iter() {
                    if earlier_revision != revision {
                        if let Some(info) = self.results.values_mut().find(|info| &info.rid == earlier) {
                            info.superseded_by.get_or_insert_with(|| rid.clone());
                        }
                    }
                }
                shown.entry(path.clone()).or_default().push((rid.clone(), revision.clone()));
                if tool == "edit" && !is_error && !self.changed_files.contains(path) {
                    self.changed_files.push(path.clone());
                }
            }
        }
        self.latest = latest;
    }

    pub fn note_usage(&mut self, input_tokens: u64) {
        self.reported = Some((input_tokens, self.messages.len()));
    }

    /// The estimated tokens of the history: the last reported count, plus
    /// an estimate of the messages after it.
    pub fn estimate(&self, fixed: u64) -> u64 {
        match self.reported {
            Some((tokens, count)) if count <= self.messages.len() => {
                tokens + self.messages[count..].iter().map(message_tokens).sum::<u64>()
            }
            _ => fixed + self.messages.iter().map(message_tokens).sum::<u64>(),
        }
    }

    /// The estimate of the request from its text alone, the same before and
    /// after a compaction.
    pub fn local_estimate(&self, fixed: u64) -> u64 {
        fixed + self.messages.iter().map(message_tokens).sum::<u64>()
    }

    // piton: ContextInspector.tokens
    /// The largest parts of the history, with their estimated tokens.
    pub fn largest(&self, count: usize) -> Vec<(String, u64)> {
        let mut parts: Vec<(String, u64)> = Vec::new();
        for (index, message) in self.messages.iter().enumerate() {
            for block in &message.content {
                let (label, tokens) = match block {
                    Block::Text { text } => (format!("message {index}: text{}", if text.starts_with(crate::inspect::TASK_GUIDANCE) { " (task guidance)" } else { "" }), estimate_tokens(text)),
                    Block::Thinking { text, .. } => (format!("message {index}: reasoning"), estimate_tokens(text)),
                    Block::RedactedThinking { data } => (format!("message {index}: reasoning"), estimate_tokens(data)),
                    Block::ToolUse { id, name, input } => {
                        let rid = self.results.get(id).map(|r| r.rid.clone()).unwrap_or_default();
                        (format!("message {index}: {name} call {rid}"), estimate_tokens(&input.to_string()))
                    }
                    Block::ToolResult { id, content, .. } => {
                        let label = self.results.get(id).map(|r| format!("{} result {}{}", r.tool, r.rid, if r.stubbed { " (reference)" } else { "" })).unwrap_or_else(|| "result".into());
                        (format!("message {index}: {label}"), estimate_tokens(content))
                    }
                };
                parts.push((label, tokens));
            }
        }
        parts.sort_by(|a, b| b.1.cmp(&a.1));
        parts.truncate(count);
        parts
    }

    /// True when the last estimate uses a count that the provider reported.
    pub fn is_reported(&self) -> bool {
        self.reported.is_some()
    }

    /// The estimated tokens of superseded results that are not stubs yet.
    pub fn superseded_tokens(&self) -> u64 {
        self.results.values().filter(|r| r.superseded_by.is_some() && !r.stubbed).map(|r| estimate_tokens(&r.full)).sum()
    }

    /// The index of each message that a person wrote, not a tool result.
    fn turn_starts(&self) -> Vec<usize> {
        self.messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role == Role::User && m.content.iter().any(|b| matches!(b, Block::Text { .. })) && !m.content.iter().any(|b| matches!(b, Block::ToolResult { .. })))
            .map(|(i, _)| i)
            .collect()
    }

    fn stub(&mut self, superseded_only: bool, recent_from: usize) -> usize {
        let mut stubbed = 0;
        for (index, message) in self.messages.iter_mut().enumerate() {
            for block in &mut message.content {
                let Block::ToolResult { id, content, .. } = block else { continue };
                let Some(info) = self.results.get_mut(id) else { continue };
                if info.stubbed {
                    continue;
                }
                let old = !superseded_only && index < recent_from && info.full.len() > 1500;
                if info.superseded_by.is_some() || old {
                    let why = match &info.superseded_by {
                        Some(by) => format!("superseded by {by}"),
                        None => "older output".to_string(),
                    };
                    *content = format!(
                        "[{} stubbed: {} ({} bytes); {why}. Call recall with id {} to see it again.]{}",
                        info.rid,
                        info.summary,
                        info.full.len(),
                        info.rid,
                        info.appendix
                    );
                    info.stubbed = true;
                    stubbed += 1;
                }
            }
        }
        stubbed
    }

    /// Stubs superseded results only. The history changes, so signed
    /// reasoning goes too.
    pub fn prune(&mut self, fixed: u64, rules: HistoryRules) -> CompactionReport {
        let before = self.local_estimate(fixed);
        let stubbed = self.stub(true, 0);
        let removed = release_reasoning(&mut self.messages, rules);
        self.reported = None;
        let report = CompactionReport {
            reason: "superseded results held much of the context".into(),
            before_tokens: before,
            after_tokens: self.local_estimate(fixed),
            stubbed,
            summarized_messages: 0,
            elided_calls: 0,
            guidance_removed: 0,
            reasoning_shortened: removed,
            shortfall: None,
        };
        self.compactions.push(report.clone());
        report
    }

    /// Compacts the history until its local estimate reaches `target`,
    /// with one estimator before and after. The recent messages that
    /// `keep_tokens` covers stay as they are, at least `keep_turns` recent
    /// exchanges, and with `keep_first` the first message, which holds the
    /// task of an implementation or a review.
    /// The steps go from the cheapest to the deepest: superseded results,
    /// guidance of earlier requests, large arguments of calls, old large
    /// results, then a summary of the older exchanges. A tool call and its
    /// result always stay together.
    // piton: Chat.context
    #[allow(clippy::too_many_arguments)]
    pub fn compact(&mut self, fixed: u64, target: u64, keep_tokens: u64, keep_turns: usize, keep_first: bool, reason: &str, rules: HistoryRules) -> CompactionReport {
        self.compact_steps(fixed, target, keep_tokens, keep_turns, keep_first, reason, rules, true)
    }

    /// A compaction, with the summary step only when `with_summary` is true.
    /// Without it, the reductions keep each exchange: a renewal, not a
    /// summary, replaces a conversation that they cannot reduce.
    // piton: ContextRenewal.policy
    #[allow(clippy::too_many_arguments)]
    pub fn compact_steps(&mut self, fixed: u64, target: u64, keep_tokens: u64, keep_turns: usize, keep_first: bool, reason: &str, rules: HistoryRules, with_summary: bool) -> CompactionReport {
        let first_kept = usize::from(keep_first);
        let before = self.local_estimate(fixed);
        let recent_from = self.recent_from(keep_tokens, keep_turns);
        let mut report = CompactionReport { reason: reason.to_string(), before_tokens: before, after_tokens: before, stubbed: 0, summarized_messages: 0, elided_calls: 0, guidance_removed: 0, reasoning_shortened: 0, shortfall: None };
        // piton: ContextRenewal.protocols
        // Reasoning that the protocol lets go leaves whole. Required
        // reasoning stays exactly as the model wrote it.
        report.reasoning_shortened = release_reasoning(&mut self.messages, rules);
        self.reported = None;
        // Step 1: results that a later state superseded.
        report.stubbed += self.stub(true, 0);
        // Step 2: guidance of earlier requests. The summary and guidance_query
        // keep it reachable, and selection gives it again when it is needed.
        if self.local_estimate(fixed) > target {
            report.guidance_removed = self.drop_guidance(first_kept, recent_from);
        }
        // Step 3: large arguments of older calls, such as scripts and the
        // text of written files. The file and recall hold them.
        if self.local_estimate(fixed) > target {
            report.elided_calls = self.elide_arguments(recent_from);
        }
        // Step 4: older large results.
        if self.local_estimate(fixed) > target {
            report.stubbed += self.stub(false, recent_from);
        }
        // Step 5: a summary of the older exchanges. It ends before an
        // assistant message, so each call keeps its result; the first
        // message stays and holds the summary.
        let cut = (first_kept + 1..=recent_from.min(self.messages.len().saturating_sub(1))).rev().find(|i| self.messages[*i].role == Role::Assistant);
        if with_summary && self.local_estimate(fixed) > target {
            if let Some(cut) = cut {
                let mut older: Vec<Message> = self.messages.drain(first_kept..cut).collect();
                report.summarized_messages = older.len();
                // An earlier summary in the first message goes into the new one.
                let mut earlier = Vec::new();
                let first = if keep_first { &mut self.messages[0].content } else { &mut Vec::new() };
                first.retain(|b| match b {
                    Block::Text { text } if text.starts_with(SUMMARY_START) => {
                        earlier.push(Block::Text { text: text.clone() });
                        false
                    }
                    _ => true,
                });
                if !earlier.is_empty() {
                    older.insert(0, Message { role: Role::User, content: earlier });
                }
                let summary = summarize(&older, &self.results, &self.changed_files);
                if keep_first {
                    self.messages[0].content.push(Block::Text { text: summary });
                } else {
                    self.messages.insert(0, Message::user(summary));
                }
            }
        }
        report.after_tokens = self.local_estimate(fixed);
        if report.after_tokens > target {
            let first = if keep_first { self.messages.first().map(message_tokens).unwrap_or(0) } else { 0 };
            let recent: u64 = self.messages.iter().skip(recent_from.max(first_kept)).map(message_tokens).sum();
            report.shortfall = Some(format!(
                "the rest is protected: the system prompt and tools ~{fixed}, the first message ~{first}, the recent work ~{recent} tokens"
            ));
        }
        self.compactions.push(report.clone());
        report
    }

    /// The index from which messages count as recent: the last
    /// `keep_turns` exchanges at least, and the messages that fit in
    /// `keep_tokens` from the end. It starts at an assistant message when
    /// it can, so that a call and its result stay together.
    fn recent_from(&self, keep_tokens: u64, keep_turns: usize) -> usize {
        let len = self.messages.len();
        let assistants: Vec<usize> = (0..len).filter(|i| self.messages[*i].role == Role::Assistant).collect();
        let by_turns = if assistants.len() > keep_turns { assistants[assistants.len() - keep_turns] } else { 1.min(len) };
        let mut tokens = 0;
        let mut by_tokens = len;
        for index in (1..len).rev() {
            tokens += message_tokens(&self.messages[index]);
            if tokens > keep_tokens {
                break;
            }
            by_tokens = index;
        }
        let from = by_turns.min(by_tokens).max(1);
        // Start at an assistant message at or after `from`.
        (from..len).find(|i| self.messages[*i].role == Role::Assistant).unwrap_or(from)
    }

    /// Removes the guidance blocks of the messages from `from` to `until`.
    /// Returns the count.
    fn drop_guidance(&mut self, from: usize, until: usize) -> usize {
        let mut removed = 0;
        for message in self.messages.iter_mut().take(until).skip(from) {
            let before = message.content.len();
            message.content.retain(|b| !matches!(b, Block::Text { text } if crate::inspect::is_guidance(text)));
            removed += before - message.content.len();
            if message.content.is_empty() {
                message.content.push(Block::Text { text: "(guidance removed in a compaction)".into() });
            }
        }
        removed
    }

    /// Replaces the large string arguments of the calls before `until` with
    /// a reference. The result of the call keeps the arguments for recall.
    fn elide_arguments(&mut self, until: usize) -> usize {
        let mut elided = 0;
        for message in self.messages.iter_mut().take(until) {
            for block in &mut message.content {
                let Block::ToolUse { id, input, .. } = block else { continue };
                if input.to_string().len() <= ARGUMENT_LIMIT {
                    continue;
                }
                let rid = self.results.get(id).map(|r| r.rid.clone());
                let original = input.to_string();
                let reference = match &rid {
                    Some(rid) => format!("recall {rid} shows them"),
                    None => "the session log holds them".to_string(),
                };
                let changed = elide(input, &reference);
                if changed {
                    if let Some(info) = self.results.get_mut(id) {
                        info.arguments.get_or_insert(original);
                    }
                    elided += 1;
                }
            }
        }
        elided
    }

    /// Removes reasoning blocks: all of them, or only signed ones.
    pub fn strip_reasoning(&mut self, keep_unsigned: bool) {
        strip_reasoning(&mut self.messages, keep_unsigned);
        self.reported = None;
    }

    /// The estimated tokens of all reasoning in the history.
    pub fn reasoning_tokens(&self) -> u64 {
        self.messages
            .iter()
            .flat_map(|m| &m.content)
            .map(|b| match b {
                Block::Thinking { text, .. } => estimate_tokens(text),
                Block::RedactedThinking { data } => estimate_tokens(data),
                _ => 0,
            })
            .sum()
    }

    /// The estimated tokens of the reasoning that the protocol needs back
    /// unchanged. A compaction cannot reduce it.
    // piton: ContextRenewal.protocols
    pub fn required_reasoning(&self, rules: HistoryRules) -> u64 {
        let open = self.messages.iter().rposition(|m| m.role == Role::Assistant);
        self.messages
            .iter()
            .enumerate()
            .flat_map(|(i, m)| m.content.iter().map(move |b| (i, b)))
            .map(|(i, b)| match b {
                Block::Thinking { text, signature: None } if rules.exact_reasoning => estimate_tokens(text),
                Block::Thinking { text, signature: Some(_) } if rules.signed_open_turn && Some(i) == open => estimate_tokens(text),
                Block::RedactedThinking { data } if rules.signed_open_turn && Some(i) == open => estimate_tokens(data),
                _ => 0,
            })
            .sum()
    }

    /// Replaces the large string arguments of one finished call with a
    /// reference. The result keeps them for recall. Returns true when
    /// something changed.
    // piton: ContextRenewal.growth
    pub fn elide_call(&mut self, tool_use_id: &str, limit: usize) -> bool {
        let Some(rid) = self.results.get(tool_use_id).map(|r| r.rid.clone()) else { return false };
        for message in self.messages.iter_mut().rev() {
            for block in &mut message.content {
                let Block::ToolUse { id, input, .. } = block else { continue };
                if id != tool_use_id {
                    continue;
                }
                let original = input.to_string();
                if original.len() <= limit {
                    return false;
                }
                let changed = elide(input, &format!("the file or recall {rid} holds them"));
                if changed {
                    if let Some(info) = self.results.get_mut(tool_use_id) {
                        info.arguments.get_or_insert(original);
                    }
                }
                return changed;
            }
        }
        false
    }

    /// The id of an earlier result that the history still holds in full,
    /// with the same summary and the same revisions as `summary` and
    /// `observed`.
    // piton: ContextRenewal.growth
    pub fn holding(&self, tool: &str, summary: &str, observed: &[(String, String)]) -> Option<String> {
        if observed.is_empty() {
            return None;
        }
        let held: std::collections::BTreeSet<&str> = self
            .messages
            .iter()
            .flat_map(|m| &m.content)
            .filter_map(|b| if let Block::ToolResult { id, is_error: false, .. } = b { Some(id.as_str()) } else { None })
            .collect();
        self.results
            .iter()
            .filter(|(id, info)| held.contains(id.as_str()) && info.tool == tool && !info.stubbed && info.superseded_by.is_none() && !info.is_error)
            .filter(|(_, info)| info.summary == summary && info.observed == observed)
            .map(|(_, info)| info.rid.clone())
            .max_by_key(|rid| rid_number(rid))
    }

    /// The latest result in view of the same tool with the same text.
    // piton: ProgressAwareness.observation
    pub fn same_output(&self, tool: &str, full: &str) -> Option<String> {
        let held: std::collections::BTreeSet<&str> = self
            .messages
            .iter()
            .flat_map(|m| &m.content)
            .filter_map(|b| if let Block::ToolResult { id, is_error: false, .. } = b { Some(id.as_str()) } else { None })
            .collect();
        self.results
            .iter()
            .filter(|(id, info)| held.contains(id.as_str()) && info.tool == tool && !info.stubbed && info.superseded_by.is_none() && !info.is_error && info.full == full)
            .map(|(_, info)| info.rid.clone())
            .max_by_key(|rid| rid_number(rid))
    }

    /// A new conversation of the same context that starts with `message`.
    /// The results, their ids and the record of supersessions continue, so
    /// recall works and no id comes again.
    // piton: ContextRenewal.safety
    pub fn renewed(&self, message: Message) -> Conversation {
        Conversation {
            messages: vec![message],
            results: self.results.clone(),
            next_rid: self.next_rid,
            latest: self.latest.clone(),
            reported: None,
            compactions: self.compactions.clone(),
            changed_files: self.changed_files.clone(),
            renewals: self.renewals.clone(),
        }
    }

    /// The paths that the results of this conversation observed.
    pub fn observed_paths(&self) -> std::collections::BTreeSet<String> {
        self.latest.keys().cloned().collect()
    }

    /// The text of the last user request.
    pub fn last_user_text(&self) -> Option<String> {
        self.turn_starts().last().map(|i| self.messages[*i].user_text())
    }

    /// Ends a turn that a cancel or a failure stopped. Each tool call
    /// without a result gets one, so that the history stays valid.
    pub fn close_open_calls(&mut self, note: &str) {
        let Some(last) = self.messages.last() else { return };
        if last.role != Role::Assistant {
            return;
        }
        let ids: Vec<String> = last.tool_uses().iter().map(|(id, _, _)| id.to_string()).collect();
        if ids.is_empty() {
            return;
        }
        let content = ids.into_iter().map(|id| Block::ToolResult { id, content: note.to_string(), is_error: true }).collect();
        self.messages.push(Message { role: Role::User, content });
    }
}

/// The size above which the arguments of an older call become a
/// reference.
const ARGUMENT_LIMIT: usize = 2000;

/// Replaces each long string in a JSON value with a short reference.
/// Returns true when something changed.
fn elide(value: &mut serde_json::Value, reference: &str) -> bool {
    match value {
        serde_json::Value::String(text) if text.len() > 600 => {
            let lines = text.lines().count();
            let head: String = text.lines().next().unwrap_or("").chars().take(120).collect();
            *text = format!("{head} … [{} bytes, {lines} lines, replaced with a reference; {reference}]", text.len());
            true
        }
        serde_json::Value::Array(items) => items.iter_mut().fold(false, |changed, item| elide(item, reference) || changed),
        serde_json::Value::Object(map) => map.values_mut().fold(false, |changed, item| elide(item, reference) || changed),
        _ => false,
    }
}

fn message_tokens(message: &Message) -> u64 {
    message
        .content
        .iter()
        .map(|block| match block {
            Block::Text { text } | Block::Thinking { text, .. } => estimate_tokens(text),
            Block::RedactedThinking { data } => estimate_tokens(data),
            Block::ToolUse { input, .. } => estimate_tokens(&input.to_string()) + 10,
            Block::ToolResult { content, .. } => estimate_tokens(content) + 10,
        })
        .sum()
}

/// Removes the reasoning that the protocol lets go, as whole blocks: signed
/// and redacted thinking before the open exchange, and unsigned reasoning
/// that the protocol never needs. Returns the count.
fn release_reasoning(messages: &mut [Message], rules: HistoryRules) -> usize {
    let open = messages.iter().rposition(|m| m.role == Role::Assistant);
    let mut removed = 0;
    for (index, message) in messages.iter_mut().enumerate() {
        let before = message.content.len();
        message.content.retain(|block| match block {
            // It belongs to the call after it, which stays.
            Block::Thinking { .. } if block.call_signature().is_some() => true,
            Block::Thinking { signature: None, .. } => rules.exact_reasoning,
            Block::Thinking { .. } | Block::RedactedThinking { .. } => rules.signed_open_turn && Some(index) == open,
            _ => true,
        });
        removed += before - message.content.len();
        if message.content.is_empty() {
            message.content.push(Block::Text { text: "(no text)".into() });
        }
    }
    removed
}

fn strip_reasoning(messages: &mut [Message], keep_unsigned: bool) {
    for message in messages.iter_mut() {
        message.content.retain(|block| match block {
            Block::Thinking { signature: None, .. } => keep_unsigned,
            Block::Thinking { .. } | Block::RedactedThinking { .. } => false,
            _ => true,
        });
        if message.content.is_empty() {
            message.content.push(Block::Text { text: "(no text)".into() });
        }
    }
}

fn clip(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… [{} more bytes]", &text[..end], text.len() - end)
}

const SUMMARY_START: &str = "[Summary of the earlier conversation";

/// A deterministic summary of messages. It separates what the user asked,
/// what the tools showed, and what the assistant said. The assistant's
/// statements are its own account: the summary does not make them facts.
fn summarize(messages: &[Message], results: &BTreeMap<String, ResultInfo>, changed: &[String]) -> String {
    let mut out = String::from(
        "[Summary of the earlier conversation, made by the harness. User requests are kept word for word; \"Tools:\" lines are outcomes that the harness observed; \"Assistant said:\" lines are the assistant's own account and are not verified.]\n",
    );
    for message in messages {
        match message.role {
            Role::User => {
                for block in &message.content {
                    match block {
                        Block::Text { text } if text.starts_with(SUMMARY_START) => out.push_str(&format!("\n{}\n", clip(text.trim(), 6000))),
                        Block::Text { text } if text.starts_with("[Session note") => {}
                        // piton: ContextInspector.grounding
                        // Task guidance leaves the context in a compaction. The
                        // summary names it, so the agent can read it again.
                        Block::Text { text } if crate::inspect::is_guidance(text) => {
                            let names: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("## ")).filter(|n| *n != "More guidance" && (!text.starts_with(crate::deliver::CHOSEN_ITEMS) || n.ends_with(')'))).collect();
                            out.push_str(&format!("\n[Task guidance given earlier, now compacted: {}. Read it again with guidance_query when needed.]\n", names.join(", ")));
                        }
                        Block::Text { text } if !text.trim().is_empty() => out.push_str(&format!("\nUser: {}\n", clip(text.trim(), 3000))),
                        Block::ToolResult { id, content, is_error } => {
                            let line = match results.get(id) {
                                Some(info) => format!("{} {}{}", info.rid, info.summary, if *is_error { " (failed)" } else { "" }),
                                None => clip(content.lines().next().unwrap_or(""), 160),
                            };
                            out.push_str(&format!("  Tools: {line}\n"));
                            if *is_error {
                                let first = content.lines().find(|l| !l.trim().is_empty() && !l.starts_with('[')).unwrap_or("");
                                if !first.is_empty() {
                                    out.push_str(&format!("    {}\n", clip(first.trim(), 200)));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Role::Assistant => {
                let text = message.text();
                if !text.trim().is_empty() {
                    out.push_str(&format!("Assistant said: {}\n", clip(text.trim(), 1500)));
                }
            }
        }
    }
    if !changed.is_empty() {
        out.push_str(&format!("\nFiles that the edit tool changed in this session: {}\n", changed.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool_turn(conversation: &mut Conversation, id: &str, path: &str, revision: &str, size: usize) -> String {
        conversation.push(Message {
            role: Role::Assistant,
            content: vec![
                Block::Thinking { text: "t".into(), signature: Some("s".into()) },
                Block::Thinking { text: "u".into(), signature: None },
                Block::ToolUse { id: id.into(), name: "read".into(), input: json!({"path": path}) },
            ],
        });
        let text = conversation.record_result(id, "read", &format!("read {path}"), &"x".repeat(size), vec![(path.into(), revision.into())]);
        conversation.push(Message { role: Role::User, content: vec![Block::ToolResult { id: id.into(), content: text.clone(), is_error: false }] });
        text
    }

    #[test]
    fn supersession_stubs_and_summary() {
        let mut conversation = Conversation::default();
        conversation.push(Message::user("Fix the parser."));
        tool_turn(&mut conversation, "a", "src/p.rs", "1", 4000);
        let second = tool_turn(&mut conversation, "b", "src/p.rs", "2", 100);
        assert!(second.ends_with("[Supersedes r1 (src/p.rs): those results show an earlier state.]"), "{second}");
        conversation.push(Message { role: Role::Assistant, content: vec![Block::Text { text: "Done: I fixed it.".into() }] });
        assert_eq!(conversation.results["a"].superseded_by.as_deref(), Some("r2"));
        conversation.push(Message { role: Role::User, content: vec![Block::Text { text: "[Session note: x]".into() }, Block::Text { text: "Now add a test.".into() }] });
        tool_turn(&mut conversation, "c", "src/q.rs", "1", 100);

        // Step 1 only: a high target. Unsigned reasoning stays.
        let report = conversation.compact(0, u64::MAX, 0, 1, false, "test", crate::provider::history_rules("openai"));
        assert_eq!(report.stubbed, 1);
        assert_eq!(report.summarized_messages, 0);
        let Block::ToolResult { content, .. } = &conversation.messages[2].content[0] else { panic!() };
        assert!(content.starts_with("[r1 stubbed: read src/p.rs"), "{content}");
        assert_eq!(conversation.by_rid("r1").unwrap().full.len(), 4000);
        assert!(conversation.messages.iter().all(|m| !m.content.iter().any(|b| matches!(b, Block::Thinking { signature: Some(_), .. }))));
        assert!(conversation.messages.iter().any(|m| m.content.iter().any(|b| matches!(b, Block::Thinking { signature: None, .. }))));

        // Step 2: a low target summarizes the first turn.
        let report = conversation.compact(0, 1, 0, 1, true, "test", crate::provider::history_rules("anthropic"));
        assert_eq!(report.summarized_messages, 6);
        let first = conversation.messages[0].joined("\n");
        // The first message stays as it was, and holds the summary.
        assert!(first.starts_with("Fix the parser."), "{first}");
        assert!(first.contains("Assistant said: Done: I fixed it."));
        assert!(first.contains("Tools: r2 read src/p.rs"), "{first}");
        assert!(first.contains("Now add a test."));
        assert!(!first.contains("Session note: x]\nUser"), "a note is not a user request");
        assert_eq!(conversation.messages[0].role, Role::User);
    }

    #[test]
    fn rebuild_after_a_resume() {
        let mut conversation = Conversation::default();
        conversation.push(Message::user("go"));
        tool_turn(&mut conversation, "a", "src/p.rs", "1", 10);
        tool_turn(&mut conversation, "b", "src/p.rs", "2", 10);
        // A session file holds the results as they were first written.
        let mut loaded = Conversation { messages: conversation.messages.clone(), ..Conversation::default() };
        for (id, info) in &conversation.results {
            let mut info = info.clone();
            info.superseded_by = None;
            loaded.results.insert(id.clone(), info);
        }
        loaded.rebuild();
        assert_eq!(loaded.results["a"].superseded_by.as_deref(), Some("r2"));
        let next = loaded.record("c", "read", "read x", "x", vec![("x".into(), "1".into())]);
        assert_eq!(next.rid, "r3", "a resumed session never reuses an id");
        assert_eq!(loaded.invalidate(&["src/p.rs".into()], "r3"), vec!["r2"]);
        // A second read of the same revision supersedes nothing.
        let same = loaded.record("d", "read", "read x", "x", vec![("x".into(), "1".into())]);
        assert!(same.superseded.is_empty() && loaded.by_rid("r3").unwrap().superseded_by.is_none());
    }

    #[test]
    fn open_calls_get_results() {
        let mut conversation = Conversation::default();
        conversation.push(Message::user("go"));
        conversation.push(Message { role: Role::Assistant, content: vec![Block::ToolUse { id: "x".into(), name: "run".into(), input: json!({}) }] });
        conversation.close_open_calls("cancelled by the user");
        let Block::ToolResult { id, is_error, .. } = &conversation.messages[2].content[0] else { panic!() };
        assert_eq!((id.as_str(), *is_error), ("x", true));
    }
}
