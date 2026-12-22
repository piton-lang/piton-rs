//! The session file: the resume, the manifest and a new conversation.

use super::*;

impl Agent {
    /// Takes over a session from its file. A read in the old session
    /// counts again only when the file has the same revision now. Results
    /// of files that changed are marked out of date, and a session note
    /// tells the model which files changed. Returns notices for the user.
    pub fn resume(&mut self, loaded: crate::session::Loaded) -> Vec<String> {
        let mut notices = Vec::new();
        let mut conversation = loaded.conversation;
        {
            let mut recall = self.ctx.recall.lock().unwrap();
            for info in conversation.results.values() {
                let paths = info.observed.iter().map(|(p, _)| p.clone()).collect();
                recall.insert(info.rid.clone(), crate::tools::Recalled { text: info.recall_text(), paths });
            }
        }
        let mut changed = Vec::new();
        for (path, revision, rid) in conversation.latest_observations() {
            let absolute = self.ctx.root.join(&path);
            let now = std::fs::read(&absolute).ok().map(|bytes| piton_source::revision(&bytes));
            match (now, revision.as_str()) {
                (None, "deleted") => self.ctx.observe(&absolute, None),
                (Some(now), _) if now == revision => {
                    let info = conversation.by_rid(&rid);
                    let full = info.is_some_and(|i| i.tool == "edit" || (i.tool == "read" && !i.summary.contains(':')));
                    if full {
                        self.ctx.observe(&absolute, Some(now));
                    } else {
                        self.ctx.observe_part(&absolute, now);
                    }
                }
                _ => changed.push(path),
            }
        }
        if !changed.is_empty() {
            let gone = conversation.invalidate(&changed, "the resume");
            self.turn.notes.push(format!(
                "Session note: this session was resumed. These files changed after the session last saw them: {}. Results {} are out of date; read the files again before an edit.",
                changed.join(", "),
                gone.join(", ")
            ));
            notices.push(format!("{} file(s) changed since the session last saw them: {}", changed.len(), changed.join(", ")));
        } else if !conversation.messages.is_empty() {
            self.turn.notes.push("Session note: this session was resumed; the files that it read have not changed since.".into());
        }
        for (kind, detail) in &loaded.events {
            // piton: ExecutionBrief.lifecycle
            if kind == "brief" {
                self.workflow.brief = serde_json::from_str::<Option<crate::brief::Brief>>(detail).ok().flatten();
                // A turn that a crash ended does not end the next work.
                self.workflow.brief = self.workflow.brief.take().map(|b| crate::brief::Brief { report_only: false, ..b }).filter(|b| !b.is_empty());
                self.workflow.brief_work = None;
            }
            // piton: SpecificationOnlyMode.control
            if kind == "spec_only" {
                self.apply_spec_only(serde_json::from_str(detail).unwrap_or(false));
            }
            // piton: RequestBrief.result
            self.restore_brief(kind, detail);
            if kind == "brief_work" {
                self.workflow.brief_work = serde_json::from_str(detail).ok();
            }
            // piton: ImplementationLifecycle.readiness
            if kind == "constraints" {
                self.understanding.constraints = serde_json::from_str(detail).unwrap_or_default();
            }
            // piton: InstructionLibrary.assistance
            if kind == "discovery" {
                if let Ok(detail) = serde_json::from_str::<Value>(detail) {
                    self.restore_discovery(&detail);
                }
            }
            if kind == "instructions" {
                if let Ok(paths) = serde_json::from_str::<Vec<String>>(detail) {
                    self.ctx.instructions.mark_delivered(paths);
                }
            }
            // piton: ContextRenewal.memory
            if kind == "memory" {
                if let Ok(memory) = serde_json::from_str::<crate::memory::Memory>(detail) {
                    self.understanding.requested = memory.requests.clone();
                    self.memory = memory;
                    self.renewal.restored_operations = !self.memory.operations.is_empty();
                }
            }
            // piton: ExecutionReliability.drafts
            if kind == "drafts" {
                if let Ok(drafts) = serde_json::from_str::<crate::drafts::Drafts>(detail) {
                    self.reliability.drafts = drafts;
                }
            }
        }
        // piton: ContextRenewal.policy
        // A resumed conversation larger than the working size renews at
        // its first request; a small one continues as it is.
        self.renewal.boundary = Some(crate::renewal::Trigger::Resume);
        if let Some(previous) = loaded.manifest.as_ref().and_then(|m| m.get("profile")).and_then(Value::as_str) {
            if previous != self.config.harness.name {
                notices.push(format!("the session used profile {previous}; it continues with profile {}", self.config.harness.name));
            }
        }
        if loaded.manifest.as_ref().is_some_and(|before| !crate::session::reads_reasoning_of(&self.manifest(), before)) {
            conversation.strip_reasoning(true);
        }
        self.conversation = conversation;
        self.ledger = loaded.ledger;
        notices
    }

