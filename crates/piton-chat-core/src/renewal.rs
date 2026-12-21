//! Context renewal: the harness ends a provider conversation and starts a
//! new one within the same context and operation.
//!
//! The new conversation starts with one message that the harness builds
//! from the current state: the focused specification of the objective,
//! the operation memory and the next step. It never replays the earlier
//! conversation. The policy is deterministic and depends on measured sizes
//! and on boundaries of the work, never on a count of calls.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Why a renewal happens.
// piton: ContextRenewal.policy
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    /// The context passed the compaction threshold, and a compaction would
    /// not reach the working size.
    Pressure,
    /// A deep compaction would leave the request above the hard limit.
    HardLimit,
    /// The work moved to another objective.
    Transition(String),
    /// A correction after a review, or a repair, starts.
    Correction,
    /// A resumed conversation is larger than the working size.
    Resume,
    /// The progress monitor found a pattern that repeated after two notes.
    Monitor(String),
    /// The user asked with /renew.
    Request,
}

impl Trigger {
    pub fn describe(&self) -> String {
        match self {
            Trigger::Pressure => "a compaction could not reach the working size".into(),
            Trigger::HardLimit => "the request neared the hard limit of the window".into(),
            Trigger::Transition(objective) => format!("the work moved to {objective}"),
            Trigger::Correction => "a correction of the work started".into(),
            Trigger::Resume => "the session resumed with a large conversation".into(),
            Trigger::Monitor(pattern) => format!("the progress monitor found that {pattern}"),
            Trigger::Request => "the user asked for it".into(),
        }
    }

    /// True for a renewal at a boundary of the work, which happens at most
    /// once for each objective and never below the working size.
    pub fn at_boundary(&self) -> bool {
        matches!(self, Trigger::Transition(_) | Trigger::Correction | Trigger::Resume)
    }
}

/// The record of one renewal.
// piton: ContextRenewal.measurement
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenewalReport {
    pub trigger: Trigger,
    pub role: String,
    pub objective: String,
    /// The local estimate of the request before and after.
    pub before_tokens: u64,
    pub after_tokens: u64,
    /// The estimated tokens of the operation memory and of the
    /// specification in the new first message.
    pub memory_tokens: u64,
    pub specification_tokens: u64,
    /// The bytes of the next request as the protocol serializes it.
    pub request_bytes: usize,
    /// The count of conversations of this context, the new one included.
    pub conversation: usize,
    /// Reads after the renewal of files that the earlier conversation had
    /// read. The agent updates it.
    #[serde(default)]
    pub rereads: usize,
}

impl RenewalReport {
    /// The tokens that the renewal removed from the request.
    pub fn reclaimed(&self) -> u64 {
        self.before_tokens.saturating_sub(self.after_tokens)
    }

    /// The transcript line, such as "Refreshed working context · 248k → 31k
    /// tokens", and the objective on a second line.
    pub fn describe(&self) -> String {
        let tokens = |n: u64| if n >= 1000 { format!("{}k", n / 1000) } else { n.to_string() };
        let mut text = format!("↻ Refreshed working context · {} → {} tokens", tokens(self.before_tokens), tokens(self.after_tokens));
        if !self.objective.is_empty() {
            text.push_str(&format!("\n  Continuing {}", self.objective));
        }
        text
    }
}

// piton: ChatLimits.context
/// The most tokens from which a share of the context counts by default.
pub const SHARE: u64 = crate::limits::CONTEXT_SHARE_TOKENS;

/// The sizes that govern the working context, in estimated tokens.
// piton: ContextRenewal.budgets
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// The desired size of a request.
    pub working: u64,
    /// The high-water mark of compaction.
    pub threshold: u64,
    /// The window less the output reserve and a margin. Zero when the
    /// window is not known.
    pub hard: u64,
    /// The size from which the shares of the guidance and of the
    /// specification count.
    pub share: u64,
}

