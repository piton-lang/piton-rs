//! The handoff to the implementation context and the accounting.

use super::*;

impl Agent {
    /// The implementation files whose content differs from the start of the
    /// handoff, relative to the root.
    pub(super) fn delivered_files(&self, progress: &crate::workflow::Progress) -> Vec<String> {
        self.spec.delivered_files(&self.ctx.root, progress)
    }

    /// What the accounting closes on the current files, and what it leaves
    /// open with the reason.
    // piton: ImplementationLifecycle.accounting
    pub(super) fn settle_work(&self, handoff: &crate::workflow::Handoff, progress: &crate::workflow::Progress, originals: &BTreeMap<String, Option<String>>, files: &[String]) -> crate::accounting::Settled {
        let guarded = |path: &str| self.spec.protected.as_ref().is_some_and(|p| p.guards(path) || p.hides(path));
        let root = &self.ctx.root;
        let mut settled = progress.accounting.settle(&crate::accounting::Facts { root, handoff, changed: files, originals, settlement: &progress.settlement, guarded: &guarded });
        // piton: ImplementationLifecycle.independence
        let profiles = crate::connection::Profiles::of(&handoff.keys(), &handoff.snapshot);
        crate::independence::block(&mut settled, &progress.open_failures(), &profiles, || {
            let all: Vec<String> = crate::workflow::files(root).keys().map(|p| p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned()).filter(|p| !guarded(p)).collect();
            crate::independence::Uses::read(root, &all)
        });
        settled
    }

    /// `report_implementation` of the implementer.
    // piton: ImplementationLifecycle.accounting
    pub(super) fn account(&mut self, input: &Value) -> ToolOutput {
        use crate::accounting::{names, TOOL};
        let root = self.ctx.root.clone();
        let Some(active) = self.workflow.active.as_mut() else { return ToolOutput::error(TOOL, "no implementation runs") };
        let keys = match active.progress.accounting.add(input, &active.handoff, &root) {
            Ok(keys) => keys,
            Err(why) => return ToolOutput::error(format!("{TOOL} refused"), why),
        };
        active.progress.reconcile(&root);
        let Some(active) = self.workflow.active.as_ref() else { return ToolOutput::error(TOOL, "no implementation runs") };
        let files = self.delivered_files(&active.progress);
        let crate::accounting::Settled { closed, open, grounds, .. } = self.settle_work(&active.handoff, &active.progress, &active.originals, &files);
        let missing = active.progress.accounting.missing(&active.handoff);
        let mut text = format!("The harness has the accounting of {} declaration{}.", keys.len(), if keys.len() == 1 { "" } else { "s" });
        if !closed.is_empty() {
            text.push_str(&format!(" Its references hold for: {}. They are recorded when the work ends and its files stay as they are.", names(&closed)));
        }
        let stays: Vec<String> = open.iter().filter(|(k, _)| !missing.contains(k)).map(|(k, why)| format!("- {}: {why}", crate::ledger::short(k))).collect();
        if !stays.is_empty() {
            text.push_str(&format!("\nThese stay outstanding:\n{}", stays.join("\n")));
        }
        if !missing.is_empty() {
            text.push_str(&format!("\nNot accounted for: {}.", names(&missing)));
        }
        if !stays.is_empty() || !missing.is_empty() {
            text.push_str("\nCall again only for declarations whose claim you can correct with a better place; the others keep theirs. Never edit a file only to support the report.");
        }
        let summary = format!("accounting: {} supported, {} open", closed.len(), open.len());
        self.event("accounting", json!({"claims": self.workflow.active.as_ref().map(|a| &a.progress.accounting), "supported": closed, "grounds": grounds, "open": open}));
        ToolOutput::ok(summary, text)
    }

    /// Shows a new label on the status line and records it.
    pub(super) fn show(&mut self, label: &str, events: &UnboundedSender<AgentEvent>) {
        if self.workflow.shown == label {
            return;
        }
        self.workflow.shown = label.to_string();
        self.event("phase", json!(label));
        let _ = events.send(AgentEvent::Phase(label.to_string()));
    }

    /// The confinement of commands of the reviewer: the whole project is
    /// read-only, apart from build output. `None` without bubblewrap.
    pub fn review_confinement(&self) -> Option<crate::tools::shell::Confinement> {
        self.spec.review_confinement()
    }

    /// The confinement of commands in the implementation context, or
    /// `None` when this machine or project cannot have one.
    pub fn confinement(&self) -> Option<crate::tools::shell::Confinement> {
        self.spec.confinement()
    }

