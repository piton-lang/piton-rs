//! Changes of the session settings while a turn runs.
//!
//! piton: Chat.interface
//!
//! The running turn holds the agent. The interface puts each change of a
//! setting into a shared queue, and the agent applies the queue at its next
//! step: before a request and before a permission check. The agent also
//! publishes the state that the setting views show, so that they open
//! during a turn.

use std::sync::{Arc, Mutex};

use crate::agent::LastRequest;
use crate::config::{Config, ModelConfig};
use crate::inference::Settings;
use crate::permissions::Mode;
use crate::profile::ReasoningChoice;

/// One change of a setting.
#[derive(Debug, Clone)]
pub enum Change {
    Mode(Mode),
    Reasoning(ReasoningChoice),
    Review(crate::review::Mode),
    ReviewNext(crate::review::Mode),
    /// The cost budget in US dollars. None removes it.
    Budget(Option<f64>),
    ClearBrief,
    /// The user ended the work and wants the report.
    Report,
    /// Only the specification is written: on or off.
    SpecOnly(bool),
    /// The user file changed: limits, permissions and review apply.
    Settings(Box<Config>),
    /// What the provider says that a configured model holds, in tokens.
    Window(String, u64),
}

/// The queue of changes, shared by the interface and the agent.
pub type Queue = Arc<Mutex<Vec<Change>>>;

/// The state that the setting views show, as the agent published it last.
#[derive(Debug, Clone)]
pub struct Published {
    pub model_name: String,
    pub model: ModelConfig,
    pub settings: Settings,
    pub reasoning: ReasoningChoice,
    pub config: Config,
    pub last: LastRequest,
    pub estimate: u64,
    pub review: (crate::review::Mode, String),
    pub rounds: usize,
    pub reviewer: (String, ModelConfig),
    pub outcomes: Vec<(crate::workflow::Handoff, crate::workflow::Outcome)>,
    /// The count of tool results and their time in milliseconds.
    pub results: (usize, u64),
    pub web: Option<String>,
    pub policy: String,
    pub mode: Mode,
}

impl Published {
    pub fn estimate(&self) -> u64 {
        self.estimate
    }

    pub fn review_mode(&self) -> (crate::review::Mode, String) {
        self.review.clone()
    }

    pub fn review_rounds(&self) -> usize {
        self.rounds
    }
}
