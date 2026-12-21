//! The import in the turns of the agent: its calls, its refusals, the
//! adoption and the run that the menu starts.
//!
//! piton: ImportAdoption.adoption
//!
//! The menu and the conversation use the same calls, the same state and the
//! same turn of the author. The menu only writes the message of each turn.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use super::{Agent, AgentEvent, Approver, TurnEnd, WorkState};
use crate::import::{compare, evidence};
use crate::import::state::{Adoption, Area, AreaState, Decision, DecisionKind, Exclusion, Place, Question, State, Status, Weight};
use crate::import::{look, unknown_area, ADOPT, UPDATE};
use crate::ledger::{short, Outcome};
use crate::tools::{arg, arg_bool, ToolOutput};
use piton_source::process::Cancel;

/// How many turns one area gets before it counts as failed.
const ATTEMPTS: usize = 2;
/// How many areas can fail one after the other before the run stops.
const FAILURES: usize = 2;

/// The reason in the record of a declaration of an import without an
/// adoption. It finds these declarations again in each later turn.
const LOOSE: &str = "an import wrote it and cited no code that has it";

/// True when a name of a declaration, short or whole, means a key.
fn means(name: &str, key: &str) -> bool {
    name == key || name == short(key)
}

/// The declarations of an import that no adoption has: what this turn wrote
/// and what an earlier turn left. Without a turn that runs, `obligations` of
/// the state is empty, and only the earlier ones count.
// piton: ImportAdoption.adoption
fn loose(state: &State, work: &WorkState) -> Vec<String> {
    let wanted = state.wanted_changes();
    let left = |last: Option<&crate::ledger::Attempt>| last.is_some_and(|a| a.reason == LOOSE);
    let open = work.ledger.obligations(&work.current).into_iter().filter(|o| left(o.last.as_ref()) || state.obligations.as_ref().is_some_and(|before| !before.contains(&o.key))).map(|o| o.key);
    let aside = work.ledger.unconfirmed(&work.current).into_iter().filter(|k| left(work.ledger.last(k)));
    let all: BTreeSet<String> = open.chain(aside).collect();
    all.into_iter().filter(|k| work.current.declarations.contains_key(k) && !state.accepted.contains_key(k) && !wanted.iter().any(|w| means(w, k))).collect()
}

/// What keeps the questions and the specification apart: an open question
/// whose declaration does not say what is open, and an answered one whose
/// declaration still does. `only` limits the check to some declarations.
// piton: ImportQuestions.specification
fn unmarked(state: &State, current: &piton_query::snapshot::SpecSnapshot, only: Option<&[String]>) -> Vec<String> {
    let mut out = Vec::new();
    // A difference of a comparison keeps the declaration as it is.
    // piton: CodeComparison.check
    let questions: Vec<&Question> = state.questions.iter().filter(|q| !q.difference).collect();
    let names: BTreeSet<&String> = questions.iter().flat_map(|q| q.declarations.iter()).collect();
    for name in names {
        let about = |open: bool| -> Vec<&str> { questions.iter().filter(|q| q.answer.is_none() == open && q.declarations.contains(name)).map(|q| q.id.as_str()).collect() };
        let (open, answered) = (about(true), about(false));
        let Some((key, declaration)) = current.declarations.iter().find(|(k, _)| means(name, k)) else {
            if only.is_none() && !open.is_empty() {
                out.push(format!("{} names {name}, and there is no such declaration. Call {UPDATE} with question and the same text to name the right one", open.join(", ")));
            }
            continue;
        };
        if only.is_some_and(|keys| !keys.contains(key)) {
            continue;
        }
        let items = match declaration.resolved.get("undecided") {
            None | Some(Value::Null) => 0,
            Some(Value::Array(items)) => items.len(),
            Some(_) => 1,
        };
        if items < open.len() {
            out.push(format!("{} leaves a behaviour of {} open, and its `undecided` has {items} of {} items", open.join(", "), short(key), open.len()));
        } else if items > open.len() && !answered.is_empty() {
            out.push(format!("the user answered {}, so {} needs the decision as a requirement and no item in `undecided` for it", answered.join(", "), short(key)));
        }
    }
    out
}

/// A text that explains a requirement by the code that exists.
fn circular(text: &str) -> Option<String> {
    let pattern = regex::Regex::new(r"(?i)\b(as|uses?|like|same as|follows?|per|see|matches|mirrors|according to) (in |with |by )?(the |its )?((current|existing|original|legacy) (\w+ ){0,2}(code|codebase|implementation|logic|function|validation|source|program|repository)|(existing|original|legacy) (application|software))\b").ok()?;
    pattern.find(text).map(|m| m.as_str().to_string())
}

/// The property of a resolved declaration that links it to source files.
fn names_code(resolved: &Value) -> Option<&'static str> {
    ["implementation", "verification"].into_iter().find(|p| resolved.get(p).is_some() || resolved.pointer(&format!("/properties/{p}")).is_some())
}

/// The address of the repository, as `owner/name`.
fn repository(root: &std::path::Path) -> Option<String> {
    let out = std::process::Command::new("git").arg("-C").arg(root).args(["config", "--get", "remote.origin.url"]).output().ok()?;
    let url = String::from_utf8(out.stdout).ok()?;
    let mut parts = url.trim().trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']);
    let (name, owner) = (parts.next()?, parts.next()?);
    (!name.is_empty() && !owner.is_empty()).then(|| format!("{owner}/{name}"))
}

/// A part of a text that names the implementation of this project: the path
/// of a source file that exists, or the address of the repository.
// piton: ImportAdoption.fidelity
fn names_implementation(text: &str, root: &std::path::Path, repository: Option<&str>) -> Option<String> {
    if let Some(address) = repository.filter(|r| text.contains(*r)) {
        return Some(address.to_string());
    }
    text.split(|c: char| c.is_whitespace() || "\"'`,;:()<>{}".contains(c))
        .map(|word| word.trim_end_matches('.').trim_start_matches("./"))
        .filter(|word| word.contains('/') && !word.starts_with('/') && !word.contains(".."))
        .find(|word| crate::ledger::is_code(std::path::Path::new(word)) && root.join(word).is_file())
        .map(str::to_string)
}