    // piton: Chat.specificationFirst
    /// A handoff to the implementation context. The harness finds the work
    /// in the specification; no model takes part. The result is a short
    /// line now, and the report of the implementation later.
    pub(super) async fn handoff(&mut self, id: &str, name: &str, input: &Value, approver: &dyn Approver, events: &UnboundedSender<AgentEvent>) -> ToolOutput {
        use crate::workflow::{Kind, REPAIR};
        let refused = |why: String| ToolOutput::error(format!("{name} refused"), format!("Handoff refused: {why}"));
        if self.workflow.pending.is_some() {
            return refused("one handoff at a time; this response already has one.".into());
        }
        // piton: ImportAdoption.adoption
        if let Some(why) = self.import_refusal() {
            return refused(why);
        }
        // piton: SpecificationOnlyMode.behaviour
        if self.spec_only {
            let why = if self.spec.implementation { "Only the user can turn it off, with /spec-only off." } else { crate::workflow::UNAVAILABLE };
            return refused(format!("spec-only mode is on, so nothing is implemented. {why}"));
        }
        if self.workflow.brief.as_ref().is_some_and(|b| b.specification_only) {
            return refused("the execution brief says that this operation changes only the specification. Show the change to the user.".into());
        }
        let Some(tools) = self.ctx.piton.clone() else {
            return refused("this directory has no Piton specification. Start Piton Chat in a project directory: it writes a minimal specification there.".into());
        };
        self.format_specification(events).await;
        // True when this request changed the specification of the work, and
        // when the project has no implemented state yet.
        let (mut authored, mut fresh) = (false, false);
        let (kind, origin, label, require, governing) = if name == REPAIR {
            let declarations: Vec<String> = match input.get("declarations") {
                Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                Some(Value::String(one)) => vec![one.clone()],
                _ => Vec::new(),
            };
            let defect = crate::tools::arg(input, "defect").unwrap_or("").trim().to_string();
            if declarations.is_empty() || defect.is_empty() {
                return refused("a repair needs the declarations and the defect.".into());
            }
            (Kind::Repair { problem: defect }, self.workflow.start.clone().unwrap_or_default(), "the start of this request", false, declarations)
        } else {
            // piton: ImplementationLifecycle.scope
            // The work is the changes of this request, with the outstanding
            // declarations that the author names, or all of them on request.
            let state = match self.work_state().await {
                Ok(Some(state)) => state,
                Ok(None) => return refused("this directory has no Piton specification.".into()),
                Err(why) => return refused(why),
            };
            let standing = state.standing();
            let WorkState { ledger, current, .. } = state;
            let open = &standing.open;
            // piton: ImplementationLifecycle.completionBoundary
            // The report of the user takes all outstanding work by default.
            let every = json!(["all"]);
            let wanted = input.get("outstanding").filter(|v| v.as_array().is_none_or(|a| !a.is_empty())).or(self.workflow.ended_by_user().then_some(&every));
            let named: Vec<String> = match wanted {
                Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                Some(Value::String(one)) => vec![one.clone()],
                _ => Vec::new(),
            };
            let word = |n: &String| n.eq_ignore_ascii_case("all") || n.eq_ignore_ascii_case("unconfirmed");
            let all = named.iter().any(|n| n.eq_ignore_ascii_case("all"));
            let unconfirmed = named.iter().any(|n| n.eq_ignore_ascii_case("unconfirmed"));
            let start = self.workflow.start.clone().unwrap_or_default();
            let requested: std::collections::BTreeSet<String> = piton_query::diff::diff(&start, &current).changes.into_iter().map(|c| c.key).collect();
            let unknown: Vec<&String> = named.iter().filter(|n| !word(n) && !open.iter().map(|o| &o.key).chain(&standing.unconfirmed).any(|k| k == *n || crate::ledger::short(k) == n.as_str())).collect();
            if !unknown.is_empty() {
                return refused(format!("{} {} not outstanding. {}", unknown.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", "), if unknown.len() == 1 { "is" } else { "are" }, crate::ledger::listing(&standing)));
            }
            let selected: std::collections::BTreeSet<String> = open
                .iter()
                .filter(|o| all || requested.contains(&o.key) || named.iter().any(|n| o.key == *n || crate::ledger::short(&o.key) == n))
                .map(|o| o.key.clone())
                .chain(standing.unconfirmed.iter().filter(|k| unconfirmed || named.iter().any(|n| n == *k || crate::ledger::short(k) == n)).cloned())
                .collect();
            if selected.is_empty() {
                let next = match (open.is_empty(), standing.unconfirmed.is_empty()) {
                    (true, true) => "nothing is outstanding.",
                    (true, false) => "this request changed no declaration, and nothing is outstanding. Give [\"unconfirmed\"] in `outstanding`, or names, only when the user asks to build what the specification already said.",
                    _ => "this request changed no outstanding declaration. Name the outstanding declarations to implement in `outstanding`, or give [\"all\"] when the user asks for all of them.",
                };
                return refused(format!("{next}\n\n{}", crate::ledger::listing(&standing)));
            }
            // Outside the selection the origin is the current form, so the
            // diff holds only the selected work.
            authored = selected.iter().any(|k| requested.contains(k));
            fresh = ledger.is_new();
            let mut origin = current.clone();
            for key in &selected {
                match ledger.origin(key, &current) {
                    Some(declaration) => {
                        origin.declarations.insert(key.clone(), declaration);
                    }
                    None => {
                        origin.declarations.remove(key);
                    }
                }
            }
            (Kind::Changes, origin, "the implemented state", true, Vec::new())
        };
        // piton: ContextRenewal.specification
        // The resolved text of the task takes a share of the working size.
        let bytes = self.budget().specification_bytes();
        let items = crate::readiness::items(input);
        let mut focus = piton_dev::grounding::Focus { constraints: self.understanding.constraints.declarations(), objective: Vec::new() };
        focus.constraints.extend(items.iter().flatten().filter_map(|i| i.declaration.as_ref()).map(|d| d.split_once('.').filter(|(_, rest)| !rest.contains('#')).map(|(d, _)| d.to_string()).unwrap_or_else(|| d.clone())));
        let ground = {
            let tools = tools.clone();
            let governing = governing.clone();
            tokio::task::spawn_blocking(move || tools.ground(&origin, label, require, &governing, &focus, bytes)).await
        };
        let grounding = match ground {
            Ok(Ok(grounding)) => grounding,
            Ok(Err(why)) => {
                self.event("handoff_refused", json!(why));
                return refused(why);
            }
            Err(error) => return refused(error.to_string()),
        };
        // piton: ImplementationLifecycle.readiness
        let mut unreached_note = String::new();
        if matches!(kind, Kind::Changes) && self.spec.readiness && (authored || items.is_some()) {
            match self.check_readiness(tools.clone(), &grounding, items, authored, fresh, events).await {
                Ok(note) => unreached_note = note,
                Err(problems) => {
                    self.event("handoff_refused", json!({"readiness": problems}));
                    let mut why = format!("the specification does not hold the request yet:\n- {}", problems.join("\n- "));
                    if let Some((_, next)) = self.ctx.library().recovery("handoff-readiness", None) {
                        why.push_str(&format!("\n{next}"));
                    }
                    return refused(why);
                }
            }
        }
        // piton: RequestCoverage.result
        if matches!(kind, Kind::Changes) && authored {
            if let Some(gaps) = self.request_gaps(events).await {
                return refused(format!("this is asked only once. {gaps}"));
            }
        }
        if let Kind::Repair { problem } = &kind {
            if !grounding.changed.is_empty() {
                return refused("the specification changed in this request, so this is not a repair. Call begin_implementation.".into());
            }
            // piton: ExecutionReliability.permissions
            // A repair goes through the same check of the mode as any action.
            let action = Action::Repair { declarations: governing.clone(), defect: problem.clone() };
            let answer = loop {
                match self.policy.decide(&action) {
                    Decision::Allow => break Answer::Once,
                    Decision::Deny(why) => return refused(format!("{why}.")),
                    _ => {}
                }
                match approver.ask(&action, Some("a repair changes code without a change of the specification")).await {
                    Answer::Mode(mode) if mode != self.policy.mode => self.set_mode(mode),
                    Answer::Mode(_) => break Answer::Deny,
                    answer => break answer,
                }
            };
            self.event("permission", json!({"action": action.describe(), "answer": format!("{answer:?}")}));
            if answer == Answer::Deny {
                let who = if self.approval.interactive { "The user did not approve the repair." } else { "No person can approve a repair in this run." };
                return refused(format!("{who} Do not change the code another way; report the defect to the user."));
            }
        }
        let mut scope: Vec<String> = grounding.changed.iter().map(|(k, _)| k.clone()).collect();
        scope.extend(grounding.affected.iter().cloned());
        scope.extend(grounding.governing.iter().cloned());
        let landmarks = crate::tools::piton::landmarks(&self.ctx, &scope);
        let attempts: Vec<String> = match crate::ledger::Ledger::load(&self.ctx.root) {
            Ok(Some(ledger)) => grounding
                .changed
                .iter()
                .filter_map(|(k, _)| ledger.last(k).filter(|a| a.outcome != crate::ledger::Outcome::Implemented).map(|a| format!("{} {} ({})", crate::ledger::short(k), a.outcome.label(), a.reason)))
                .take(8)
                .collect(),
            _ => Vec::new(),
        };
        let mut task = task_text(&grounding, &kind, &self.workflow.earlier_files, &landmarks, &attempts, self.understanding.constraints.line().as_deref());
        if !unreached_note.is_empty() {
            task.push_str(&format!("\n{unreached_note}\n"));
        }
        self.understanding.handed_off();
        let state = self.spec.protected.as_ref().map(|p| p.state()).unwrap_or_default();
        let handoff = crate::workflow::Handoff {
            kind,
            changed: grounding.changed.iter().map(|(k, s)| (k.clone(), s.as_str().to_string())).collect(),
            affected: grounding.affected.clone(),
            governing: grounding.governing.clone(),
            fingerprints: grounding.fingerprints.clone(),
            summary: grounding.summary.clone(),
            task,
            context: grounding.context.clone(),
            scope,
            state,
            snapshot: grounding.snapshot.clone(),
        };
        self.event("handoff", json!({"summary": handoff.summary, "changed": handoff.changed, "affected": handoff.affected, "governing": handoff.governing, "shown": grounding.shown, "omitted": grounding.omitted.len()}));
        let _ = events.send(AgentEvent::Workflow(format!("handoff to the implementation · {}", handoff.summary)));
        let kind = match &handoff.kind {
            crate::workflow::Kind::Changes => "changes",
            crate::workflow::Kind::Repair { .. } => "repair",
        };
        let _ = events.send(AgentEvent::Handoff(HandoffScope {
            kind: kind.into(),
            changed: handoff.changed.clone(),
            affected: handoff.affected.clone(),
            governing: handoff.governing.clone(),
            summary: handoff.summary.clone(),
        }));
        // piton: ExecutionBrief.lifecycle
        if self.workflow.brief_for(&handoff.keys()) {
            self.event("brief", Value::Null);
            self.turn.notes.push("[Harness: the execution brief of the earlier work ended, because this handoff takes other work.]".into());
        }
        self.workflow.handoffs += 1;
        self.workflow.pending = Some((handoff, id.to_string()));
        ToolOutput::ok(format!("handoff: {}", grounding.summary), "The implementation runs in its own context.")
    }

    /// Checks that the specification holds the explicit constraints of the
    /// request and that the entry point of a new project reaches the work.
    /// Returns a note for the task, or the problems.
    // piton: ImplementationLifecycle.readiness
    pub(super) async fn check_readiness(&mut self, tools: std::sync::Arc<piton_dev::tools::Tools>, grounding: &piton_dev::grounding::Grounding, items: Option<Vec<crate::readiness::Item>>, authored: bool, fresh: bool, events: &UnboundedSender<AgentEvent>) -> Result<String, Vec<String>> {
        let library = self.ctx.library();
        let project = crate::guidance::Signals::project(crate::guidance::Role::Author, &self.ctx, "");
        let present: std::collections::BTreeSet<String> = project.languages.into_iter().chain(project.dependencies).collect();
        let of_work: std::collections::BTreeSet<&String> = grounding.changed.iter().map(|(k, _)| k).chain(&grounding.affected).collect();
        let specification: Vec<crate::readiness::Stated> = grounding.snapshot.declarations.values().map(|d| crate::readiness::Stated::of(d, of_work.contains(&d.key))).collect();
        let requests = if authored { self.understanding.requested.clone() } else { Vec::new() };
        let answered = self.understanding.answered.clone();
        let known = self.understanding.constraints.clone();
        let keys: Vec<String> = grounding.changed.iter().filter(|(_, s)| s.as_str() != "removed").map(|(k, _)| k.clone()).collect();
        let plugins = std::fs::read_to_string(self.ctx.root.join("piton.config.pi")).is_ok_and(|t| t.contains("plugins:"));
        let result = tokio::task::spawn_blocking(move || {
            let work = crate::readiness::Work { items, requests: &requests, answered: &answered, present: &present, specification: &specification, fresh: fresh && authored };
            let crate::readiness::Checked { constraints: found, mut problems, exempted } = crate::readiness::check(&work, &library, &known, &|target| tools.resolve(target));
            let mut note = String::new();
            if fresh && authored {
                let reach = tools.reach(&keys);
                let names = |list: &[String]| list.iter().take(8).map(|k| k.rsplit('#').next().unwrap_or(k).to_string()).collect::<Vec<_>>().join(", ");
                if reach.reached.is_empty() && !reach.unreached.is_empty() && !plugins {
                    problems.push(format!("the entry point {} reaches none of the {} declarations of this work ({}).", reach.entry, reach.unreached.len(), names(&reach.unreached)));
                } else if !reach.unreached.is_empty() {
                    note = format!("The entry point {} does not reach {} of these declarations: {}. They belong to this work.", reach.entry, reach.unreached.len(), names(&reach.unreached));
                }
            }
            (found, problems, note, exempted)
        })
        .await;
        let (found, problems, note, exempted) = result.map_err(|e| vec![e.to_string()])?;
        if !problems.is_empty() {
            return Err(problems);
        }
        // piton: ImplementationLifecycle.readiness
        // The user sees each exemption that the author gave.
        for (constraint, why) in exempted {
            self.event("exempted", json!({"constraint": constraint, "why": why}));
            let _ = events.send(AgentEvent::Notice(format!("\"{constraint}\" is not written in the specification as a constraint. The author says: {why}")));
        }
        if found != self.understanding.constraints {
            self.event("constraints", json!(found));
            self.understanding.constraints = found;
        }
        Ok(note)
    }

    /// The implementer gives the work back to the specification context.
    pub(super) fn give_back(&mut self, input: &Value) -> ToolOutput {
        // An older form of the call names the text `problem`.
        let text = crate::tools::arg(input, "description").or_else(|| crate::tools::arg(input, "problem")).unwrap_or("").trim().to_string();
        if text.is_empty() {
            return ToolOutput::error(crate::workflow::RETURN, "describe what the specification must answer, correct or structure");
        }
        let label = if crate::tools::arg(input, "kind") == Some("improvement") { "Improvement" } else { "Problem" };
        if let Some(active) = self.workflow.active.as_mut() {
            active.progress.returned = Some(format!("{label}: {text}"));
        }
        ToolOutput::ok("back to the specification", format!("The work goes back to the specification author. {label}: {text}"))
    }
}

