//! The commit at the end of each round that changes files.

use super::*;

/// The git facts of the rounds of a session.
#[derive(Debug, Default)]
pub struct RoundHistory {
    /// True when the project is in a git repository. Without one, Piton
    /// Chat answers questions and writes nothing.
    pub repository: bool,
    /// True after this round made sure that the state is on disk.
    pub(super) kept: bool,
}

/// The refusal of a write outside a git repository.
// piton: ImplementationLifecycle.state
pub const NO_REPOSITORY: &str = "This directory is not in a git repository, so Piton Chat answers questions here and writes nothing. Tell the user that git init starts a repository, and answer the question without a change.";

impl Agent {
    /// True for a call that would write in the project: an edit, a command
    /// or an import step.
    // piton: ImplementationLifecycle.state
    pub(super) fn writes(&self, name: &str) -> bool {
        if [crate::import::UPDATE, crate::import::ADOPT].contains(&name) {
            return true;
        }
        name != crate::memory::TOOL && self.registry.get(name).is_some_and(|tool| !tool.read_only())
    }

    /// The state of the files at the start of a round, or `None` outside a
    /// repository.
    pub(super) async fn round_start(&mut self) -> Option<crate::history::Tree> {
        let root = self.ctx.root.clone();
        self.history.kept = false;
        let (repository, tree) = tokio::task::spawn_blocking(move || {
            let repository = crate::history::repository(&root);
            (repository, repository.then(|| crate::history::Tree::now(&root)).flatten())
        })
        .await
        .unwrap_or((false, None));
        self.history.repository = repository;
        tree
    }

    /// Commits the files that the round changed. A note says why a round
    /// with changes has no commit.
    // piton: ImplementationLifecycle.history
    pub(super) async fn commit_round(&mut self, request: &str, before: Option<crate::history::Tree>, events: &UnboundedSender<AgentEvent>) {
        let Some(before) = before else { return };
        let root = self.ctx.root.clone();
        let timeout = std::time::Duration::from_secs(self.ctx.command_timeout.max(1));
        let subject = crate::history::subject(request);
        let result = tokio::task::spawn_blocking(move || {
            let after = crate::history::Tree::now(&root)?;
            let (paths, shared) = crate::history::round(&before, &after);
            if paths.is_empty() {
                return None;
            }
            let mut trailers = Vec::new();
            if paths.iter().any(|p| crate::history::is_specification(p)) {
                trailers.push(crate::history::SPECIFICATION);
            }
            let message = crate::history::message(&subject, &shared, &trailers);
            Some(match crate::history::commit(&root, &paths, &message, timeout) {
                Ok(id) => Ok((paths, id, trailers.first().map(|t| t.to_string()))),
                Err(why) => Err((paths, why)),
            })
        })
        .await
        .ok()
        .flatten();
        match result {
            None => {}
            Some(Ok((paths, id, kind))) => {
                self.event("commit", json!({"commit": id, "files": paths, "kind": kind}));
            }
            Some(Err((paths, why))) => {
                self.event("commit", json!({"commit": Value::Null, "files": paths, "reason": why}));
                let _ = events.send(AgentEvent::Notice(format!("The changes of this round stay uncommitted ({} file{}): {why}.", paths.len(), if paths.len() == 1 { "" } else { "s" })));
            }
        }
    }
}
