//! The values of the agent that the interface reads without the lock of
//! the agent, and the channels that carry the work back to the loop.

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{mpsc, Mutex};

use piton_chat_core::agent::{Agent, AgentEvent};
use piton_chat_core::setup;
use piton_chat_core::usage::Ledger;

use super::question::Pending;
use super::{Background, Done, Snapshot};

/// Copies of the state of the agent. The input path reads them, so the
/// keys never wait for the lock of a running turn.
pub struct Shared {
    pub options: setup::Options,
    pub root: PathBuf,
    pub ctx: Arc<piton_chat_core::tools::ToolContext>,
    /// The messages for the turn that runs. The agent shares the list and
    /// takes them at a tool boundary.
    pub steer: Arc<std::sync::Mutex<Vec<String>>>,
    /// Changes of settings for the running turn.
    pub live: piton_chat_core::live::Queue,
    /// The setting state that the agent published last.
    pub published: Arc<std::sync::Mutex<Option<piton_chat_core::live::Published>>>,
    /// The state that the agent records at each request.
    pub inspector: piton_chat_core::inspect::Handle,
    /// The configuration of the user file, for the management views. The
    /// agent has its own copy; it changes only between turns.
    pub config: piton_chat_core::config::Config,
    pub snapshot: Snapshot,
    pub ledger: Ledger,
}

impl Shared {
    pub fn new(agent: &Agent, options: setup::Options) -> Shared {
        Shared {
            options,
            root: agent.ctx.root.clone(),
            ctx: agent.ctx.clone(),
            steer: agent.steer.clone(),
            live: agent.live.clone(),
            published: agent.published.clone(),
            inspector: agent.inspector.clone(),
            config: agent.config.clone(),
            snapshot: Snapshot::of(agent),
            ledger: agent.ledger.clone(),
        }
    }

    /// Reads the values again, after the agent changed.
    pub fn cache(&mut self, agent: &Agent) {
        self.inspector = agent.inspector.clone();
        self.root = agent.ctx.root.clone();
        self.ctx = agent.ctx.clone();
        self.steer = agent.steer.clone();
        self.live = agent.live.clone();
        self.published = agent.published.clone();
        agent.publish();
        self.config = agent.config.clone();
        self.snapshot = Snapshot::of(agent);
        self.ledger = agent.ledger.clone();
    }

    /// The messages that wait for the running turn.
    pub fn queued(&self) -> Vec<String> {
        self.steer.lock().map(|q| q.clone()).unwrap_or_default()
    }

    // piton: Chat.interface
    /// Queues a change of a setting for the running turn.
    pub fn queue_change(&self, change: piton_chat_core::live::Change) {
        if let Ok(mut queue) = self.live.lock() {
            queue.push(change);
        }
    }

    /// The setting state for a view: from the agent between turns, else
    /// as the agent published it, with the queued changes on top.
    pub fn view_state(&self, agent: &Mutex<Agent>) -> Option<piton_chat_core::live::Published> {
        if let Ok(agent) = agent.try_lock() {
            agent.publish();
        }
        let mut state = self.published.lock().ok()?.clone()?;
        for change in self.live.lock().map(|q| q.clone()).unwrap_or_default() {
            use piton_chat_core::live::Change;
            match change {
                Change::Mode(mode) => state.mode = mode,
                Change::Review(mode) => state.config.harness.review.mode = Some(mode),
                Change::Budget(budget) => state.config.limits.max_cost = budget,
                Change::Reasoning(choice) => state.reasoning = choice,
                Change::Settings(config) => {
                    state.config.limits = config.limits.clone();
                    state.config.deny_read = config.deny_read.clone();
                }
                _ => {}
            }
        }
        Some(state)
    }
}

/// The senders of the channels that the loop reads.
pub struct Channels {
    pub events: mpsc::UnboundedSender<AgentEvent>,
    pub approvals: mpsc::UnboundedSender<Pending>,
    pub done: mpsc::UnboundedSender<Done>,
    pub background: mpsc::UnboundedSender<Background>,
}