/// The task of an implementation context: the resolved specification.
/// It holds nothing of the conversation with the user.
// piton: Chat.specificationFirst
pub(super) fn task_text(grounding: &piton_dev::grounding::Grounding, kind: &crate::workflow::Kind, earlier: &[String], landmarks: &str, attempts: &[String], constraints: Option<&str>) -> String {
    use crate::workflow::Kind;
    let short = |key: &String| key.rsplit('#').next().unwrap_or(key).to_string();
    let mut text = String::from("# Implementation task\n\n");
    match kind {
        Kind::Repair { problem } => {
            text.push_str("Repair the implementation: the code contradicts the specification below, which did not change. The user approved this repair.\n\n");
            text.push_str(&format!("Declarations that the code must obey: {}.\n\nDefect: {problem}\n\n", grounding.governing.iter().map(short).collect::<Vec<_>>().join(", ")));
        }
        Kind::Changes => {
            text.push_str("Implement the specification changes below in this project. The resolved specification is the requirement. Build and check the work as the task and the brief need, and say plainly what you could not observe.\n\n");
        }
    }
    if !grounding.changed.is_empty() {
        text.push_str(&format!(
            "Changed declarations: {}.\n",
            grounding.changed.iter().map(|(k, s)| format!("{} ({})", short(k), s.as_str())).collect::<Vec<_>>().join(", ")
        ));
    }
    if !grounding.affected.is_empty() {
        text.push_str(&format!("Affected through other declarations: {}.\n", grounding.affected.iter().map(short).collect::<Vec<_>>().join(", ")));
    }
    if !earlier.is_empty() {
        text.push_str(&format!("An earlier implementation pass for the same specification work changed: {}.\n", earlier.join(", ")));
    }
    // piton: ImplementationLifecycle.scope
    if !attempts.is_empty() {
        text.push_str(&format!("Earlier attempts at this work: {}. Continue from the files as they are.\n", attempts.join("; ")));
    }
    // piton: ContextRenewal.specification
    if let Some(constraints) = constraints {
        text.push_str(&format!("{constraints}\n"));
    }
    text.push('\n');
    text.push_str(&grounding.context);
    text.push_str(landmarks);
    text
}