impl Budget {
    pub fn new(limits: &crate::config::Limits, window: u64, max_output: u64) -> Budget {
        let by_window = (window as f64 * limits.compact_at) as u64;
        let threshold = if limits.compact_tokens > 0 { by_window.min(limits.compact_tokens) } else { by_window };
        let threshold = if threshold == 0 { limits.compact_tokens } else { threshold };
        let hard = window.saturating_sub(max_output).saturating_sub(window / 20);
        let working = if limits.working_tokens > 0 { limits.working_tokens } else { threshold / 2 };
        // The working size never passes the threshold.
        let working = if threshold > 0 { working.min(threshold * 3 / 4) } else { working };
        // piton: ContextRenewal.budgets
        // The guidance and the specification of a task do not grow with a
        // large window.
        let share = if limits.working_tokens > 0 { working } else { (threshold * 3 / 4).min(SHARE) };
        Budget { working, threshold, hard, share }
    }

    /// The low-water mark of a compaction.
    pub fn low_water(&self) -> u64 {
        self.working.min(self.threshold / 2).max(1)
    }

    /// The share of the working size for the specification of a renewed or
    /// new implementation task, in bytes.
    pub fn specification_bytes(&self) -> usize {
        ((self.share / 8) * 4).max(8_000) as usize
    }
}

/// The state that decides a renewal before a request.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    /// The estimate of the next request.
    pub estimate: u64,
    /// The estimate after a trial compaction, when the context passed the
    /// threshold or the hard limit.
    pub trial: Option<u64>,
    /// The estimate after the last renewal of the context.
    pub last_renewal: Option<u64>,
    /// A boundary of the work, such as a transition, since the last request.
    pub boundary: Option<Trigger>,
    pub requested: bool,
}

/// Decides whether the context renews now, and why.
// piton: ContextRenewal.policy
pub fn decide(budget: &Budget, situation: &Situation) -> Option<Trigger> {
    if situation.requested {
        return Some(Trigger::Request);
    }
    // The monitor renews a context of any size: the attempts that repeat
    // are in the history.
    if let Some(Trigger::Monitor(pattern)) = &situation.boundary {
        return Some(Trigger::Monitor(pattern.clone()));
    }
    // A context below the working size never renews by itself.
    if situation.estimate < budget.working {
        return None;
    }
    let urgent = budget.hard > 0 && situation.estimate >= budget.hard;
    // After a renewal the context must grow by half the working size.
    if !urgent && situation.last_renewal.is_some_and(|after| situation.estimate < after + budget.working / 2) {
        return None;
    }
    if let Some(boundary) = &situation.boundary {
        return Some(boundary.clone());
    }
    let trial = situation.trial?;
    if urgent && budget.hard > 0 && trial >= budget.hard {
        return Some(Trigger::HardLimit);
    }
    // A compaction that cannot come near the working size leaves too
    // little room: the history that it may not touch fills the context.
    (trial > budget.working + budget.working / 4).then_some(Trigger::Pressure)
}

/// The objective of a declaration key: its top-level declaration, such as
/// `Renderer` for `spec/app.pi#Renderer.frame`.
pub fn objective_of(key: &str) -> String {
    let name = key.rsplit('#').next().unwrap_or(key);
    name.split('.').next().unwrap_or(name).to_string()
}

/// The objectives of a handoff, in the order of the task: the groups of
/// its declarations by top-level declaration.
pub fn objectives(keys: &[String]) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for key in keys {
        let objective = objective_of(key);
        match groups.iter_mut().find(|(name, _)| *name == objective) {
            Some((_, members)) => {
                if !members.contains(key) {
                    members.push(key.clone());
                }
            }
            None => groups.push((objective, vec![key.clone()])),
        }
    }
    groups
}

/// The count of recent touches that decide the objective.
pub const RECENT: usize = 8;

/// The keys of an objective: a top-level declaration, or each declaration
/// of a specification file.
pub fn members(keys: &[String], objective: &str) -> Vec<String> {
    if objective.is_empty() {
        return Vec::new();
    }
    keys.iter().filter(|k| objective_of(k) == objective || k.split_once('#').is_some_and(|(file, _)| file == objective)).cloned().collect()
}

/// The objective that most of the recent names touch: one declaration, else
/// the specification file that holds most of them. `touched` holds the
/// recent names, oldest first. Names outside the work count against it.
// piton: ContextRenewal.objectives
pub fn majority(keys: &[String], touched: &[String]) -> Option<String> {
    let recent = &touched[touched.len().saturating_sub(RECENT)..];
    let of = |label: &dyn Fn(&str) -> Option<String>| -> Option<String> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for name in recent {
            if let Some(found) = label(name) {
                *counts.entry(found).or_default() += 1;
            }
        }
        let (name, count) = counts.into_iter().max_by_key(|(_, count)| *count)?;
        (count * 2 > recent.len().max(1)).then_some(name)
    };
    let key = |name: &str| keys.iter().find(|k| objective_of(k) == objective_of(name)).cloned();
    of(&|name| key(name).map(|k| objective_of(&k))).or_else(|| of(&|name| key(name).and_then(|k| k.split_once('#').map(|(file, _)| file.to_string()))))
}