    /// The configuration of the harness, for the session file and the
    /// inspection views. It holds no credentials.
    pub fn manifest(&self) -> Value {
        let tools = self.tool_specs();
        let tools_text = serde_json::to_string(&tools).unwrap_or_default();
        let parts = crate::prompt::parts(&self.config, &self.ctx, &self.model_name, &self.model);
        let harness = &self.config.harness;
        let provider = self.config.providers.get(&self.model.provider);
        json!({
            "version": crate::version(),
            "profile": harness.name,
            "profile_chain": harness.chain,
            "model": self.model_name,
            "model_id": self.model.id,
            "provider": self.model.provider,
            "provider_kind": self.config.provider_kind(&self.model).as_str(),
            "base_url": provider.map(|p| p.base_url.clone()),
            "params": self.settings.params,
            "max_tokens": self.settings.max_tokens,
            "options": self.settings.options.keys().collect::<Vec<_>>(),
            "warnings": self.settings.warnings,
            "mode": self.policy.mode.as_str(),
            "allow_groups": self.policy.groups,
            "limits": self.config.limits,
            "features": {
                "project_card": harness.project_card,
                "localize": harness.localize,
                "scoped_instructions": harness.scoped_instructions,
                "session_context": harness.session_context,
                "edit_context": harness.edit_context,
                "command_digest": harness.command_digest,
                "repetition_notes": harness.repetition_notes,
                "spec_first": harness.spec_first,
                "tool_wording": if harness.reference_tools { "reference" } else { "current" },
            },
            "prompt": {
                "fingerprint": piton_source::revision(self.system.as_bytes()),
                "implementation_fingerprint": harness.spec_first.then(|| piton_source::revision(self.implementation_system.as_bytes())),
                "tokens": usage::estimate_tokens(&self.system),
                "parts": parts.iter().map(|p| json!({"name": p.name, "source": p.source, "fingerprint": piton_source::revision(p.text.as_bytes())})).collect::<Vec<_>>(),
            },
            "tools": {
                "fingerprint": piton_source::revision(tools_text.as_bytes()),
                "names": tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
            },
            // piton: InstructionLibrary.inspection
            "guidance": {
                "source": self.ctx.library().source,
                "fingerprint": self.ctx.library().fingerprint,
                "revision": crate::guidance::revision(),
                "activated": self.ctx.library().activated,
                "overlay": self.ctx.library().overlay,
                "warnings": self.ctx.library().warnings,
                "packages": self.ctx.library().packages.iter().map(|(n, v, c)| json!({"name": n, "version": v, "entries": c})).collect::<Vec<_>>(),
                "selected": self.assemblies.iter().map(|(role, a)| (role.clone(), json!(a.selection.selected.iter().map(|s| json!({"name": s.name, "reason": s.reason, "tokens": s.tokens})).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
            },
            "roles": self.role_models.iter().map(|(role, r)| (role.clone(), json!(r.name))).collect::<serde_json::Map<_, _>>(),
            "review": {"mode": self.review_mode().0.as_str(), "rounds": self.review_rounds()},
            "brief": self.workflow.brief,
            "spec_only": self.spec_only,
        })
    }

    /// Writes the manifest to the session file.
    pub fn write_manifest(&mut self) {
        let manifest = self.manifest();
        self.save(Entry::Manifest { at: crate::session::now(), manifest });
    }

    pub fn clear(&mut self) {
        self.conversation = Conversation::default();
        self.understanding.clear();
        self.turn.notes.push(format!("Session note: the permission mode is {}.", self.policy.mode.as_str()));
        self.event("clear", Value::Null);
    }
}
