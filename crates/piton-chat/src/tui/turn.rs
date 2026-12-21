//! The state of the turn that runs, and the facts of the last turn.

use std::time::Instant;

use ratatui::style::Style;

use piton_chat_core::usage::Ledger;

use super::text;
use super::transcript::{Body, ToolState, Transcript};

pub struct Busy {
    pub since: Instant,
    pub cancel: piton_source::process::Cancel,
    pub phase: String,
}

pub struct Turn {
    pub busy: Option<Busy>,
    /// Where the current turn started: the entry count, the ledger count
    /// and the time.
    pub start: (usize, usize, Instant),
    /// The ledger count at the start of the last turn.
    pub last_ledger: usize,
    /// The status of the turn from the harness, for the turn summary.
    pub status: Option<String>,
    /// The entries that follow belong to the implementer.
    pub implementing: bool,
    /// The context that runs: specification, implementation or
    /// verification.
    pub phase: String,
    /// How the last turn ended, when it did not end well.
    pub last_end: Option<(String, Style)>,
}

impl Default for Turn {
    fn default() -> Turn {
        Turn { busy: None, start: (0, 0, Instant::now()), last_ledger: 0, status: None, implementing: false, phase: String::new(), last_end: None }
    }
}

impl Turn {
    pub fn set_phase(&mut self, phase: &str) {
        if let Some(busy) = &mut self.busy {
            if busy.phase != phase {
                busy.phase = phase.to_string();
            }
        }
    }

    /// One line about the turn that ended, from facts only.
    pub fn summary(&self, transcript: &Transcript, ledger: &Ledger) -> Option<String> {
        let (first, ledger_start, since) = self.start;
        let mut spec = std::collections::BTreeSet::new();
        let mut code = std::collections::BTreeSet::new();
        // piton: ImplementationLifecycle.reporting
        // The counts of a handoff come from its records. Without the
        // workflow there are none, and the state of the calls counts.
        let (mut passed, mut failed) = (0, 0);
        let handoffs = transcript.entries.get(first..).unwrap_or(&[]).iter().any(|e| matches!(e.body, Body::Outcome(_)));
        for entry in transcript.entries.get(first..).unwrap_or(&[]) {
            if let Body::Outcome(result) = &entry.body {
                passed += result.tally.passed;
                failed += result.tally.failed;
            }
            let Body::Tools(tools) = &entry.body else { continue };
            for tool in tools {
                if tool.state == ToolState::Done {
                    for change in &tool.changes {
                        if change.path.ends_with(".pi") {
                            spec.insert(change.path.clone());
                        } else {
                            code.insert(change.path.clone());
                        }
                    }
                }
                let command = piton_chat_core::tools::arg(&tool.input, "command").unwrap_or("");
                if !handoffs && tool.name == "run" && piton_chat_core::workflow::is_check(command) {
                    match tool.state {
                        ToolState::Done => passed += 1,
                        ToolState::Failed => failed += 1,
                        _ => {}
                    }
                }
            }
        }
        let turn = Ledger { records: ledger.records.get(ledger_start..).unwrap_or(&[]).to_vec() }.totals();
        if turn.requests <= turn.failed + turn.cancelled {
            return None;
        }
        let mut parts = Vec::new();
        if let Some(status) = &self.status {
            parts.push(status.clone());
        }
        if !spec.is_empty() {
            parts.push(format!("{} changed", text::plural(spec.len(), "specification file")));
        }
        if !code.is_empty() {
            parts.push(format!("{} changed", text::plural(code.len(), "file")));
        }
        if passed + failed > 0 {
            let mut checks = Vec::new();
            if passed > 0 {
                checks.push(format!("{passed} passed"));
            }
            if failed > 0 {
                checks.push(format!("{failed} failed"));
            }
            parts.push(format!("checks {}", checks.join(", ")));
        }
        parts.push(text::plural(turn.requests, "request"));
        parts.push(text::seconds(since));
        parts.push(turn.cost_text());
        Some(parts.join(" · "))
    }
}
