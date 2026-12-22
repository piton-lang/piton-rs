//! Context renewal: the harness ends a provider conversation and starts a
//! new one within the same context and operation.
//!
//! The new conversation starts with one message that the harness builds
//! from the current state: the requests of the user, the operation memory
//! and the last reply. It never replays the earlier conversation. The policy
//! is deterministic and depends on measured sizes, never on a count of calls.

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
    /// A resumed conversation is larger than the working size.
    Resume,
    /// The user asked with /renew.
    Request,
}

impl Trigger {
    pub fn describe(&self) -> String {
        match self {
            Trigger::Pressure => "a compaction could not reach the working size".into(),
            Trigger::HardLimit => "the request neared the hard limit of the window".into(),
            Trigger::Resume => "the session resumed with a large conversation".into(),
            Trigger::Request => "the user asked for it".into(),
        }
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
    /// The estimated tokens of the operation memory in the new first
    /// message.
    pub memory_tokens: u64,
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
    /// True when the session resumed since the last request.
    pub resumed: bool,
    pub requested: bool,
}

/// Decides whether the context renews now, and why.
// piton: ContextRenewal.policy
pub fn decide(budget: &Budget, situation: &Situation) -> Option<Trigger> {
    if situation.requested {
        return Some(Trigger::Request);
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
    if situation.resumed {
        return Some(Trigger::Resume);
    }
    let trial = situation.trial?;
    if urgent && budget.hard > 0 && trial >= budget.hard {
        return Some(Trigger::HardLimit);
    }
    // A compaction that cannot come near the working size leaves too
    // little room: the history that it may not touch fills the context.
    (trial > budget.working + budget.working / 4).then_some(Trigger::Pressure)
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

/// The first message of a renewed author conversation: the requests of the
/// user word for word, the latest in full.
// piton: ContextRenewal.content
pub fn author_message(header: &str, requests: &[String], memory: &str, last_reply: Option<&str>) -> String {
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
    text.push_str(memory);
    if let Some(reply) = last_reply.filter(|r| !r.trim().is_empty()) {
        text.push_str(&format!("## Your last reply\n\n{}\n", reply.trim()));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> Budget {
        Budget { working: 64_000, threshold: 128_000, hard: 120_000, share: 64_000 }
    }

    #[test]
    fn small_contexts_never_renew() {
        let s = Situation { estimate: 20_000, trial: Some(19_000), resumed: true, ..Default::default() };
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

}
