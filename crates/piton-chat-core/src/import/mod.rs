//! The import of an existing code base into a specification.
//!
//! piton: CodebaseImport
//!
//! The import gives evidence and a task to the author of every other
//! request. [`inventory`] and `piton_source::flow` give the facts,
//! [`state`] keeps the progress, and [`evidence`] writes both for the
//! author. The operations that need the agent are in `turn.rs`.

pub mod compare;
pub mod evidence;
pub mod grammars;
pub mod inventory;
pub mod judge;
pub mod routes;
pub mod semantic;
pub mod state;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::provider::{BoxFuture, ToolSpec};
use crate::tools::{arg, arg_u64, Tool, ToolContext, ToolOutput};
use inventory::Analysis;
use piton_source::process::Cancel;
use state::{AreaState, State, Status};

/// Read-only: the evidence and the progress.
pub const EVIDENCE: &str = "import_evidence";
/// Changes of the state of the import.
pub const UPDATE: &str = "import_update";
/// The end of the work on an area.
pub const ADOPT: &str = "import_adopt";

/// The import of a session. The agent, the tools and the display share it,
/// so the display shows the progress while a turn runs.
#[derive(Default)]
pub struct Shared {
    state: Mutex<Option<State>>,
    analysis: Mutex<Option<Arc<Analysis>>>,
    /// True while a turn belongs to the import. No implementation starts.
    pub running: AtomicBool,
    /// True while the menu drives the import, without a message of the user.
    pub driven: AtomicBool,
    /// The user wrote to the author during this step of the menu.
    pub heard: AtomicBool,
    /// The files that the configuration hides from each tool.
    pub hidden: Mutex<Vec<String>>,
    /// The decision model of the user, if there is one.
    pub judge: Mutex<Option<judge::Judge>>,
    /// The user wants a pause after the current area.
    pub pause: AtomicBool,
}

impl Shared {
    /// The state now, from the file at the first use.
    pub fn state(&self, root: &Path) -> Result<Option<State>, String> {
        let mut held = self.state.lock().unwrap();
        if held.is_none() {
            *held = State::load(root)?;
        }
        Ok(held.clone())
    }

    /// The state that is in memory, for the display.
    pub fn peek(&self) -> Option<State> {
        self.state.lock().unwrap().clone()
    }

    pub fn set(&self, root: &Path, state: State) -> Result<(), String> {
        state.save(root)?;
        *self.state.lock().unwrap() = Some(state);
        Ok(())
    }

    /// Changes the state in one step and saves it.
    pub fn change<T>(&self, root: &Path, change: impl FnOnce(&mut State) -> Result<T, String>) -> Result<T, String> {
        let mut held = self.state.lock().unwrap();
        if held.is_none() {
            *held = State::load(root)?;
        }
        let mut next = held.clone().ok_or("no import runs in this project. Start one with import_update")?;
        let out = change(&mut next)?;
        next.save(root)?;
        *held = Some(next);
        Ok(out)
    }

    /// The analysis of the working tree as it is now. Unchanged files keep
    /// their facts.
    pub fn analysis(&self, root: &Path) -> Arc<Analysis> {
        let state = self.state(root).ok().flatten();
        let now = Analysis::read(root, state.as_ref(), &self.hidden.lock().unwrap().clone());
        let mut held = self.analysis.lock().unwrap();
        if let Some(before) = held.as_ref().filter(|a| a.revision == now.revision && a.indexes == now.indexes && a.languages() == now.languages()) {
            return before.clone();
        }
        if state.is_some() {
            let _ = now.store();
        }
        let now = Arc::new(now);
        *held = Some(now.clone());
        now
    }

    /// Ends each difference of a comparison that an implementation fixed.
    /// Gives the ids.
    // piton: CodeComparison.handoff
    pub fn settle_differences(&self, root: &Path) -> Vec<String> {
        let Ok(Some(state)) = self.state(root) else { return Vec::new() };
        if !state.questions.iter().any(|q| q.pending()) {
            return Vec::new();
        }
        let Ok(Some(ledger)) = crate::ledger::Ledger::load(root) else { return Vec::new() };
        let current = piton_dev::tools::Tools::new(root).snapshot();
        self.change(root, |s| Ok(compare::settle(s, &ledger, &current))).unwrap_or_default()
    }

    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Compares the evidence of the areas with the files now. An area whose
    /// files changed needs a new look; the others keep their result.
    // piton: ImportAdoption.durability
    pub fn refresh(&self, root: &Path) -> Result<Vec<String>, String> {
        if self.state(root)?.is_none() {
            return Ok(Vec::new());
        }
        let analysis = self.analysis(root);
        self.change(root, |state| {
            let mut changed = Vec::new();
            for area in &mut state.areas {
                let files: Vec<String> = area.seen.iter().filter(|(f, revision)| analysis.files.get(*f).is_none_or(|now| now.revision != **revision)).map(|(f, _)| f.clone()).collect();
                if files.is_empty() {
                    continue;
                }
                match area.state {
                    AreaState::Adopted => {
                        area.state = AreaState::Stale;
                        area.note = format!("changed since the adoption: {}", files.join(", "));
                        changed.push(area.title.clone());
                    }
                    AreaState::Analysed => area.state = AreaState::Discovered,
                    _ => {}
                }
            }
            if !changed.is_empty() && state.status == Status::Done {
                state.status = Status::Paused;
            }
            Ok(changed)
        })
    }
}

