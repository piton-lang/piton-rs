//! The changes of settings during a session: the live queue, the
//! published state and the access mode.

use super::*;

impl Agent {
    // piton: Chat.interface
    /// Applies the changes that the interface queued during a turn. The
    /// model learns each one with the next tool results.
    pub fn apply_live(&mut self) {
        let changes: Vec<crate::live::Change> = std::mem::take(&mut *self.live.lock().unwrap());
        if changes.is_empty() {
            return;
        }
        use crate::live::Change;
        for change in changes {
            match change {
                Change::Mode(mode) => {
                    self.set_mode(mode);
                    // set_mode adds a note for the next user message; in a
                    // turn it goes with the next results.
                    if let Some(note) = self.turn.notes.pop() {
                        self.turn.live_notes.push(note);
                    }
                }
                Change::Reasoning(choice) => {
                    self.set_reasoning(choice);
                }
                Change::Budget(budget) => {
                    self.config.limits.max_cost = budget;
                    self.event("budget", json!(budget));
                }
                Change::Window(name, context) => self.set_window(&name, context),
                Change::Settings(config) => {
                    self.config.limits = config.limits.clone();
                    self.config.allow_commands = config.allow_commands.clone();
                    self.config.allow_groups = config.allow_groups.clone();
                    self.config.deny_read = config.deny_read.clone();
                    self.policy.allow_commands = config.allow_commands.clone();
                    self.policy.groups = config.allow_groups.clone();
                    self.policy.deny_read = config.deny_read.clone();
                    *self.ctx.import.hidden.lock().unwrap() = config.deny_read.clone();
                    *self.ctx.import.judge.lock().unwrap() = config.judge_in_use();
                    self.config.allow_paths = config.allow_paths.clone();
                    self.config.allow_sites = config.allow_sites.clone();
                    self.config.allow_actions = config.allow_actions.clone();
                    self.policy.allow_paths = config.allow_paths.clone();
                    self.policy.allow_sites = config.allow_sites.clone();
                    self.policy.allow_actions = config.allow_actions.clone();
                    self.event("settings", json!("applied during the turn"));
                }
            }
        }
        self.publish();
    }

    /// Publishes the state that the setting views show.
    pub fn publish(&self) {
        *self.published.lock().unwrap() = Some(self.published_state());
    }

    /// The state that the setting views show, now.
    pub fn published_state(&self) -> crate::live::Published {
        crate::live::Published {
            model_name: self.model_name.clone(),
            model: self.model.clone(),
            settings: self.settings.clone(),
            reasoning: self.reasoning.clone(),
            config: self.config.clone(),
            last: self.last.clone(),
            estimate: self.estimate(),
            results: (self.conversation.results.len(), self.conversation.results.values().map(|r| r.elapsed_ms).sum()),
            web: self.ctx.web.usage().text(),
            policy: self.policy.describe(),
            mode: self.policy.mode,
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.policy.set_mode(mode);
        if let Some(file) = &self.approval.mode_file {
            let kept = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, mode.as_str()));
            if let Err(error) = kept {
                self.event("mode not remembered", json!(error.to_string()));
            }
        }
        self.turn.notes.push(format!("Session note: the user changed the permission mode to {}. {}", mode.as_str(), mode_text(mode, self.spec_first())));
        self.event("mode", json!(mode.as_str()));
    }
}
