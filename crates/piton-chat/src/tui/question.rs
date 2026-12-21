//! The permission question that waits for the user.

use std::time::Instant;

use tokio::sync::oneshot;

use piton_chat_core::permissions::{Action, Answer, Mode};

/// The action, the reason of auto mode, and the channel of the answer.
pub type Pending = (Action, Option<String>, oneshot::Sender<Answer>);

#[derive(Default)]
pub struct Question {
    /// The question that waits.
    pub pending: Option<Pending>,
    /// When the question that waits arrived.
    pub since: Option<Instant>,
    /// The first press of f in a permission question.
    pub full_asked: bool,
}

impl Question {
    /// The modes that the question offers when the session is in `mode`.
    /// The question offers a mode only when it can change the decision.
    pub fn offered_modes(&self, mode: &str) -> Vec<Mode> {
        let Some((action, _, _)) = &self.pending else { return Vec::new() };
        offered(action, Mode::parse(mode).unwrap_or(Mode::Ask))
    }
}

fn offered(action: &Action, current: Mode) -> Vec<Mode> {
    // Auto changes the decision only of these actions. Full permits all.
    let auto = matches!(action, Action::Run { .. } | Action::Read { sensitive: false, .. } | Action::Acknowledge | Action::Repair { .. });
    [Mode::Auto, Mode::Full].into_iter().filter(|mode| mode.rank() > current.rank() && (auto || *mode == Mode::Full)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_shows_only_when_it_changes_the_decision() {
        assert!(Question::default().offered_modes("ask").is_empty());
        assert_eq!(offered(&Action::Acknowledge, Mode::Ask), vec![Mode::Auto, Mode::Full]);
        assert_eq!(offered(&Action::Acknowledge, Mode::Auto), vec![Mode::Full]);
        assert!(offered(&Action::Acknowledge, Mode::Full).is_empty());
    }
}