/// What the dialog before an import shows and offers.
pub struct Preview {
    pub text: String,
    pub state: Result<Option<State>, String>,
    /// The installed programs that can make an index.
    pub indexers: Vec<&'static str>,
    /// The grammars that the project needs and the user does not have.
    pub grammars: Vec<&'static piton_source::grammars::Entry>,
}

/// The preview before an import: what is there, and what a resume goes on
/// with. It changes nothing in the project.
// piton: CodebaseImport.interface
pub fn preview(root: &Path, hidden: &[String]) -> Preview {
    let state = State::load(root);
    let analysis = Analysis::read(root, state.as_ref().ok().and_then(|s| s.as_ref()), hidden);
    let mut text = evidence::summary(&analysis);
    text.push_str(&format!("{} entry points, {} functions and types, {} tests\n", analysis.entries().len(), analysis.files.values().filter(|f| f.role == inventory::Role::Source).map(|f| f.symbols.len()).sum::<usize>(), analysis.tests().len()));
    Preview { text, state, indexers: semantic::available(analysis.languages().keys()).into_iter().filter(|i| !analysis.indexes.contains(i)).map(|i| i.program).collect(), grammars: analysis.grammars() }
}

/// What stands in the way of an import of a project, if anything.
pub fn refusal(root: &Path) -> Option<String> {
    if root.parent().is_none() || std::env::var_os("HOME").is_some_and(|home| Path::new(&home) == root) {
        return Some("this is a home or a root directory, not a project".into());
    }
    if !root.is_dir() {
        return Some("this is no directory".into());
    }
    None
}

pub fn evidence_spec() -> ToolSpec {
    ToolSpec {
        name: EVIDENCE.into(),
        description: "Read the evidence of an import of existing software. status gives the progress, the questions and what is not covered. survey gives the entry points, the definitions and the observable outcomes. area gives the source, the conditions, the callers and the tests of one area. behaviours lists the outcomes of a file. backward shows what controls a line and where its values come from, across functions. forward shows what a line, a parameter, a field or a constant affects. index makes a compiler index where rust-analyzer, scip-typescript or scip-python is installed, and it gives exact callers. grammars downloads the parsers that the project needs and Piton does not have. Each answer names what it could not follow.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["status", "survey", "area", "behaviours", "backward", "forward", "index", "grammars"]},
                "area": {"type": "string", "description": "for area: its id"},
                "path": {"type": "string", "description": "for behaviours, backward and forward: the file"},
                "line": {"type": "integer", "description": "for backward and forward: the line of the outcome or the input"}
            },
            "required": ["action"],
            "additionalProperties": false
        }),
    }
}

pub fn update_spec() -> ToolSpec {
    ToolSpec {
        name: UPDATE.into(),
        description: "Change the state of an import of existing software. start begins or resumes an import of the project or of one subject; with compare, it compares the code with the specification that exists. areas records or revises areas of responsibility. begin makes one area active and gives its evidence and the guidance for it. question records what only the user can decide, with its weight and the declarations that it leaves open. decide records a decision that the user made. exclude leaves files out. pause ends the import for now. finish ends it after the review.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["start", "areas", "begin", "question", "decide", "exclude", "fail", "pause", "finish"]},
                "subject": {"type": "string", "description": "for start: the subject in the words of the user; absent for the whole project"},
                "compare": {"type": "boolean", "description": "for start: true when the user wants the code compared with the specification"},
                "areas": {
                    "type": "array",
                    "description": "for areas: an area with a known id replaces it",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string", "description": "a short stable name, such as order-cancellation"},
                            "title": {"type": "string"},
                            "responsibility": {"type": "string", "description": "what it must do for whom, with its contracts and rules"},
                            "technologies": {"type": "array", "items": {"type": "string"}, "description": "technologies, formats, algorithms and kinds of engineering that it needs"},
                            "places": {"type": "array", "items": {"type": "string"}, "description": "path or path#symbol, from all files that take part"},
                            "after": {"type": "array", "items": {"type": "string"}, "description": "ids of areas that come first"},
                            "later": {"type": "boolean", "description": "true for a neighbour: an operation or rule that the user did not name"},
                            "covers": {"type": "array", "items": {"type": "string"}, "description": "in a comparison: the declarations that already describe this area; none when no declaration does"}
                        },
                        "required": ["id", "title", "responsibility", "places"]
                    }
                },
                "remove": {"type": "array", "items": {"type": "string"}, "description": "for areas: ids that merged into others"},
                "area": {"type": "string", "description": "for begin, question, decide and fail: the id"},
                "text": {"type": "string", "description": "for question, decide and fail: the question, the decision or the reason. For finish: why the declarations that nothing adopted stay so"},
                "evidence": {"type": "string", "description": "for question: the places that disagree"},
                "options": {"type": "array", "items": {"type": "string"}, "description": "for question"},
                "question": {"type": "string", "description": "for decide: the id of the question that it answers"},
                "kind": {"type": "string", "enum": ["preserve", "free", "change"], "description": "for decide: keep the behaviour, leave the detail free, or change the software"},
                "declarations": {"type": "array", "items": {"type": "string"}, "description": "for question: the declarations that have the open behaviour in `undecided`; none when only a document or a test is wrong. For decide with change: the declarations that say the new behaviour"},
                "weight": {"type": "string", "enum": ["risk", "defect", "choice"], "description": "for question: risk can harm security, privacy or data; defect is wrong or contradictory for a user; choice has only acceptable answers"},
                "pattern": {"type": "string", "description": "for exclude: a path, a directory or a glob"}
            },
            "required": ["action"],
            "additionalProperties": false
        }),
    }
}

