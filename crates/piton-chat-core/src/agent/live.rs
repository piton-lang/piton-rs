//! The changes of settings during a session: the live queue, the
//! published state, the modes and the end of the work.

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
                Change::Review(mode) => {
                    self.config.harness.review.mode = Some(mode);
                    self.write_manifest();
                }
                Change::ReviewNext(mode) => self.workflow.review_next = Some(mode),
                Change::Budget(budget) => {
                    self.config.limits.max_cost = budget;
                    self.event("budget", json!(budget));
                }
                Change::ClearBrief => {
                    self.set_brief(None);
                    self.turn.live_notes.push("Session note: the user cleared the execution brief.".into());
                }
                Change::Report => self.end_work(),
                Change::SpecOnly(on) => {
                    let implementing = self.workflow.implementing();
                    if self.set_spec_only(on).is_ok() && !implementing {
                        let note = if on { self.spec_only_note() } else { self.turn.notes.pop() };
                        self.turn.live_notes.extend(note);
                    }
                }
                Change::Window(name, context) => self.set_window(&name, context),
                Change::Settings(config) => {
                    self.config.limits = config.limits.clone();
                    self.config.harness.review = config.harness.review.clone();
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
                    self.config.confirm_repairs = config.confirm_repairs;
                    self.policy.allow_paths = config.allow_paths.clone();
                    self.policy.allow_sites = config.allow_sites.clone();
                    self.policy.allow_actions = config.allow_actions.clone();
                    self.policy.confirm_repairs = config.confirm_repairs;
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
            review: self.review_mode(),
            rounds: self.review_rounds(),
            reviewer: self.role_model(crate::guidance::Role::Reviewer),
            outcomes: self.workflow.outcomes.clone(),
            results: (self.conversation.results.len(), self.conversation.results.values().map(|r| r.elapsed_ms).sum()),
            web: self.ctx.web.usage().text(),
            policy: self.policy.describe(),
            mode: self.policy.mode,
        }
    }

    // piton: SpecificationOnlyMode.control
    /// Turns the spec-only mode on or off. The session keeps the choice.
    pub fn set_spec_only(&mut self, on: bool) -> Result<(), String> {
        if on && !self.spec_first() {
            return Err("This profile has no specification-first workflow, so spec-only mode does not apply.".into());
        }
        if !on && !self.spec.implementation && self.spec_first() {
            return Err(crate::workflow::UNAVAILABLE.into());
        }
        if self.spec_only == on {
            return Ok(());
        }
        self.apply_spec_only(on);
        if !on {
            self.turn.notes.push("Session note: the user turned spec-only mode off. An implementation can start when the user asks for it".into());
        }
        self.event("spec_only", json!(on));
        self.write_manifest();
        Ok(())
    }

    /// Sets the mode, and assembles the prompt of the author for it.
    // piton: SpecificationOnlyMode.guidance
    pub fn apply_spec_only(&mut self, on: bool) {
        let on = on || (!self.spec.implementation && self.spec_first());
        self.spec_only = on;
        self.config.harness.spec_only = on;
        self.rebuild_author_prompt();
    }

    /// The note that tells the author about the mode, or `None` when it is
    /// off. Each user message has it, so a compaction cannot remove it.
    // piton: SpecificationOnlyMode.guidance
    pub(super) fn spec_only_note(&self) -> Option<String> {
        let next = self.ctx.library().recovery("spec-only", None).map(|(_, next)| format!(" {next}")).unwrap_or_default();
        self.spec_only.then(|| format!("Session note: spec-only mode is on.{next}"))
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

    /// Starts the final accounting on the word of the user. It holds for the
    /// rest of the turn.
    // piton: ImplementationLifecycle.completionBoundary
    pub fn end_work(&mut self) {
        // The accounting needs an implementation context.
        if self.spec_only {
            return;
        }
        let mut brief = self.workflow.brief.clone().unwrap_or_default();
        brief.report_only = true;
        self.workflow.brief = Some(brief);
        self.event("brief", json!(self.workflow.brief));
        self.enter_reporting("the user ended the work");
        if self.workflow.implementing() {
            let next = self.ctx.library().recovery("work-ended", None).map(|(_, next)| format!(" {next}")).unwrap_or_default();
            self.turn.live_notes.push(format!("Harness: the user ended the work. Edits, commands and repairs are over.{next}"));
        }
    }

    /// Marks the step and stops the processes of the work, which nobody can
    /// watch any more.
    pub(super) fn enter_reporting(&mut self, why: &str) {
        let Some(active) = self.workflow.active.as_mut() else { return };
        if !active.progress.reporting {
            active.progress.reporting = true;
            let before = active.progress.processes_before;
            for process in self.ctx.processes.list().iter().filter(|p| p.id > before) {
                self.ctx.processes.stop(process.id);
            }
            self.ctx.processes.stop_strays();
            self.event("reporting", json!({"why": why}));
        }
    }

    /// The refusal of a call that the final accounting does not have. It
    /// comes first at the dispatch, so a late request, a batch, a draft and a
    /// workflow call all meet it. It keeps no draft.
    // piton: ImplementationLifecycle.completionBoundary
    pub(super) fn beyond_report(&mut self, name: &str) -> Option<ToolOutput> {
        self.apply_live();
        if !self.spec_first() || !self.workflow.reporting() || self.workflow.context().reports_with(name) {
            return None;
        }
        self.event("context_refusal", json!({"tool": name, "reason": "reporting"}));
        let own = if self.workflow.implementing() { format!("Call {} with the state that exists, and leave open what is not finished or not checked", crate::accounting::TOOL) } else { "Report the state that exists".to_string() };
        Some(ToolOutput::error(format!("{name} refused"), format!("{} the work is over, and only the report remains. {name} did not run and changed nothing. {own}.", crate::workflow::REFUSAL)))
    }
}