/// The objective that a name of the implementer means: a declaration, its
/// key, a property of it, or a specification file.
pub fn resolve(keys: &[String], name: &str) -> Option<String> {
    let name = name.trim().trim_matches('`');
    if keys.iter().any(|k| k.split_once('#').is_some_and(|(file, _)| file == name)) {
        return Some(name.to_string());
    }
    let objective = objective_of(name);
    keys.iter().map(|k| objective_of(k)).find(|o| o.eq_ignore_ascii_case(&objective))
}

/// The files that a call concerns.
pub fn paths_of(name: &str, input: &serde_json::Value) -> Vec<String> {
    use serde_json::Value;
    let mut out = Vec::new();
    let mut add = |value: Option<&Value>| out.extend(value.and_then(Value::as_str).map(str::to_string));
    match name {
        "read" => add(input.get("path")),
        "edit" => {
            for change in input.get("changes").and_then(Value::as_array).into_iter().flatten() {
                add(change.get("path"));
            }
        }
        _ => {}
    }
    out
}

/// The declaration that a file name shows, such as `Inspector` for
/// `src/inspector.rs`, or the first declaration of a specification file.
/// Nothing when several declarations fit.
pub fn named_by_path(keys: &[String], path: &str) -> Option<String> {
    if let Some(key) = keys.iter().find(|k| k.split_once('#').is_some_and(|(file, _)| file == path)) {
        return Some(key.clone());
    }
    let flat = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let stem = flat(std::path::Path::new(path).file_stem()?.to_str()?);
    if stem.len() < 4 {
        return None;
    }
    let mut groups: Vec<String> = keys.iter().map(|k| objective_of(k)).collect();
    groups.dedup();
    if let Some(exact) = groups.iter().find(|g| flat(g) == stem) {
        return Some(exact.clone());
    }
    let near: BTreeSet<&String> = groups.iter().filter(|g| flat(g).contains(&stem) || (g.len() >= 4 && stem.contains(&flat(g)))).collect();
    match near.into_iter().collect::<Vec<_>>().as_slice() {
        [only] => Some((*only).clone()),
        _ => None,
    }
}

/// The declaration names that a text touches: `piton: Name.prop` landmarks
/// and `#Name` keys.
pub fn touched_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(at) = line.find("piton:") {
            let rest = line[at + 6..].trim();
            let word: String = rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '#' | '/' | '-')).collect();
            let name = word.rsplit('#').next().unwrap_or(&word).to_string();
            if !name.is_empty() && name.chars().next().is_some_and(|c| c.is_uppercase()) {
                out.push(name);
            }
        }
    }
    out
}

/// The header of every renewed first message.
pub const RENEWED: &str = "[Harness: the context was renewed.";

/// The frame of a renewed first message.
pub fn header(role: &str, reason: &str, last_rid: Option<&str>) -> String {
    let recall = match last_rid {
        Some(rid) => format!(" Earlier results, up to {rid}, stay reachable with recall."),
        None => String::new(),
    };
    format!(
        "{RENEWED} The earlier conversation of the {role} ended because {reason}; this message holds the current state of the work, built from the specification, the files and the records of the harness.{recall} Your earlier reads no longer authorize an edit: read a file again before you change it.]"
    )
}

/// The first message of a renewed implementer conversation.
// piton: ContextRenewal.roles
pub fn implementation_message(header: &str, summary: &str, objectives: &[(String, Vec<String>)], current: &str, specification: &str, memory: &str, next: &str) -> String {
    let mut text = format!("{header}\n\n# Implementation task (continued)\n\n{summary}\n\n");
    if objectives.len() > 1 {
        let held = |g: &String, m: &Vec<String>| g == current || (!current.is_empty() && m.iter().any(|k| k.split_once('#').is_some_and(|(file, _)| file == current)));
        let names: Vec<String> = objectives.iter().map(|(g, m)| format!("{g} ({} declarations){}", m.len(), if held(g, m) { " — current" } else { "" })).collect();
        text.push_str(&format!("Objectives of this work: {}.\n\n", names.join(", ")));
        if current.is_empty() {
            text.push_str("The records do not show which one is current.\n\n");
        }
    }
    text.push_str(specification);
    text.push_str("\n\n");
    text.push_str(memory);
    text.push_str(&format!("## Next step\n\n{next}\n"));
    text
}