pub fn adopt_spec() -> ToolSpec {
    ToolSpec {
        name: ADOPT.into(),
        description: "End the work on an area: adopt its declarations as a description of the code that exists. Group the declarations and cite the places that have their behaviour. The harness checks the specification, each place and its connection, and names the texts and values of the cited code that no declaration has. Nothing is implemented.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "area": {"type": "string", "description": "the id of the area"},
                "groups": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "declarations": {"type": "array", "items": {"type": "string"}},
                            "explanation": {"type": "string", "description": "how the places have the behaviour"},
                            "evidence": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "path": {"type": "string"},
                                        "symbol": {"type": "string", "description": "a symbol of the file"},
                                        "contains": {"type": "string", "description": "a text of the file"},
                                        "property": {"type": "string", "description": "a property of the declaration whose value the file holds"}
                                    },
                                    "required": ["path"]
                                }
                            }
                        },
                        "required": ["declarations", "explanation", "evidence"]
                    }
                },
                "omitted": {"type": "string", "description": "after a first answer named missing texts and values: which ones stay out of the specification, and why"}
            },
            "required": ["area", "groups"],
            "additionalProperties": false
        }),
    }
}

/// The tool of the evidence.
pub struct Evidence;

impl Tool for Evidence {
    fn spec(&self) -> ToolSpec {
        evidence_spec()
    }

    fn read_only(&self) -> bool {
        true
    }

    /// The index runs a program, so it needs the permission of a command.
    /// A download asks for its site.
    fn action(&self, ctx: &ToolContext, input: &Value) -> Result<Option<crate::permissions::Action>, String> {
        use crate::permissions::Action;
        Ok(match arg(input, "action") {
            Some("index") => {
                let programs: Vec<&str> = semantic::available(ctx.import.analysis(&ctx.root).languages().keys()).iter().map(|i| i.program).collect();
                (!programs.is_empty()).then(|| Action::Run { command: format!("{} (index a copy of the project)", programs.join(" and ")) })
            }
            Some("grammars") => {
                let wanted = ctx.import.analysis(&ctx.root).grammars();
                (!wanted.is_empty()).then(|| Action::Web { kind: "grammar", target: grammars::describe(&wanted).1 })
            }
            _ => None,
        })
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        let (root, shared, input, cancel): (PathBuf, Arc<Shared>, Value, Cancel) = (ctx.root.clone(), ctx.import.clone(), input.clone(), cancel.clone());
        Box::pin(async move {
            if arg(&input, "action") == Some("grammars") {
                return match fetch_grammars(ctx).await {
                    Ok(text) => ToolOutput::ok("grammars", text),
                    Err(why) => ToolOutput::error(EVIDENCE, why),
                };
            }
            let out = tokio::task::spawn_blocking(move || answer(&root, &shared, &input, &cancel)).await.unwrap_or_else(|e| Err(e.to_string()));
            match out {
                Ok((summary, text)) => ToolOutput::ok(summary, ctx.finish_text(&text)),
                Err(why) => ToolOutput::error(EVIDENCE, why),
            }
        })
    }
}