fn list(input: &Value, key: &str) -> Vec<String> {
    input.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// A short stable name.
fn slug(text: &str) -> String {
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    words.join("-")
}

impl Agent {
    fn import_text(&self, event: &str) -> String {
        self.ctx.library().recovery(event, None).map(|(_, next)| next).unwrap_or_default()
    }

    /// Why no implementation can start, when an import prevents it.
    // piton: ImportAdoption.adoption
    pub(super) fn import_refusal(&self) -> Option<String> {
        if self.ctx.import.running() {
            return Some(format!("this turn imports existing software, so it ends with {ADOPT}. Nothing is implemented against the original project. {}", self.import_text("import-refused")));
        }
        let state = self.ctx.import.state(&self.ctx.root).ok().flatten()?;
        (state.status == Status::Running).then(|| format!("an import of existing software is active ({}). When the user continues it, use {ADOPT}. When the user asks for new behaviour, call {UPDATE} with pause first.", state.line()))
    }

    /// The note about an unfinished import for a message of the user.
    pub(super) async fn note_import(&mut self) {
        let shared = self.ctx.import.clone();
        match shared.state(&self.ctx.root) {
            Ok(None) => {}
            Err(why) => self.turn.notes.push(format!("Import: {why}")),
            Ok(Some(state)) => {
                // A turn that did not end left its declarations.
                if state.obligations.is_some() && !shared.running() {
                    self.settle_import().await;
                }
                if shared.driven.load(Ordering::SeqCst) {
                    return;
                }
                let root = self.ctx.root.clone();
                let changed = tokio::task::spawn_blocking(move || {
                    shared.settle_differences(&root);
                    shared.refresh(&root)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
                .unwrap_or_default();
                let Some(state) = self.ctx.import.peek() else { return };
                // piton: CodeComparison.handoff
                let pending: Vec<String> = state.questions.iter().filter(|q| q.pending()).map(|q| format!("{} ({}): {}", q.id, q.declarations.iter().map(|d| short(d)).collect::<Vec<_>>().join(", "), q.text)).collect();
                if state.status == Status::Done && state.open_questions().is_empty() && pending.is_empty() {
                    return;
                }
                if state.status == Status::Done && state.open_questions().iter().all(|q| q.difference) {
                    self.turn.notes.push(format!("Differences of the code from the specification, for an implementer:\n- {}\n{}", pending.join("\n- "), self.import_text("compare-note")));
                    return;
                }
                let active = state.current().map(|a| format!(" The active area is {} ({}).", a.title, a.id)).unwrap_or_default();
                let changed = if changed.is_empty() { String::new() } else { format!(" The source of these areas changed: {}.", changed.join(", ")) };
                let how = match state.status {
                    Status::Running => "is active",
                    Status::Paused => "is paused",
                    Status::Done => "is complete",
                };
                self.turn.notes.push(format!("Import of existing software {how}: {}.{active}{changed} {}", state.line(), self.import_text("import-note")));
            }
        }
    }

    /// Makes this turn a turn of the import. It keeps the outstanding work
    /// from before, so that the end finds what the import added.
    async fn enter_import(&mut self) -> Result<(), String> {
        if self.ctx.import.running() {
            return Ok(());
        }
        if self.workflow.handoffs > 0 {
            return Err("an implementation ran in this turn, so no import can start in it".into());
        }
        let state = self.import_work().await?;
        // The obligations of the start of the turn: an edit before the first
        // call of the import belongs to the import too.
        let start = self.workflow.start.clone().unwrap_or_else(|| state.current.clone());
        let before: BTreeSet<String> = state.ledger.obligations(&start).into_iter().map(|o| o.key).collect();
        let root = self.ctx.root.clone();
        self.ctx.import.change(&root, |s| {
            s.obligations = Some(before);
            s.status = Status::Running;
            Ok(())
        })?;
        self.ctx.import.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn import_work(&self) -> Result<WorkState, String> {
        let mut work = self.work_state().await?.ok_or_else(|| "this directory has no Piton specification. The start of an import or the first edit of the specification writes one.".to_string())?;
        // A change of the links alone says nothing new about the code.
        if !work.ledger.relink(&work.current, &work.health).is_empty() {
            work.ledger.save()?;
        }
        Ok(work)
    }

    /// Ends a turn of the import. A declaration that the turn wrote and that
    /// nothing adopted is unconfirmed, and not outstanding. The obligations
    /// from before and the wanted changes stay.
    // piton: ImportAdoption.adoption
    pub(super) async fn settle_import(&mut self) {
        let shared = self.ctx.import.clone();
        shared.running.store(false, Ordering::SeqCst);
        let root = self.ctx.root.clone();
        let Ok(Some(state)) = shared.state(&root) else { return };
        let Some(before) = state.obligations.clone() else { return };
        // Without a readable specification the next turn settles it.
        let Ok(work) = self.import_work().await else { return };
        let WorkState { mut ledger, current, health } = work;
        let wanted: BTreeSet<String> = state.wanted_changes().into_iter().map(str::to_string).collect();
        let added: Vec<crate::ledger::Obligation> = ledger.obligations(&current).into_iter().filter(|o| !before.contains(&o.key) && !wanted.contains(&o.key) && !wanted.contains(short(&o.key))).collect();
        let (gone, open): (Vec<_>, Vec<_>) = added.into_iter().partition(|o| !current.declarations.contains_key(&o.key));
        let gone: Vec<String> = gone.into_iter().map(|o| o.key).collect();
        let open: Vec<String> = open.into_iter().map(|o| o.key).collect();
        if !gone.is_empty() && ledger.acknowledge(&gone, &current, &current, &health).is_err() {
            return;
        }
        if !open.is_empty() {
            ledger.suspend(&open, &current);
            ledger.attempt(&open, Outcome::Returned, LOOSE);
        }
        if !gone.is_empty() || !open.is_empty() {
            if let Err(why) = ledger.save() {
                self.turn.notes.push(why);
                return;
            }
        }
        let driven = shared.driven.load(Ordering::SeqCst);
        let work = WorkState { ledger, current, health };
        let saved = shared.change(&root, |s| {
            s.obligations = None;
            // The author gave its reasons in the call that ended the import. A
            // later change needs a new one.
            if s.status != Status::Done {
                s.accepted.retain(|key, _| !open.contains(key));
            }
            s.accepted.retain(|key, _| work.current.declarations.contains_key(key));
            s.loose = loose(s, &work).into_iter().collect();
            for area in &mut s.areas {
                area.adopted.retain(|key, _| work.current.declarations.contains_key(key) && !open.contains(key));
            }
            let active = s.active.clone();
            if let Some(area) = active.and_then(|id| s.area_mut(&id)).filter(|_| !open.is_empty()) {
                area.state = AreaState::Specified;
                area.note = format!("not adopted: {}", open.iter().map(|k| short(k)).collect::<Vec<_>>().join(", "));
            }
            // The conversation has no run that continues. It ends with the
            // last open area.
            if !driven && s.status == Status::Running && s.next().is_none() && !s.areas.is_empty() && s.loose.is_empty() && (!s.whole || s.reviewed || s.compare) {
                s.status = Status::Done;
                s.active = None;
            }
            Ok(s.line())
        });
        if let Ok(line) = saved {
            self.event("import", json!({"settled": line, "unconfirmed": open, "removed": gone}));
        }
    }

    /// `import_update` of the author.
    pub(super) async fn import_update(&mut self, input: &Value, events: &UnboundedSender<AgentEvent>) -> ToolOutput {
        let action = arg(input, "action").unwrap_or("").to_string();
        match self.change_import(&action, input, events).await {
            Ok((summary, text)) => {
                self.event("import", json!({"action": action, "state": self.ctx.import.peek().map(|s| s.line())}));
                ToolOutput::ok(summary, text)
            }
            Err(why) => ToolOutput::error(UPDATE, why),
        }
    }

    async fn change_import(&mut self, action: &str, input: &Value, events: &UnboundedSender<AgentEvent>) -> Result<(String, String), String> {
        let shared = self.ctx.import.clone();
        let root = self.ctx.root.clone();
        let driven = shared.driven.load(Ordering::SeqCst);
        // A run of the menu has no message of the user, so nothing in it is
        // a decision of the user.
        let heard = shared.heard.load(Ordering::SeqCst);
        if driven && action == "start" {
            return Ok(("runs already".into(), "The import runs already, from the menu. The message of this turn has the task and the evidence.".into()));
        }
        if driven && !heard && matches!(action, "decide" | "exclude" | "pause") {
            return Err(format!("the user runs this import from the menu and said nothing about this, so {action} is not yours to call. Record a question, or revise the areas"));
        }
        let text = arg(input, "text").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        let area = arg(input, "area").map(|a| a.trim().to_string());
        if action == "pause" {
            let line = shared.change(&root, |s| {
                s.status = Status::Paused;
                Ok(s.line())
            })?;
            return Ok(("paused".into(), format!("The import is paused: {line}. It resumes when the user asks for it, or from Project, Import.")));
        }
        if action == "start" {
            let compare = crate::tools::arg_bool(input, "compare") == Some(true);
            self.start_import(arg(input, "subject").unwrap_or(""), compare).await?;
            self.enter_import().await?;
            let analysis = {
                let (shared, root) = (shared.clone(), root.clone());
                tokio::task::spawn_blocking(move || shared.analysis(&root)).await.map_err(|e| e.to_string())?
            };
            let state = shared.peek().unwrap_or_default();
            let known = if state.areas.is_empty() { String::new() } else { format!("{}\n", evidence::status(&state, None)) };
            let task = self.import_text(match (state.compare, state.whole) {
                (true, _) => "compare-survey",
                (false, true) => "import-survey",
                (false, false) => "import-subject",
            });
            let listed = if state.compare { format!("{}\n", compare::declarations(&self.spec_snapshot().await.unwrap_or_default())) } else { String::new() };
            return Ok(("started".into(), format!("{task}\n\n{known}{listed}{}", evidence::survey(&analysis))));
        }
        self.enter_import().await?;
        let of = |s: &State| -> Result<Option<String>, String> {
            match &area {
                None => Ok(s.active.clone()),
                Some(id) => s.area(id).map(|a| Some(a.id.clone())).ok_or_else(|| unknown_area(s, id)),
            }
        };
        match action {
            "areas" => {
                let analysis = {
                    let (shared, root) = (shared.clone(), root.clone());
                    tokio::task::spawn_blocking(move || shared.analysis(&root)).await.map_err(|e| e.to_string())?
                };
                // piton: CodeComparison.survey
                let keys: Vec<String> = self.spec_snapshot().await.map(|c| c.declarations.keys().cloned().collect()).unwrap_or_default();
                let named = |name: &str| keys.iter().find(|k| means(name, k)).cloned();
                let mut unknown: Vec<String> = Vec::new();
                let line = shared.change(&root, |s| {
                    unknown = revise(s, input, &|place| analysis.files.keys().any(|f| crate::import::state::matches_pattern(&place.path, f)), &named)?;
                    if s.compare {
                        s.surveyed = true;
                    }
                    Ok(evidence::status(s, None))
                })?;
                let unknown = if unknown.is_empty() { String::new() } else { format!("No file of the project matches: {}. Correct these places.\n", unknown.join(", ")) };
                Ok(("areas".into(), format!("{unknown}{line}{}", if driven { "" } else { "Call begin for the area to work on now.\n" })))
            }
            "begin" => {
                let id = area.ok_or("`area` is missing")?;
                let text = self.begin_area(&id, events).await?;
                Ok((format!("area {id}"), text))
            }
            "question" => {
                let text = text.ok_or("`text` is missing: the question to the user")?;
                let weight: Weight = serde_json::from_value(input["weight"].clone()).map_err(|_| "`weight` is risk, defect or choice")?;
                let declarations = list(input, "declarations");
                let named = !declarations.is_empty();
                let keys: Option<Vec<String>> = self.spec_snapshot().await.map(|c| c.declarations.keys().cloned().collect());
                let mut difference = false;
                let id = shared.change(&root, |s| {
                    let area = of(s)?;
                    // piton: CodeComparison.check
                    difference = s.compare && area.as_deref().and_then(|a| s.area(a)).is_some_and(|a| !a.covered.is_empty());
                    // A difference names the declarations that it is about.
                    if difference {
                        let known = |name: &String| keys.as_ref().is_none_or(|keys| keys.iter().any(|k| means(name, k)));
                        let unknown: Vec<&String> = declarations.iter().filter(|d| !known(d)).collect();
                        if declarations.is_empty() {
                            return Err("A difference names the declarations that the code disagrees with. Give them in `declarations` and ask again.".to_string());
                        }
                        if !unknown.is_empty() {
                            return Err(format!(
                                "These names are no declaration of the specification: {}. A difference names declarations that exist. Correct the names and ask again.",
                                unknown.iter().map(|d| d.as_str()).collect::<Vec<_>>().join(", ")
                            ));
                        }
                    }
                    // The same text again corrects the question.
                    if let Some(same) = s.questions.iter_mut().find(|q| q.text == text) {
                        same.weight = weight;
                        same.declarations = declarations;
                        same.difference = difference;
                        same.at = crate::session::now();
                        return Ok(same.id.clone());
                    }
                    let id = format!("q{}", s.questions.len() + 1);
                    s.questions.push(Question { id: id.clone(), area, text, evidence: arg(input, "evidence").unwrap_or("").into(), options: list(input, "options"), answer: None, weight, declarations, difference, at: crate::session::now(), ..Question::default() });
                    Ok(id)
                })?;
                let note = self.import_text(match (difference, named) {
                    (true, _) => "compare-difference",
                    (false, true) => "import-question",
                    (false, false) => "import-question-unnamed",
                });
                Ok((format!("question {id}"), format!("The question is {id}. It stays open until the user answers. {note}")))
            }
            "decide" => {
                let text = text.ok_or("`text` is missing: the decision of the user")?;
                let kind: DecisionKind = serde_json::from_value(input["kind"].clone()).map_err(|_| "`kind` is preserve, free or change")?;
                let mut declarations = list(input, "declarations");
                let mut difference = false;
                let marked = shared.change(&root, |s| {
                    let area = of(s)?;
                    let mut marked = Vec::new();
                    if let Some(id) = arg(input, "question") {
                        let question = s.questions.iter_mut().find(|q| q.id == id).ok_or_else(|| format!("there is no question `{id}`"))?;
                        question.answer = Some(text.clone());
                        difference = question.difference;
                        question.fix = difference && kind == DecisionKind::Change;
                        if !difference {
                            marked = question.declarations.clone();
                        }
                        // A change keeps the declarations of the question
                        // outstanding, also when the call names none.
                        if declarations.is_empty() && kind == DecisionKind::Change {
                            declarations = question.declarations.clone();
                        }
                    }
                    // A later decision with the same text replaces it.
                    s.decisions.retain(|d| d.text != text);
                    s.decisions.push(Decision { text, kind, area, declarations: std::mem::take(&mut declarations) });
                    Ok(marked)
                })?;
                let marked = if marked.is_empty() { String::new() } else { format!(" Take the item of this question out of `undecided` in {}.", marked.join(", ")) };
                let next = match kind {
                    // piton: CodeComparison.check
                    DecisionKind::Preserve if difference => "Recorded. The code is right. Change the declarations to what the code does, and adopt the area again.",
                    DecisionKind::Change if difference => "Recorded. The specification is right. Leave the declarations as they are: they stay outstanding, and the next implementation changes the code.",
                    DecisionKind::Free => "Recorded. Take the value or the detail out of the specification, keep the purpose that it serves, and adopt the area again. A new analysis does not bring it back.",
                    DecisionKind::Preserve => "Recorded. Specify it as a requirement and adopt the area again.",
                    DecisionKind::Change => "Recorded. The declarations that you named stay outstanding after the import. They are never adopted from the code.",
                };
                Ok(("decision".into(), format!("{next}{marked}")))
            }
            "exclude" => {
                let pattern = arg(input, "pattern").map(str::trim).filter(|p| !p.is_empty()).ok_or("`pattern` is missing")?.to_string();
                let line = shared.change(&root, |s| {
                    s.exclusions.retain(|e| e.pattern != pattern);
                    s.exclusions.push(Exclusion { pattern: pattern.clone(), why: text.unwrap_or_default() });
                    let exclusions = s.exclusions.clone();
                    for area in s.areas.iter_mut().filter(|a| a.adopted.is_empty() && !a.places.is_empty()) {
                        if area.places.iter().all(|p| exclusions.iter().any(|e| crate::import::state::matches_pattern(&e.pattern, &p.path))) {
                            area.state = AreaState::Excluded;
                        }
                    }
                    Ok(s.line())
                })?;
                Ok((format!("left out {pattern}"), format!("{pattern} is out of the import. {line}.")))
            }
            "fail" => {
                let text = text.ok_or("`text` is missing: the reason")?;
                shared.change(&root, |s| {
                    let id = of(s)?.ok_or("`area` is missing")?;
                    if let Some(area) = s.area_mut(&id) {
                        area.state = AreaState::Failed;
                        area.note = text;
                    }
                    s.active = None;
                    Ok(())
                })?;
                Ok(("area failed".into(), "Recorded. The other areas go on, and the user sees the reason.".into()))
            }
            "finish" => {
                let loose = self.not_adopted().await;
                let names = loose.iter().map(|k| short(k)).collect::<Vec<_>>().join(", ");
                if text.is_none() && !loose.is_empty() {
                    return Err(format!("nothing adopted these declarations of the import: {names}. Adopt each one with the places of the code that show it, or call finish with the reason in `text`"));
                }
                if let (Some(state), Some(current)) = (shared.peek(), self.spec_snapshot().await) {
                    let open = unmarked(&state, &current, None);
                    if !open.is_empty() {
                        return Err(format!("{}. {}", open.join(".\n"), self.import_text("import-question")));
                    }
                }
                let reason = text.unwrap_or_default();
                let line = shared.change(&root, |s| {
                    if let Some(area) = s.next() {
                        return Err(format!("{} is still {}. Adopt it, or record why it failed", area.title, area.state.label()));
                    }
                    s.accepted.extend(loose.iter().map(|k| (k.clone(), reason.clone())));
                    s.loose.clear();
                    s.reviewed = true;
                    s.status = Status::Done;
                    s.active = None;
                    Ok(s.line())
                })?;
                let left = if loose.is_empty() { String::new() } else { format!(" Without an adoption: {names}. Tell the user, with the reason.") };
                Ok(("finished".into(), format!("The import is complete: {line}.{left}")))
            }
            other => Err(format!("there is no action `{other}`")),
        }
    }

    /// Creates the state of an import, or goes on with the one that exists.
    async fn start_import(&mut self, subject: &str, compare: bool) -> Result<(), String> {
        if let Some(why) = crate::import::refusal(&self.ctx.root) {
            return Err(why);
        }
        self.start_specification()?;
        let errors = self.specification_errors().await;
        if !errors.is_empty() {
            return Err(format!("the specification that exists has errors. Correct them first, then start the import.\n{}", super::error_list(&errors)));
        }
        let shared = self.ctx.import.clone();
        let root = self.ctx.root.clone();
        let subject = subject.trim();
        let snapshot = self.spec_snapshot().await;
        if shared.state(&root)?.is_none() {
            let mut state = State::new(&root, subject.is_empty(), subject);
            if let Some(snapshot) = &snapshot {
                state.linked = snapshot.declarations.iter().filter(|(_, d)| names_code(&Value::from(d.resolved.clone())).is_some()).map(|(k, _)| k.clone()).collect();
                if compare {
                    state.existing = snapshot.declarations.keys().cloned().collect();
                }
            }
            state.compare = compare;
            return shared.set(&root, state);
        }
        {
            let (shared, root) = (shared.clone(), root.clone());
            tokio::task::spawn_blocking(move || {
                shared.settle_differences(&root);
                shared.refresh(&root)
            })
            .await
            .map_err(|e| e.to_string())??;
        }
        let work = self.import_work().await?;
        shared.change(&root, |s| {
            // piton: CodeComparison.routes
            // A new comparison surveys again. One that runs continues.
            if compare && !(s.compare && s.status != Status::Done) {
                s.compare = true;
                s.surveyed = false;
                s.existing = snapshot.as_ref().map(|c| c.declarations.keys().cloned().collect()).unwrap_or_default();
            } else if !compare && s.status == Status::Done {
                s.compare = false;
            }
            s.status = Status::Running;
            // An import that ended with such declarations is not complete.
            s.loose = loose(s, &work).into_iter().collect();
            if !s.loose.is_empty() {
                s.reviewed = false;
            }
            if subject.is_empty() {
                if !s.whole {
                    s.whole = true;
                    s.reviewed = false;
                }
                // The neighbours of an earlier subject belong to it now.
                for area in s.areas.iter_mut().filter(|a| a.state == AreaState::Later) {
                    area.state = AreaState::Discovered;
                }
            } else if !s.whole {
                s.subject = subject.into();
            }
            Ok(())
        })
    }

    /// Makes an area active. The result has the guidance that its own
    /// selection chose, and the evidence.
    // piton: CodebaseImport.areas
    async fn begin_area(&mut self, id: &str, events: &UnboundedSender<AgentEvent>) -> Result<String, String> {
        let (subject, evidence) = self.open_area(id).await?;
        self.discover(&subject, events).await;
        // The selection showed its own phase. The author goes on now.
        self.show(crate::workflow::Context::Specification.label(), events);
        let mut parts = Vec::new();
        if let Some((selection, block)) = self.task_guidance(&subject) {
            self.event("guidance", json!({"role": "author", "task": true, "import": id, "selected": selection.selected.iter().map(|s| json!({"name": s.name, "reason": s.reason, "tokens": s.tokens})).collect::<Vec<_>>()}));
            self.inspector.lock().unwrap().task("author", &selection);
            parts.push(block);
        }
        if let Some(items) = self.knowledge.applying().zip(self.knowledge.tree.as_ref()).and_then(|(d, tree)| crate::deliver::block(&self.ctx, tree, d, &Default::default())) {
            parts.push(items);
        }
        parts.push(format!("{}\n\n{subject}", self.import_text(self.area_event(id))));
        parts.push(evidence);
        Ok(parts.join("\n\n"))
    }

    /// The task of an area: a check of its declarations, or an import.
    // piton: CodeComparison.check
    fn area_event(&self, id: &str) -> &'static str {
        let covered = self.ctx.import.peek().and_then(|s| s.area(id).map(|a| !a.covered.is_empty())).unwrap_or(false);
        if covered {
            "compare-area"
        } else {
            "import-area"
        }
    }

    /// The subject of an area and its evidence. The area is active then.
    async fn open_area(&mut self, id: &str) -> Result<(String, String), String> {
        let shared = self.ctx.import.clone();
        let root = self.ctx.root.clone();
        shared.change(&root, |s| {
            let area = s.area(id).ok_or_else(|| unknown_area(s, id))?;
            if area.state == AreaState::Excluded {
                return Err(format!("the user left {} out", area.title));
            }
            s.active = Some(area.id.clone());
            Ok(())
        })?;
        let name = id.to_string();
        tokio::task::spawn_blocking(move || {
            let (text, _) = look(&root, &shared, &name)?;
            let analysis = shared.analysis(&root);
            let state = shared.state(&root)?.unwrap_or_default();
            let area = state.area(&name).ok_or_else(|| unknown_area(&state, &name))?;
            Ok((evidence::subject(&state, area, &analysis), text))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// `import_adopt` of the author.
    // piton: ImportAdoption.adoption
    pub(super) async fn import_adopt(&mut self, input: &Value) -> ToolOutput {
        match self.adopt_area(input).await {
            Ok(text) => ToolOutput::ok(format!("adopted {}", arg(input, "area").unwrap_or("")), text),
            Err(why) => {
                self.event("import", json!({"adoption_refused": why}));
                ToolOutput::error(format!("{ADOPT} refused"), format!("Nothing was adopted: {why}"))
            }
        }
    }

    async fn adopt_area(&mut self, input: &Value) -> Result<String, String> {
        let root = self.ctx.root.clone();
        let shared = self.ctx.import.clone();
        let state = shared.state(&root)?.ok_or("no import runs in this project")?;
        let id = arg(input, "area").ok_or("`area` is missing")?;
        let area = state.area(id).ok_or_else(|| unknown_area(&state, id))?.clone();
        self.enter_import().await?;
        let errors = self.specification_errors().await;
        if !errors.is_empty() {
            return Err(super::error_list(&errors));
        }
        self.reconcile().await;
        let WorkState { mut ledger, current, health } = self.import_work().await?;

        // Each place is as the author saw it.
        let groups: Vec<Value> = input.get("groups").and_then(Value::as_array).cloned().unwrap_or_default();
        let places: BTreeSet<Place> = groups
            .iter()
            .flat_map(|g| g.get("evidence").and_then(Value::as_array).cloned().unwrap_or_default())
            .map(|e| Place { path: arg(&e, "path").unwrap_or("").trim_start_matches("./").to_string(), symbol: arg(&e, "symbol").map(str::to_string) })
            .collect();
        let (mut moved, mut unseen) = (BTreeSet::new(), BTreeSet::new());
        for place in &places {
            let Ok(bytes) = std::fs::read(root.join(&place.path)) else { continue };
            let now = piton_source::revision(&bytes);
            let read = self.ctx.seen.lock().unwrap().get(&root.join(&place.path)).cloned().flatten();
            match (area.seen.get(&place.path), read) {
                (Some(then), _) if *then == now => {}
                (_, Some(then)) if then == now => {}
                (None, None) => {
                    unseen.insert(place.path.clone());
                }
                _ => {
                    moved.insert(place.path.clone());
                }
            }
        }
        if !moved.is_empty() {
            let files: Vec<String> = moved.into_iter().collect();
            return Err(format!("{} changed after you saw the evidence. Call {UPDATE} with begin for {} and compare the declarations with the source as it is now.", files.join(", "), area.id));
        }
        if !unseen.is_empty() {
            return Err(format!("you did not read {}. Read it before you cite it.", unseen.into_iter().collect::<Vec<_>>().join(", ")));
        }

        // The claims go through the accounting of every satisfied
        // declaration.
        let claims: Vec<Value> = groups
            .into_iter()
            .map(|mut g| {
                g["state"] = json!("satisfied");
                g
            })
            .collect();
        let handoff = crate::workflow::Handoff {
            kind: crate::workflow::Kind::Changes,
            changed: current.declarations.keys().map(|k| (k.clone(), "added".to_string())).collect(),
            affected: Vec::new(),
            governing: Vec::new(),
            fingerprints: BTreeMap::new(),
            summary: String::new(),
            task: String::new(),
            context: String::new(),
            scope: Vec::new(),
            state: BTreeMap::new(),
            snapshot: current.clone(),
        };
        let mut accounting = crate::accounting::Accounting::default();
        let named = accounting.add(&json!({"groups": claims}), &handoff, &root)?;
        let guarded = |path: &str| self.spec.protected.as_ref().is_some_and(|p| p.guards(path) || p.hides(path));
        let settled = accounting.settle(&crate::accounting::Facts { root: &root, handoff: &handoff, changed: &[], originals: &BTreeMap::new(), settlement: &Default::default(), guarded: &guarded });
        let wanted = state.wanted_changes();
        let mut open: Vec<(String, String)> = settled.open.iter().filter(|(k, _)| named.contains(k)).cloned().collect();
        let mut closed: Vec<String> = Vec::new();
        for key in settled.closed.iter().filter(|k| named.contains(k)) {
            let text = current.declarations.get(key).map(|d| Value::from(d.resolved.clone()).to_string()).unwrap_or_default();
            if wanted.contains(key.as_str()) || wanted.contains(short(key)) {
                open.push((key.clone(), "the user wants a change here, so it stays outstanding".into()));
            } else if let Some(q) = state.differs(key) {
                // piton: CodeComparison.check
                let why = if q.fix {
                    format!("the user decided in {} that the specification is right, so it stays outstanding until an implementation changes the code", q.id)
                } else {
                    format!("the difference {} with the code is open, so it stays as it is until the user answers", q.id)
                };
                open.push((key.clone(), why));
            } else if state.existing.contains(key) {
                closed.push(key.clone());
            } else if let Some(words) = circular(&text) {
                open.push((key.clone(), format!("`{words}` explains it by the code. Write what the behaviour is")));
            } else {
                closed.push(key.clone());
            }
        }
        // The specification comes before the code. A link that the project
        // had before the import stays.
        // piton: ImportAdoption.fidelity
        let linked: Vec<String> = closed
            .iter()
            .filter(|k| !state.linked.contains(*k) && !state.existing.contains(*k))
            .filter_map(|k| names_code(&Value::from(current.declarations.get(k)?.resolved.clone())).map(|property| format!("{}.{property}", short(k))))
            .collect();
        if !linked.is_empty() {
            return Err(format!("the specification of an import names no source file and no test. Remove {}. The places belong in `evidence`", linked.join(", ")));
        }

        let address = repository(&root);
        let traces: Vec<String> = closed
            .iter()
            .filter(|k| !state.linked.contains(*k) && !state.existing.contains(*k))
            .filter_map(|k| {
                let text = Value::from(current.declarations.get(k)?.resolved.clone()).to_string();
                names_implementation(&text, &root, address.as_deref()).map(|what| format!("`{what}` in {}", short(k)))
            })
            .collect();
        if !traces.is_empty() {
            return Err(format!("the specification of an import never refers to the implementation that it came from. Remove {}. Say what the product does", traces.join(", ")));
        }

        let open_questions = unmarked(&state, &current, Some(&closed));
        if !open_questions.is_empty() {
            return Err(format!("{}. {}", open_questions.join(".\n"), self.import_text("import-question")));
        }

        // What the code has and the specification does not say.
        let omitted = arg(input, "omitted").map(str::trim).filter(|o| !o.is_empty()).unwrap_or("").to_string();
        let whole: String = current.declarations.values().map(|d| format!("{} {}\n", d.key, Value::from(d.resolved.clone()))).collect();
        let missing = {
            let (shared, root, places) = (shared.clone(), root.clone(), places.clone());
            // The last open area with a component answers for all its texts.
            let later: BTreeSet<String> = places.iter().map(|p| p.path.clone()).filter(|f| state.areas.iter().any(|a| a.id != area.id && a.state.open() && a.places.iter().any(|p| crate::import::state::matches_pattern(&p.path, f)))).collect();
            tokio::task::spawn_blocking(move || evidence::missing_literals(&shared.analysis(&root), &places, &later, &whole)).await.map_err(|e| e.to_string())?
        };
        // piton: ImportJudge.use
        let judge = shared.judge.lock().unwrap().clone();
        let sorted = match judge {
            Some(judge) if omitted.is_empty() && !missing.is_empty() => {
                let declarations: Vec<(String, String)> = current.declarations.values().map(|d| (short(&d.key).to_string(), Value::from(d.resolved.clone()).to_string())).collect();
                judge.sort(missing, &declarations).await
            }
            _ => crate::import::judge::Sorted { missing: missing.into_iter().map(|c| c.shown).collect(), ..Default::default() },
        };
        if !sorted.removed.is_empty() || sorted.failure.is_some() {
            self.event("import", json!({"judge": {"missing": sorted.missing, "removed": sorted.removed, "failure": sorted.failure}, "area": area.id}));
        }
        let account = sorted.account();
        let missing = sorted.missing;
        if !missing.is_empty() && omitted.is_empty() {
            let shown: Vec<String> = missing.iter().take(40).cloned().collect();
            return Err(format!("the cited code has these texts and values, and no declaration says them:\n- {}{}\n{}", shown.join("\n- "), if missing.len() > 40 { format!("\n- and {} more", missing.len() - 40) } else { String::new() }, self.import_text("import-missing")) + &account);
        }
        if closed.is_empty() {
            // piton: CodeComparison.check
            // A checked area whose declarations all differ from the code ends
            // with its differences, which wait for the user.
            let differs = !area.covered.is_empty() && !open.is_empty() && open.iter().all(|(k, _)| state.differs(k).is_some());
            if differs {
                let line = shared.change(&root, |s| {
                    if let Some(a) = s.area_mut(&area.id) {
                        a.state = AreaState::Adopted;
                        a.note = format!("differs from the code: {}", open.iter().map(|(k, _)| short(k)).collect::<Vec<_>>().join(", "));
                    }
                    if s.active.as_deref() == Some(area.id.as_str()) {
                        s.active = None;
                    }
                    Ok(s.line())
                })?;
                return Ok(format!("Compared {}. No declaration agrees with the code yet; the differences wait for the user. The import: {line}. {}", area.title, self.import_text("import-adopted")));
            }
            return Err(open.iter().map(|(k, why)| format!("{}: {why}", short(k))).collect::<Vec<_>>().join("\n"));
        }

        // A declaration that the code already implemented keeps the record
        // of its tests.
        let outstanding: BTreeSet<String> = ledger.obligations(&current).into_iter().map(|o| o.key).collect();
        let done = ledger.acknowledge(&closed, &current, &current, &health)?;
        for key in done.iter().filter(|k| outstanding.contains(*k)) {
            let files = settled.grounds.get(key).cloned().unwrap_or_default();
            ledger.attempt(std::slice::from_ref(key), Outcome::Adopted, &format!("the code has it: {files}; no test confirmed it"));
        }
        ledger.save()?;
        let cited = |key: &String| -> Vec<Place> { accounting.claims.get(key).map(|c| c.evidence.iter().map(|p| Place { path: p.path.clone(), symbol: p.symbol.clone() }).collect()).unwrap_or_default() };
        let line = shared.change(&root, |s| {
            for key in &done {
                s.accepted.remove(key);
                s.loose.remove(key);
                // A corrected declaration stays in its own area.
                let home = s.areas.iter().position(|a| a.adopted.contains_key(key)).or_else(|| s.areas.iter().position(|a| a.id == area.id));
                let Some(home) = home.map(|i| &mut s.areas[i]) else { continue };
                let places = cited(key);
                for place in &places {
                    if let Ok(bytes) = std::fs::read(root.join(&place.path)) {
                        home.seen.insert(place.path.clone(), piton_source::revision(&bytes));
                    }
                }
                home.adopted.insert(key.clone(), Adoption { places, ground: settled.grounds.get(key).cloned().unwrap_or_default() });
            }
            if let Some(area) = s.area_mut(id) {
                area.state = AreaState::Adopted;
                area.omitted = omitted;
                area.note = if open.is_empty() { String::new() } else { format!("not adopted: {}", open.iter().map(|(k, _)| short(k)).collect::<Vec<_>>().join(", ")) };
            }
            // A correction in another area leaves the active one open.
            if s.active.as_deref() == Some(area.id.as_str()) {
                s.active = None;
            }
            Ok(s.line())
        })?;
        self.event("import", json!({"adopted": done, "area": area.id, "open": open, "missing": missing}));

        let names = |keys: &[String]| keys.iter().map(|k| short(k)).collect::<Vec<_>>().join(", ");
        let mut out = if area.covered.is_empty() {
            format!("Adopted in {}: {}. The code has this behaviour; no test of the import confirmed it.\n", area.title, names(&done))
        } else {
            format!("Compared {}: the code agrees with {}.\n", area.title, names(&done))
        };
        for (key, why) in &open {
            out.push_str(&format!("Not adopted: {}, {why}\n", short(key)));
        }
        let now = shared.peek().unwrap_or_default();
        let rest: Vec<String> = loose(&now, &WorkState { ledger, current, health }).into_iter().filter(|k| !named.contains(k)).collect();
        if !rest.is_empty() {
            out.push_str(&format!("The import wrote these and no adoption has their current form: {}. Adopt them too. The import cannot end without it.\n", names(&rest)));
        }
        out.push_str(&format!("The import: {line}. {}", self.import_text("import-adopted")));
        Ok(out)
    }

    /// The declarations that the import wrote and that have no adoption.
    // piton: ImportAdoption.adoption
    async fn not_adopted(&mut self) -> Vec<String> {
        let Some(state) = self.ctx.import.peek() else { return Vec::new() };
        let Ok(work) = self.import_work().await else { return Vec::new() };
        loose(&state, &work)
    }

    /// True when the author ends a turn of the import without an end of the
    /// active area, or with a declaration that nothing adopted. It gets the
    /// reason once in a turn.
    pub(super) async fn author_left_import(&mut self) -> bool {
        if !self.ctx.import.running() || std::mem::replace(&mut self.turn.import_nudged, true) {
            return false;
        }
        let Some(state) = self.ctx.import.peek() else { return false };
        let Some(area) = state.current() else {
            // An area that failed has its reason already.
            if state.areas.iter().any(|a| a.state == AreaState::Failed) {
                return false;
            }
            let loose = self.not_adopted().await;
            if loose.is_empty() {
                return false;
            }
            return self.import_reminder(format!("nothing adopted these declarations of the import: {}.", loose.iter().map(|k| short(k)).collect::<Vec<_>>().join(", ")));
        };
        let (Some(start), Some(now)) = (self.workflow.start.clone(), self.spec_snapshot().await) else { return false };
        // A question or a look changes nothing, so nothing waits for an
        // adoption. A run of the menu always has an area to end.
        if !self.ctx.import.driven.load(Ordering::SeqCst) && piton_query::diff::diff(&start, &now).changes.is_empty() {
            return false;
        }
        self.import_reminder(format!("{} is the active area, and nothing adopted it in this turn.", area.title))
    }

    fn import_reminder(&mut self, what: String) -> bool {
        let text = format!("[Harness: {what} {}]", self.import_text("import-unfinished"));
        self.event("recovery", json!({"event": "import-unfinished", "role": "author"}));
        let message = crate::provider::Message { role: crate::provider::Role::User, content: vec![crate::provider::Block::Text { text }] };
        self.conversation.push(message.clone());
        self.save(crate::session::Entry::Message { message });
        true
    }

    /// Makes the indexes that the user chose in the preview.
    /// Without it the import goes on with the other analysis.
    // piton: ImportAnalysis.resolution
    pub async fn index_source(&mut self, cancel: &Cancel, events: &UnboundedSender<AgentEvent>) {
        self.show("source index", events);
        let (shared, root, cancel) = (self.ctx.import.clone(), self.ctx.root.clone(), cancel.clone());
        let result = tokio::task::spawn_blocking(move || {
            crate::import::semantic::index_all(&root, &shared.analysis(&root), &cancel)
        })
        .await
        .unwrap_or_default();
        for (program, result) in result {
            let text = match result {
                Ok(()) => format!("{program} made an index of the source."),
                Err(why) => format!("{program} made no index ({why}). The import goes on with the other analysis."),
            };
            let _ = events.send(AgentEvent::Notice(text));
        }
    }

    // piton: CodebaseImport.routes
    /// The run of the menu: the survey, each open area and the review, each
    /// as one turn of the author. The state is saved after each step, so a
    /// stop at any place resumes.
    /// The import of the menu. With `compare`, the comparison of the code
    /// with the specification.
    pub async fn run_import(&mut self, compare: bool, cancel: &Cancel, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> TurnEnd {
        let shared = self.ctx.import.clone();
        shared.pause.store(false, Ordering::SeqCst);
        let end = self.import_steps(compare, cancel, events, approver).await;
        shared.driven.store(false, Ordering::SeqCst);
        let root = self.ctx.root.clone();
        let _ = shared.change(&root, |s| {
            if s.status == Status::Running {
                s.status = Status::Paused;
            }
            Ok(())
        });
        if let Some(state) = shared.peek() {
            if state.compare && state.status == Status::Done {
                // piton: CodeComparison.report
                let analysis = {
                    let (shared, root) = (shared.clone(), root.clone());
                    tokio::task::spawn_blocking(move || shared.analysis(&root)).await.ok()
                };
                let _ = events.send(AgentEvent::Notice(compare::report(&state, analysis.as_deref()).trim_end().to_string()));
            } else {
                let what = if state.compare { "comparison" } else { "import" };
                let how = if state.status == Status::Done { "complete" } else { "paused" };
                let _ = events.send(AgentEvent::Notice(format!("The {what} is {how}: {}.", state.line())));
            }
        }
        end
    }

    async fn import_steps(&mut self, compare: bool, cancel: &Cancel, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> TurnEnd {
        let failed = |error: String| TurnEnd::Failed { error, message: String::new() };
        if self.policy.mode == crate::permissions::Mode::ReadOnly {
            return failed("the session is read-only, and an import writes the specification. Change the access with /mode ask or /mode auto".into());
        }
        if let Err(why) = self.start_import("", compare).await {
            return failed(why);
        }
        let shared = self.ctx.import.clone();
        let root = self.ctx.root.clone();
        shared.driven.store(true, Ordering::SeqCst);
        let mut tries: BTreeMap<String, usize> = BTreeMap::new();
        let mut failures = 0;
        loop {
            if shared.pause.swap(false, Ordering::SeqCst) {
                return TurnEnd::Done;
            }
            let Some(state) = shared.peek() else { return failed("the state of the import is gone".into()) };
            let (label, text, attached, area) = if state.areas.is_empty() || state.compare && !state.surveyed {
                let count = tries.entry("survey".into()).or_default();
                *count += 1;
                if *count > ATTEMPTS {
                    return failed("the author recorded no areas, so the import cannot go on. Try again, or ask for one subject in the chat".into());
                }
                let analysis = shared.analysis(&root);
                if state.compare {
                    // piton: CodeComparison.survey
                    let known = if state.areas.is_empty() { String::new() } else { format!("{}\n", evidence::status(&state, None)) };
                    let listed = compare::declarations(&self.spec_snapshot().await.unwrap_or_default());
                    ("Compare: survey of the project".to_string(), self.import_text("compare-survey"), format!("{known}{listed}\n{}", evidence::survey(&analysis)), None)
                } else {
                    ("Import: survey of the project".to_string(), self.import_text("import-survey"), evidence::survey(&analysis), None)
                }
            } else if let Some(area) = state.next() {
                let id = area.id.clone();
                let count = tries.entry(id.clone()).or_default();
                *count += 1;
                if *count > ATTEMPTS {
                    failures += 1;
                    let noted = shared.change(&root, |s| {
                        if let Some(area) = s.area_mut(&id) {
                            area.state = AreaState::Failed;
                            if area.note.is_empty() {
                                area.note = "the author ended without an adoption".into();
                            }
                        }
                        s.active = None;
                        Ok(())
                    });
                    if let Err(why) = noted {
                        return failed(why);
                    }
                    if failures >= FAILURES {
                        return failed("areas failed one after the other, so the import stopped".into());
                    }
                    continue;
                }
                let title = area.title.clone();
                let verb = if area.covered.is_empty() { "Import" } else { "Compare" };
                match self.open_area(&id).await {
                    Ok((subject, evidence)) => (format!("{verb}: {title}"), format!("{}\n\n{subject}", self.import_text(self.area_event(&id))), evidence, Some(id)),
                    Err(why) => return failed(why),
                }
            } else if !state.reviewed && !state.compare {
                let count = tries.entry("review".into()).or_default();
                *count += 1;
                if *count > ATTEMPTS {
                    let names: Vec<&str> = state.loose.iter().map(|k| short(k)).collect();
                    return failed(format!("the import is not complete. No adoption has these declarations: {}. Resume it, or say in the chat what to do with them", names.join(", ")));
                }
                let analysis = shared.analysis(&root);
                ("Import: review of the specification".to_string(), self.import_text("import-review"), evidence::status(&state, Some(&analysis)), None)
            } else {
                let _ = shared.change(&root, |s| {
                    s.status = Status::Done;
                    s.active = None;
                    Ok(())
                });
                return TurnEnd::Done;
            };
            let reviewing = area.is_none() && !state.areas.is_empty();
            let _ = events.send(AgentEvent::Notice(format!("{label} ({})", state.line())));
            self.turn.attached = Some((label, attached));
            shared.heard.store(false, Ordering::SeqCst);
            // Each area starts with its own context. The notes and the state
            // carry what later areas need.
            self.renew_requested = !self.conversation.messages.is_empty();
            // The state belongs to the import before the first request.
            self.workflow.handoffs = 0;
            self.workflow.start = self.spec_snapshot().await;
            if let Err(why) = self.enter_import().await {
                return failed(why);
            }
            let end = self.run(&text, cancel, events, approver).await;
            self.turn.attached = None;
            match end {
                TurnEnd::Done => {}
                other => return other,
            }
            let now = shared.peek().unwrap_or_default();
            if now.status == Status::Paused {
                // The user asked the author for the pause.
                return TurnEnd::Done;
            }
            if let Some(id) = area {
                if now.area(&id).is_some_and(|a| a.state == AreaState::Adopted) {
                    failures = 0;
                }
            } else if reviewing && now.next().is_none() && now.loose.is_empty() {
                // The review is one turn. What it found is in the state. A
                // declaration without an adoption needs one more turn.
                let _ = shared.change(&root, |s| {
                    s.reviewed = true;
                    Ok(())
                });
            }
        }
    }
}

/// Adds and replaces areas. What the import knows about an area stays.
/// Returns the places that match no file.
// piton: CodebaseImport.representations
fn revise(s: &mut State, input: &Value, known: &dyn Fn(&Place) -> bool, declaration: &dyn Fn(&str) -> Option<String>) -> Result<Vec<String>, String> {
    let areas = input.get("areas").and_then(Value::as_array).cloned().unwrap_or_default();
    let remove = list(input, "remove");
    if areas.is_empty() && remove.is_empty() {
        return Err("`areas` is missing or empty".into());
    }
    let mut unknown = Vec::new();
    let mut first = None;
    let mut stated = Vec::new();
    for entry in &areas {
        let title = arg(entry, "title").unwrap_or("").trim().to_string();
        let id = slug(arg(entry, "id").unwrap_or(&title));
        let responsibility = arg(entry, "responsibility").unwrap_or("").trim().to_string();
        let places: Vec<Place> = list(entry, "places").iter().map(|p| Place::parse(p)).collect();
        if id.is_empty() || responsibility.is_empty() || places.is_empty() {
            return Err(format!("the area `{title}` needs an id, a responsibility and places"));
        }
        unknown.extend(places.iter().filter(|p| !known(p)).map(Place::text));
        let later = arg_bool(entry, "later") == Some(true);
        // piton: CodeComparison.survey
        let mut covered = Vec::new();
        for name in list(entry, "covers") {
            covered.push(declaration(&name).ok_or_else(|| format!("the area `{title}` covers `{name}`, and there is no such declaration. Name declarations of the specification, or none"))?);
        }
        let before = s.areas.iter().position(|a| a.id == id);
        let mut area = before.map(|i| s.areas[i].clone()).unwrap_or_default();
        area.id = id.clone();
        area.title = if title.is_empty() { id.clone() } else { title };
        area.responsibility = responsibility;
        area.technologies = list(entry, "technologies");
        area.places = places;
        area.after = list(entry, "after").iter().map(|a| slug(a)).collect();
        if s.compare {
            let was = !area.covered.is_empty();
            area.covered = covered;
            // A covered area is checked. One that lost its cover is imported.
            match (area.covered.is_empty(), area.state) {
                (false, AreaState::Discovered | AreaState::Analysed | AreaState::Failed) => area.state = AreaState::Check,
                (true, AreaState::Check) if was => area.state = AreaState::Discovered,
                _ => {}
            }
        }
        if later && area.adopted.is_empty() {
            area.state = AreaState::Later;
        } else if !later && matches!(area.state, AreaState::Later | AreaState::Failed) {
            area.state = AreaState::Discovered;
        }
        stated.push(id.clone());
        first.get_or_insert(id);
        match before {
            Some(i) => s.areas[i] = area,
            None => s.areas.push(area),
        }
    }
    for id in remove {
        let Some(index) = s.areas.iter().position(|a| a.id == id) else { return Err(unknown_area(s, &id)) };
        // An area that this call also states stays.
        if stated.contains(&id) {
            continue;
        }
        let gone: Area = s.areas.remove(index);
        if !gone.adopted.is_empty() {
            let into = first.as_deref().and_then(|f| s.area_mut(f)).ok_or_else(|| format!("{} has adopted declarations. Give the area that takes them in `areas`", gone.title))?;
            into.adopted.extend(gone.adopted);
            into.seen.extend(gone.seen);
        }
        for item in s.questions.iter_mut().map(|q| &mut q.area).chain(s.decisions.iter_mut().map(|d| &mut d.area)) {
            if item.as_deref() == Some(&gone.id) {
                *item = first.clone();
            }
        }
        for area in &mut s.areas {
            area.after.retain(|a| *a != gone.id);
        }
        if s.active.as_deref() == Some(&gone.id) {
            s.active = None;
        }
    }
    Ok(unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_that_a_call_states_and_removes_stays() {
        let area = |id: &str| json!({ "id": id, "responsibility": "x", "places": ["a.rs"] });
        let mut s = State::default();
        revise(&mut s, &json!({ "areas": [area("one"), area("two"), area("three")] }), &|_| true, &|_| None).unwrap();
        revise(&mut s, &json!({ "areas": [area("one"), area("two")], "remove": ["two", "three"] }), &|_| true, &|_| None).unwrap();
        assert_eq!(s.areas.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    }

    #[test]
    fn a_reference_to_the_implementation_is_found() {
        let root = std::env::temp_dir().join(format!("piton-chat-traces-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/store.ts"), "").unwrap();
        let found = |text: &str| names_implementation(text, &root, Some("acme/notes"));
        assert_eq!(found("The rules live in src/store.ts."), Some("src/store.ts".into()));
        assert_eq!(found("See https://github.com/acme/notes for more."), Some("acme/notes".into()));
        // A file of the product, an unknown path and a route stay.
        assert_eq!(found("Settings are in .env, exports in out/notes.ts and the page is /notes."), None);
        assert!(circular("It works as the existing application does").is_some());
        assert!(circular("The order is the same as in the original application").is_some());
        assert!(circular("It uses the current application theme").is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