/// The first message of a renewed author conversation: the requests of the
/// user word for word, the latest in full.
// piton: ContextRenewal.roles
pub fn author_message(header: &str, requests: &[String], outcomes: &[String], memory: &str, last_reply: Option<&str>) -> String {
    let mut text = format!("{header}\n\n## Requests of the user in this session, oldest first\n\n");
    let count = requests.len();
    for (index, request) in requests.iter().enumerate() {
        let limit = if index + 1 == count { usize::MAX } else { 1500 };
        let shown = if request.len() > limit {
            let mut end = limit;
            while !request.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}… [{} more bytes]", &request[..end], request.len() - end)
        } else {
            request.clone()
        };
        text.push_str(&format!("{}. {}\n\n", index + 1, shown.trim()));
    }
    if !outcomes.is_empty() {
        text.push_str("## Outcomes of the implementation in this session\n\n");
        for outcome in outcomes {
            text.push_str(&format!("- {outcome}\n"));
        }
        text.push('\n');
    }
    text.push_str(memory);
    if let Some(reply) = last_reply.filter(|r| !r.trim().is_empty()) {
        text.push_str(&format!("## Your last reply\n\n{}\n", reply.trim()));
    }
    text
}

/// The first message of a renewed reviewer conversation: the packet of the
/// round, as it was, and the reviewer's own memory.
pub fn review_message(header: &str, packet: &str, memory: &str) -> String {
    format!("{header}\n\n{packet}\n\n{memory}## Next step\n\nContinue the review from the state above, and end it with submit_review.\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> Budget {
        Budget { working: 64_000, threshold: 128_000, hard: 120_000, share: 64_000 }
    }

    #[test]
    fn small_contexts_never_renew() {
        let s = Situation { estimate: 20_000, trial: Some(19_000), boundary: Some(Trigger::Correction), ..Default::default() };
        assert_eq!(decide(&budget(), &s), None);
    }

    #[test]
    fn pressure_needs_an_ineffective_trial() {
        let ok = Situation { estimate: 130_000, trial: Some(60_000), ..Default::default() };
        assert_eq!(decide(&budget(), &ok), None);
        let stuck = Situation { estimate: 130_000, trial: Some(110_000), ..Default::default() };
        assert_eq!(decide(&budget(), &stuck), Some(Trigger::Pressure));
        // Hysteresis: no second renewal before the context grows.
        let again = Situation { estimate: 80_000, trial: Some(79_000), last_renewal: Some(30_000), ..Default::default() };
        assert_eq!(decide(&budget(), &again), None);
    }

    #[test]
    fn objectives_follow_recent_landmarks() {
        let keys = vec!["a.pi#Document.model".to_string(), "a.pi#Renderer.frame".into(), "a.pi#Renderer.blur".into()];
        let groups = objectives(&keys);
        assert_eq!(groups.len(), 2);
        assert_eq!(majority(&keys, &[]), None, "no evidence is no objective");
        let touched = touched_names("// piton: Renderer.frame\nx\n// piton: Renderer.blur\n// piton: Document");
        assert_eq!(majority(&keys, &touched), Some("Renderer".into()));
        // Several declarations of one file share its area.
        let keys: Vec<String> = ["A", "B", "C"].iter().map(|n| format!("spec/inspector.pi#{n}")).chain(["spec/play.pi#Clock".into()]).collect();
        let touched: Vec<String> = ["A", "B", "C", "Clock"].iter().map(|n| n.to_string()).collect();
        assert_eq!(majority(&keys, &touched), Some("spec/inspector.pi".into()));
        assert_eq!(members(&keys, "spec/inspector.pi").len(), 3);
        assert_eq!(named_by_path(&keys, "src/clock.rs"), Some("Clock".into()));
        assert_eq!(named_by_path(&keys, "src/main.rs"), None);
    }
}
