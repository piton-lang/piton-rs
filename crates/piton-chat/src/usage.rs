//! The usage and the cost.
//!
//! Each model request gives one record. A count that the provider did not
//! report is `None`, and an estimate is marked as an estimate. A model
//! without a price has an unknown cost. The total then says that it is
//! not complete. It never shows the unknown part as zero.

use serde::{Deserialize, Serialize};

use crate::config::Pricing;
use crate::provider::Usage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub model: String,
    pub usage: Usage,
    /// True when the counts are estimates, for example of a cancelled
    /// request that the provider did not report.
    pub estimated: bool,
    pub outcome: Outcome,
    pub elapsed_ms: u64,
    /// The time to the first event, in milliseconds.
    pub first_event_ms: Option<u64>,
    /// The cost in US dollars, or `None` when the price is unknown.
    pub cost: Option<f64>,
    /// The role of the request: `author`, `implementer` or `reviewer`.
    /// Older sessions have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The number of the handoff whose context made the request.
    // piton: ExecutionRecord.usage
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<usize>,
}

/// The cost of a usage at a price. Cache counts without a cache price use
/// the input price, which is the price without a cache.
pub fn cost(usage: &Usage, pricing: Option<&Pricing>) -> Option<f64> {
    let pricing = pricing?;
    let million = 1_000_000.0;
    let input = usage.input.unwrap_or(0) as f64 * pricing.input;
    let output = usage.output.unwrap_or(0) as f64 * pricing.output;
    let read = usage.cache_read.unwrap_or(0) as f64 * pricing.cache_read.unwrap_or(pricing.input);
    let write = usage.cache_write.unwrap_or(0) as f64 * pricing.cache_write.unwrap_or(pricing.input);
    Some((input + output + read + write) / million)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Ledger {
    pub records: Vec<Record>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Totals {
    pub requests: usize,
    pub cancelled: usize,
    pub failed: usize,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
    /// The sum of the known costs.
    pub known_cost: f64,
    /// The count of requests whose cost is unknown.
    pub unknown_cost: usize,
    pub estimated: usize,
    pub elapsed_ms: u64,
}

impl Ledger {
    pub fn push(&mut self, record: Record) {
        self.records.push(record);
    }

    pub fn totals(&self) -> Totals {
        Self::sum(self.records.iter())
    }

    /// The totals of each role, in the order author, implementer,
    /// reviewer. Records without a role count as `other`.
    // piton: Chat.usage
    pub fn by_role(&self) -> Vec<(String, Totals)> {
        let mut out = Vec::new();
        let mut roles = vec!["author", "request brief", "topic research", "brief check", "strategies", "strategy assessment", "implementer", "reviewer", "permission review", "guidance selection", "other"];
        // A role that this list does not name has its own line too.
        for role in self.records.iter().filter_map(|r| r.role.as_deref()) {
            if !roles.contains(&role) {
                roles.push(role);
            }
        }
        for role in roles {
            let records: Vec<&Record> = self.records.iter().filter(|r| r.role.as_deref().unwrap_or("other") == role).collect();
            if !records.is_empty() {
                out.push((role.to_string(), Self::sum(records.into_iter())));
            }
        }
        out
    }

    /// The totals of the records of one handoff.
    pub fn of_handoff(&self, handoff: usize) -> Totals {
        Self::sum(self.records.iter().filter(|r| r.handoff == Some(handoff)))
    }

    fn sum<'a>(records: impl Iterator<Item = &'a Record>) -> Totals {
        let mut totals = Totals::default();
        for record in records {
            totals.requests += 1;
            match record.outcome {
                Outcome::Cancelled => totals.cancelled += 1,
                Outcome::Failed => totals.failed += 1,
                Outcome::Completed => {}
            }
            totals.input += record.usage.input.unwrap_or(0);
            totals.output += record.usage.output.unwrap_or(0);
            totals.cache_read += record.usage.cache_read.unwrap_or(0);
            totals.cache_write += record.usage.cache_write.unwrap_or(0);
            totals.reasoning += record.usage.reasoning.unwrap_or(0);
            totals.elapsed_ms += record.elapsed_ms;
            if record.estimated {
                totals.estimated += 1;
            }
            match record.cost {
                Some(cost) => totals.known_cost += cost,
                None if record.usage.is_reported() || record.estimated => totals.unknown_cost += 1,
                None => {}
            }
        }
        totals
    }
}

impl Totals {
    /// The cost as text: `$0.0123`, or `≥ $0.0123 (2 requests of unknown
    /// cost)`. A request has an unknown cost when the model has no price.
    /// It also has an unknown cost when the provider reported no usage.
    pub fn cost_text(&self) -> String {
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        match self.unknown_cost {
            0 => format!("${:.4}", self.known_cost),
            n if self.requests > n => format!("≥ ${:.4} ({n} request{} of unknown cost)", self.known_cost, plural(n)),
            n => format!("unknown ({n} request{} of unknown cost)", plural(n)),
        }
    }

    /// The part of the input that came from the cache, when any cache
    /// count was reported.
    pub fn cache_ratio(&self) -> Option<f64> {
        let all = self.input + self.cache_read + self.cache_write;
        (self.cache_read + self.cache_write > 0 && all > 0).then(|| self.cache_read as f64 / all as f64)
    }

    pub fn report(&self) -> String {
        let mut lines = vec![format!(
            "{} request{} ({} cancelled, {} failed), {:.1}s of model time",
            self.requests,
            if self.requests == 1 { "" } else { "s" },
            self.cancelled,
            self.failed,
            self.elapsed_ms as f64 / 1000.0
        )];
        lines.push(format!(
            "input {} · cache read {} · cache write {} · output {}{}",
            self.input,
            self.cache_read,
            self.cache_write,
            self.output,
            if self.reasoning > 0 { format!(" (reasoning {})", self.reasoning) } else { String::new() }
        ));
        if let Some(ratio) = self.cache_ratio() {
            lines.push(format!("cache hit {:.0}% of input", ratio * 100.0));
        } else {
            lines.push("cache: the provider reported no cache counts".into());
        }
        if self.estimated > 0 {
            lines.push(format!("{} request(s) have estimated counts", self.estimated));
        }
        lines.push(format!("cost {}", self.cost_text()));
        lines.join("\n")
    }
}

/// A rough count of tokens in text: one for each four bytes. It is used
/// only to decide when to compact, and it is never shown as a reported
/// count.
pub fn estimate_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_price_is_not_zero() {
        let pricing = Pricing { input: 4.0, output: 20.0, cache_read: Some(0.2), cache_write: Some(5.0) };
        let usage = Usage { input: Some(1000), output: Some(500), cache_read: Some(100_000), cache_write: Some(2000), reasoning: None };
        let priced = cost(&usage, Some(&pricing)).unwrap();
        assert!((priced - (0.004 + 0.01 + 0.02 + 0.01)).abs() < 1e-9, "{priced}");
        let mut ledger = Ledger::default();
        let record = |cost, outcome| Record { model: "m".into(), usage: usage.clone(), estimated: false, outcome, elapsed_ms: 10, first_event_ms: None, cost, role: None, handoff: None };
        ledger.push(record(Some(priced), Outcome::Completed));
        ledger.push(record(None, Outcome::Cancelled));
        let totals = ledger.totals();
        assert_eq!(totals.unknown_cost, 1);
        assert_eq!(totals.cancelled, 1);
        assert!(totals.cost_text().starts_with("≥ $0.0440"), "{}", totals.cost_text());
        let mut empty = Ledger::default();
        empty.push(record(None, Outcome::Completed));
        assert!(empty.totals().cost_text().starts_with("unknown"));
    }
}