/// Downloads what the project needs. The user agreed before.
async fn fetch_grammars(ctx: &ToolContext) -> Result<String, String> {
    if ctx.web.settings().mode == crate::web::Mode::Off {
        return Err("web access is off in the settings, so no grammar can come. The line scan stays".into());
    }
    let wanted = ctx.import.analysis(&ctx.root).grammars();
    if wanted.is_empty() {
        return Ok("The project needs no other grammar from the catalogue.".into());
    }
    let failed = grammars::fetch(&wanted).await;
    let limits = ctx.import.analysis(&ctx.root).limits().join("\n");
    let left = if failed.is_empty() { format!("The parsers for {} are here.", grammars::describe(&wanted).0) } else { format!("{}. The line scan stays for these.", failed.join(". ")) };
    Ok(format!("{left}\n{limits}"))
}

fn answer(root: &Path, shared: &Shared, input: &Value, cancel: &Cancel) -> Result<(String, String), String> {
    let action = arg(input, "action").unwrap_or("status");
    let state = shared.state(root)?;
    let place = || -> Result<(String, usize), String> {
        let path = arg(input, "path").ok_or("`path` is missing")?.trim_start_matches("./").to_string();
        let line = arg_u64(input, "line").ok_or("`line` is missing")? as usize;
        Ok((path, line))
    };
    let label = action.to_string();
    match action {
        "status" => match state {
            None => Ok((label, "No import runs in this project. import_update with start begins one.".into())),
            Some(_) => {
                shared.refresh(root)?;
                let state = shared.state(root)?.unwrap_or_default();
                Ok((label, evidence::status(&state, Some(&shared.analysis(root)))))
            }
        },
        "survey" => Ok((label, evidence::survey(&shared.analysis(root)))),
        "area" => {
            let id = arg(input, "area").ok_or("`area` is missing")?;
            let (text, title) = look(root, shared, id)?;
            Ok((format!("{label} {title}"), text))
        }
        "behaviours" => {
            let path = arg(input, "path").ok_or("`path` is missing")?.trim_start_matches("./").to_string();
            let analysis = shared.analysis(root);
            let facts = analysis.files.get(&path).ok_or_else(|| format!("{path} is not in the analysis"))?;
            let lines: Vec<String> = facts.behaviours.iter().map(|b| format!("{}:{} {} in {}: {}", b.file, b.line, b.kind, b.within, b.text)).collect();
            Ok((format!("{label} {path}"), if lines.is_empty() { "The analysis found no observable outcome here. It can miss one.".into() } else { lines.join("\n") }))
        }
        "backward" | "forward" => {
            let (path, line) = place()?;
            if !path.ends_with(".rs") {
                return Err(format!("{path}: slices exist for Rust only. find_symbol gives the callers and the callees by name, and read gives the source."));
            }
            let analysis = shared.analysis(root);
            let slice = if action == "backward" { analysis.project().backward(&path, line)? } else { analysis.project().forward(&path, line)? };
            Ok((format!("{label} {path}:{line}"), slice.render()))
        }
        "index" => {
            let analysis = shared.analysis(root);
            let made = semantic::index_all(root, &analysis, cancel);
            if made.is_empty() {
                let programs: Vec<&str> = semantic::INDEXERS.iter().filter(|i| analysis.languages().keys().any(|l| i.languages.contains(&l.as_str()))).map(|i| i.program).collect();
                return match programs[..] {
                    _ if !analysis.indexes.is_empty() => Ok((label, "The index of this content exists.".into())),
                    [] => Err("there is no indexer for the languages of this project".into()),
                    _ => Err(format!("{} is not installed here. The other analysis stays, and it names what it could not resolve", programs.join(" or "))),
                };
            }
            let results: Vec<String> = made.iter().map(|(program, r)| match r {
                Ok(()) => format!("{program} made an index."),
                Err(why) => format!("{program} made no index: {why}."),
            }).collect();
            Ok((label, format!("{}\n{}", results.join("\n"), shared.analysis(root).limits().join("\n"))))
        }
        other => Err(format!("there is no action `{other}`")),
    }
}

/// The evidence of an area. The state keeps the revisions that the author
/// saw.
pub fn look(root: &Path, shared: &Shared, id: &str) -> Result<(String, String), String> {
    let analysis = shared.analysis(root);
    let state = shared.state(root)?.ok_or("no import runs in this project")?;
    let area = state.area(id).ok_or_else(|| unknown_area(&state, id))?;
    let (text, shown) = evidence::area(&state, area, &analysis);
    let title = area.title.clone();
    shared.change(root, |state| {
        if let Some(area) = state.area_mut(id) {
            for file in shown {
                if let Some(facts) = analysis.files.get(&file) {
                    area.seen.insert(file, facts.revision.clone());
                }
            }
            if matches!(area.state, AreaState::Discovered | AreaState::Failed | AreaState::Later) {
                area.state = AreaState::Analysed;
            }
        }
        Ok(())
    })?;
    Ok((text, title))
}

pub fn unknown_area(state: &State, id: &str) -> String {
    format!("there is no area `{id}`. The areas: {}", state.areas.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(", "))
}
