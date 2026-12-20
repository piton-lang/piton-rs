//! The discovery of knowledge: a small model request that walks the
//! knowledge tree and chooses what a message needs.
//!
//! piton: InstructionLibrary.assistance
//! piton: KnowledgeTree.selection
//!
//! The first step holds the instructions of the reference guidance
//! KnowledgeSelector, the map of the tree, the best matches of the search,
//! the facts of the project and the message. An answer can open branches.
//! The next step then shows their contents. The request has no tools. The
//! harness validates each answer as data. Any failure leaves the last valid
//! answer, else the deterministic selection.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::guidance::{Library, Selection, Signals, Terms, ALL};
use crate::provider::{Message, Provider, Request, Role, Usage};
use crate::tree::{Found, Source, Tree};

/// The most primary and supporting choices of an answer.
const PRIMARY: usize = 8;
const SUPPORTING: usize = 8;

/// The most priorities and missing needs of an answer.
const NOTES: usize = 5;

/// The most disciplines of an overview.
const OVERVIEWS: usize = 3;

/// The most steps of a selection.
pub const STEPS: usize = 4;

/// The most branches that one step opens.
const OPENED: usize = 6;

/// The end of the note on an invented name.
const UNKNOWN: &str = "is not in the tree";

/// The most characters of a reason or a priority.
const REASON: usize = 160;

/// The time that one step can take. Each message waits for it.
pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(12);

/// The mode of knowledge selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Deterministic,
    Auto,
    Assisted,
}

impl Mode {
    /// The mode of the settings. Auto applies without a choice.
    pub fn of(settings: &crate::guidance::Settings) -> Mode {
        match settings.selection.as_deref() {
            Some("auto") => Mode::Auto,
            Some("assisted") => Mode::Assisted,
            Some(_) => Mode::Deterministic,
            None => Mode::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Deterministic => "deterministic",
            Mode::Auto => "auto",
            Mode::Assisted => "assisted",
        }
    }
}

/// Whether a message calls the model: `Ok` with the reason to ask, or `Err`
/// with the reason not to. Each message asks, because only the tree shows
/// what there is for it.
// piton: InstructionLibrary.assistance
pub fn decide(mode: Mode, signals: &Signals, selection: &Selection) -> Result<String, String> {
    if mode == Mode::Deterministic {
        return Err("guidance_selection is deterministic".into());
    }
    if signals.text.split_whitespace().count() <= 2 {
        return Err("a message of one or two words".into());
    }
    Ok(selection.tier.label().to_string())
}

/// One item or discipline that a discovery chose. The reason is a text of the
/// model: the harness shows it to the user and puts it in no prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// The name in the tree, such as `EguiLayout` or `src/app.rs`.
    pub id: String,
    /// The same name, for the library.
    pub name: String,
    pub reason: String,
}

/// The validated answer of a discovery with its origin. The task keeps it
/// for each role until the task or the catalogue changes.
// piton: InstructionLibrary.assistance
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Discovery {
    pub primary: Vec<Choice>,
    pub supporting: Vec<Choice>,
    /// What the user puts first, as the model read it. Shown only.
    pub priorities: Vec<String>,
    /// The chosen items outside the library: declarations, files, skills,
    /// documents and dependencies.
    #[serde(default)]
    pub project: Vec<Choice>,
    /// The branches that the answer wants to see before it decides.
    #[serde(default)]
    pub open: Vec<String>,
    /// The branches that the steps opened.
    #[serde(default)]
    pub opened: Vec<String>,
    /// The count of requests.
    #[serde(default)]
    pub steps: usize,
    /// The branches whose contents the user asks for, or `all`.
    #[serde(default)]
    pub overview: Vec<String>,
    /// Choices whose package the project lacks.
    pub missing: Vec<Choice>,
    /// Needs that the catalogue does not cover.
    pub unavailable: Vec<String>,
    /// What the validation removed.
    pub ignored: Vec<String>,
    /// True when the message asks for a solution, false when there is nothing
    /// to choose. Nothing when the answer does not say it.
    // piton: StrategyComparison.moment
    #[serde(default)]
    pub solution: Option<bool>,
    /// True for a question. It does not replace the discovery of the task.
    #[serde(default)]
    pub question: bool,
    /// The discovery of the task that a question interrupted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<Discovery>>,
    /// The key of the library and the permissions of the decision.
    pub key: String,
    /// The fingerprint of the request of the user.
    pub task: String,
    /// Why the harness asked.
    pub why: String,
    pub model: String,
    pub elapsed_ms: u64,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cost: Option<f64>,
}

impl Discovery {
    pub fn choices(&self) -> impl Iterator<Item = &Choice> {
        self.primary.iter().chain(&self.supporting)
    }

    pub fn is_empty(&self) -> bool {
        self.primary.is_empty() && self.supporting.is_empty() && self.project.is_empty() && self.overview.is_empty()
    }

    /// The lines for a person: the choices, the reasons and the cost.
    // piton: ContextInspector.discovery
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!("discovery by {} ({}): {}", self.model, self.why, self.account())];
        for (label, list) in [("primary", &self.primary), ("supporting", &self.supporting), ("project", &self.project), ("not installed", &self.missing)] {
            for c in list {
                let reason = if c.reason.is_empty() { String::new() } else { format!(": {}", c.reason) };
                out.push(format!("  {label} {}{reason}", c.id));
            }
        }
        if !self.opened.is_empty() {
            out.push(format!("  opened {}", self.opened.join(", ")));
        }
        for name in &self.overview {
            out.push(format!("  contents of {name}"));
        }
        if self.is_empty() && self.missing.is_empty() {
            out.push("  nothing in the tree fits this message".into());
        }
        for p in &self.priorities {
            out.push(format!("  priority of the user: {p}"));
        }
        for need in &self.unavailable {
            out.push(format!("  the tree lacks: {need}"));
        }
        if !self.ignored.is_empty() {
            out.push(format!("  ignored: {}", self.ignored.join("; ")));
        }
        out
    }

    /// The time, the usage and the cost of the request.
    pub fn account(&self) -> String {
        let count = |n: Option<u64>| n.map(|n| n.to_string()).unwrap_or_else(|| "unknown".into());
        let cost = self.cost.map(|c| format!("${c:.4}")).unwrap_or_else(|| "unknown cost".into());
        let steps = self.steps.max(1);
        format!("{steps} request{}, {:.1} s, {} input and {} output tokens, {cost}", if steps == 1 { "" } else { "s" }, self.elapsed_ms as f64 / 1000.0, count(self.input), count(self.output))
    }
}

/// The facts of the project, with the constraints apart from what happens
/// to be there.
fn facts(signals: &Signals) -> String {
    let mut out = String::new();
    if signals.tasks.contains("new-project") {
        out.push_str("The project has no source code yet.\n");
    }
    let mut constraint = String::new();
    for line in signals.context.lines() {
        if constraint.len() + line.len() > 2_500 {
            constraint.push_str("(shortened)\n");
            break;
        }
        constraint.push_str(line);
        constraint.push('\n');
    }
    if !constraint.trim().is_empty() {
        out.push_str(&format!("Constraints: the earlier request that this task continues, and what the specification says about the work:\n{}\n", constraint.trim()));
    }
    let list = |set: &BTreeSet<String>| set.iter().take(40).cloned().collect::<Vec<_>>().join(", ");
    if !signals.languages.is_empty() {
        out.push_str(&format!("Present in the project, languages of files: {}\n", list(&signals.languages)));
    }
    if !signals.dependencies.is_empty() {
        out.push_str(&format!("Present in the project, dependencies of manifests: {}\n", list(&signals.dependencies)));
    }
    if out.is_empty() {
        out.push_str("none\n");
    }
    out
}

/// What a selection is for.
#[derive(Debug, Clone, Copy)]
pub enum Task<'a> {
    /// The message of the user.
    Message(&'a str),
    /// The specification of a handoff, with its brief.
    Work(&'a str),
}

/// The label of the work of a handoff in a request.
pub const WORK: &str = "The work that the implementer gets";

/// The form of the answer.
fn form() -> Value {
    json!({"kind": "solution, clear or other", "open": ["<branch to see first>"], "primary": [{"id": "<name of the tree>", "reason": "<short>"}], "supporting": [{"id": "<name of the tree>", "reason": "<short>"}], "project": [{"id": "<name of the tree>", "reason": "<short>"}], "overview": ["<branch, or all>"], "priorities": ["<words of the user>"], "unavailable": ["<short>"]})
}

/// A long text with its start and its end. They hold the purpose and the
/// last corrections.
fn ends(text: &str, start: usize, end: usize) -> String {
    let count = text.chars().count();
    if count <= start + end {
        return text.to_string();
    }
    let head: String = text.chars().take(start).collect();
    let tail: String = text.chars().skip(count - end).collect();
    format!("{head}\n(shortened)\n{tail}")
}

/// The system prompt and the user text of the first step. The form and the
/// map come first, so that a provider can cache them.
pub fn prompt(library: &Library, tree: &Tree, signals: &Signals, task: Task) -> Option<(String, String)> {
    let system = library.get("KnowledgeSelector")?.text.clone();
    let (label, task) = match task {
        Task::Message(text) => ("The message", ends(text.trim(), 4_000, 2_000)),
        Task::Work(text) => (WORK, ends(text.trim(), 12_000, 3_000)),
    };
    let matches = tree.matches(&task);
    let matches = if matches.is_empty() { "none\n".to_string() } else { matches };
    let user = format!("Form of the answer:\n{}\n\nThe map of the knowledge tree:\n{}\nFacts of the project:\n{}\nItems anywhere in the tree whose words match the message:\n{matches}\n{label}:\n{task}", form(), tree.map(), facts(signals));
    Some((system, crate::secrets::redact(&user, &[])))
}

/// The text of a next step: the contents of the branches that the last
/// answer opened.
fn next(tree: &Tree, open: &[String], last: bool) -> String {
    let contents: Vec<String> = open.iter().filter_map(|id| tree.opened(id, (crate::tree::STEP / open.len()).max(crate::tree::BRANCH))).collect();
    let end = if last { "This is the last step: open nothing." } else { "Open more only when a choice needs it." };
    crate::secrets::redact(&format!("The branches that you opened:\n\n{}\nAnswer again in the same form, with your whole choice. {end}", contents.join("\n")), &[])
}

fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line: String = line.chars().filter(|c| !c.is_control()).collect();
    if line.chars().count() > REASON {
        return format!("{}...", line.chars().take(REASON).collect::<String>());
    }
    line
}

/// Validates an answer: known names, no duplicate, no conflict and
/// no list past its bound.
pub fn validate(library: &Library, tree: &Tree, value: &Value, signals: &Signals) -> Result<Discovery, String> {
    const LISTS: [&str; 7] = ["open", "primary", "supporting", "project", "overview", "priorities", "unavailable"];
    if !value.is_object() || LISTS[..5].iter().all(|k| value.get(k).is_none()) {
        return Err("the answer has no open, primary, supporting, project or overview".into());
    }
    for key in LISTS {
        if value.get(key).is_some_and(|v| !v.is_array()) {
            return Err(format!("{key} is not a list"));
        }
    }
    let terms = Terms::new(signals, &library.disciplines(signals.role));
    let weight = |name: &str| {
        library.get(name).map_or(0, |d| {
            let technologies: Vec<String> = d.technologies().map(|t| t.to_lowercase()).collect();
            if technologies.iter().any(|t| terms.required.contains(t)) {
                3
            } else if technologies.iter().any(|t| terms.requested.contains(t)) {
                2
            } else {
                usize::from(d.words.iter().any(|w| terms.direct(w)))
            }
        })
    };
    // A model can repeat a mark of the list, or put a path before a name.
    let clean = |id: &str| -> String {
        let id = id.trim().trim_start_matches(['-', '+', ' ']).trim().to_string();
        let last = id.rsplit('/').next().unwrap_or("");
        if tree.get(&id).is_none() && !last.is_empty() && library.get(last).is_some() { last.to_string() } else { id }
    };
    let mut out = Discovery::default();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut ignored: Vec<String> = Vec::new();
    let mut overview: Vec<String> = Vec::new();
    for (key, most) in [("primary", PRIMARY), ("supporting", SUPPORTING)] {
        let mut list: Vec<Choice> = Vec::new();
        // The source of an item decides its place, not the list of the answer.
        let more = value.get("project").filter(|_| key == "supporting");
        for item in [value.get(key), more].into_iter().flatten().filter_map(Value::as_array).flatten() {
            let id = clean(item.get("id").and_then(Value::as_str).or(item.as_str()).unwrap_or(""));
            let Some(found) = tree.get(&id) else {
                ignored.push(format!("{} {UNKNOWN}", short(&id)));
                continue;
            };
            let name = match &found {
                Found::Item(item) => item.id.clone(),
                Found::Branch { id, .. } => id.to_string(),
            };
            if !taken.insert(name.clone()) {
                ignored.push(format!("{name} came twice"));
                continue;
            }
            let reason = short(item.get("reason").and_then(Value::as_str).unwrap_or(""));
            let choice = Choice { id: name.clone(), name: name.clone(), reason };
            match found {
                Found::Item(item) if item.excluded => {
                    out.missing.push(choice);
                    continue;
                }
                Found::Item(item) if item.source != Source::Knowledge => {
                    out.project.push(choice);
                    continue;
                }
                // piton: KnowledgeTree.selection
                // A branch without knowledge of its own means its contents.
                Found::Branch { discipline, .. } if !discipline || library.entries_of(&name).is_empty() => {
                    overview.push(name);
                    continue;
                }
                _ => {}
            }
            let against = |a: &str, b: &str| library.get(a).is_some_and(|e| e.conflicts.iter().any(|c| c == b));
            if let Some(other) = out.primary.iter().chain(&list).find(|c| against(&c.name, &name) || against(&name, &c.name)) {
                ignored.push(format!("{name} conflicts with {}", other.id));
                continue;
            }
            list.push(choice);
        }
        // piton: InstructionLibrary.assistance
        // The bound applies after the rank: what the work requires, then
        // what its words concern, then the order of the answer.
        list.sort_by_key(|c| std::cmp::Reverse(weight(&c.name)));
        for past in list.split_off(list.len().min(most)) {
            ignored.push(format!("{} is past the bound of {most}", past.id));
        }
        if key == "primary" {
            out.primary = list;
        } else {
            out.supporting = list;
        }
    }
    for past in out.project.split_off(out.project.len().min(PRIMARY + SUPPORTING)) {
        ignored.push(format!("{} is past the bound of {}", past.id, PRIMARY + SUPPORTING));
    }
    let names = |key: &str| value.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(clean).collect::<Vec<String>>();
    // piton: InstructionLibrary.assistance
    for id in names("overview").into_iter().chain(overview) {
        let name = match tree.get(&id) {
            Some(Found::Branch { id, .. }) => id.to_string(),
            None if id == ALL => ALL.to_string(),
            _ => {
                ignored.push(format!("{} {UNKNOWN}", short(&id)));
                continue;
            }
        };
        if !out.overview.contains(&name) {
            out.overview.push(name);
        }
    }
    // The map names each area already.
    if out.overview.iter().any(|n| n == ALL) {
        out.overview = vec![ALL.to_string()];
    }
    out.overview.truncate(OVERVIEWS);
    for id in names("open") {
        match tree.get(&id) {
            Some(Found::Branch { id, .. }) if !out.open.iter().any(|o| o == id) => out.open.push(id.to_string()),
            Some(_) => {}
            None => ignored.push(format!("{} {UNKNOWN}", short(&id))),
        }
    }
    out.open.truncate(OPENED);
    let texts = |key: &str| -> Vec<String> { value.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(short).filter(|t| !t.is_empty()).take(NOTES).collect() };
    out.priorities = texts("priorities");
    out.unavailable = texts("unavailable");
    out.ignored = ignored;
    out.solution = match value.get("kind").and_then(Value::as_str) {
        Some("solution") => Some(true),
        Some("clear" | "other") => Some(false),
        _ => None,
    };
    Ok(out)
}

/// Parses the text of an answer: the JSON object in it.
pub fn parse(text: &str, library: &Library, tree: &Tree, signals: &Signals) -> Result<Discovery, String> {
    let start = text.find('{').ok_or("the answer has no JSON object")?;
    let end = text.rfind('}').filter(|e| *e > start).ok_or("the answer has no whole JSON object")?;
    let value: Value = serde_json::from_str(&text[start..=end]).map_err(|e| format!("the answer is not JSON: {e}"))?;
    let found = validate(library, tree, &value, signals)?;
    // An answer with invented names only is no answer.
    if found.is_empty() && found.open.is_empty() && found.missing.is_empty() && found.ignored.iter().any(|i| i.ends_with(UNKNOWN)) {
        return Err("the answer names nothing of the tree".into());
    }
    Ok(found)
}

/// The parameters of the request.
pub struct Call<'a> {
    pub provider: &'a dyn Provider,
    pub model: String,
    pub max_tokens: u32,
    pub params: crate::provider::Params,
    pub options: serde_json::Map<String, Value>,
    /// The cancel of the turn. Esc stops the discovery too.
    pub cancel: piton_source::process::Cancel,
    pub timeout: std::time::Duration,
}

/// How a discovery ended.
pub enum End {
    Found(Discovery),
    /// The reason of the deterministic selection.
    Fallback(String),
    /// The user stopped the turn.
    Cancelled,
}

/// One request of a selection, for the ledger.
pub struct Step {
    /// The usage that the provider reported, or `None` without an answer.
    pub usage: Option<Usage>,
    /// The estimated tokens of the request, for a provider that reports none.
    pub size: u64,
    pub elapsed_ms: u64,
}

/// The result of a selection with each of its requests.
pub struct Answer {
    pub end: End,
    pub steps: Vec<Step>,
    /// The time that the message waited.
    pub elapsed_ms: u64,
}

/// Selects with two equal walks at the same time, and joins their choices.
/// One answer often leaves out what another has.
// piton: KnowledgeTree.selection
pub async fn discover(call: &Call<'_>, library: &Library, tree: &Tree, signals: &Signals, task: Task<'_>) -> Answer {
    let started = std::time::Instant::now();
    let (first, second) = futures::join!(walk(call, library, tree, signals, task), walk(call, library, tree, signals, task));
    let end = match (first.end, second.end) {
        (End::Cancelled, _) | (_, End::Cancelled) => End::Cancelled,
        (End::Found(a), End::Found(b)) => End::Found(join(library, a, b)),
        (End::Found(mut found), End::Fallback(why)) | (End::Fallback(why), End::Found(mut found)) => {
            found.ignored.push(format!("one of two walks failed: {why}"));
            End::Found(found)
        }
        (End::Fallback(why), End::Fallback(_)) => End::Fallback(why),
    };
    let steps: Vec<Step> = first.steps.into_iter().chain(second.steps).collect();
    let end = match end {
        End::Found(mut found) => {
            found.steps = steps.len();
            End::Found(found)
        }
        end => end,
    };
    Answer { end, steps, elapsed_ms: started.elapsed().as_millis() as u64 }
}

/// The choices of both answers. Those that both made come first, and a
/// primary choice of one answer stays primary.
fn join(library: &Library, a: Discovery, b: Discovery) -> Discovery {
    let names = |d: &Discovery| -> BTreeSet<String> { d.primary.iter().chain(&d.supporting).chain(&d.project).map(|c| c.name.clone()).collect() };
    let (in_a, in_b) = (names(&a), names(&b));
    let mut out = Discovery::default();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let against = |x: &str, y: &str| library.get(x).is_some_and(|e| e.conflicts.iter().any(|c| c == y));
    let mut gather = |first: Vec<Choice>, second: Vec<Choice>, held: &[Choice], ignored: &mut Vec<String>| {
        let mut list: Vec<Choice> = Vec::new();
        for choice in first.into_iter().chain(second) {
            if !taken.insert(choice.name.clone()) {
                continue;
            }
            if let Some(other) = held.iter().chain(&list).find(|c| against(&c.name, &choice.name) || against(&choice.name, &c.name)) {
                ignored.push(format!("{} conflicts with {}", choice.id, other.id));
                continue;
            }
            list.push(choice);
        }
        list.sort_by_key(|c| !(in_a.contains(&c.name) && in_b.contains(&c.name)));
        list
    };
    out.ignored = a.ignored;
    out.ignored.extend(b.ignored);
    out.primary = gather(a.primary, b.primary, &[], &mut out.ignored);
    out.supporting = gather(a.supporting, b.supporting, &out.primary, &mut out.ignored);
    out.project = gather(a.project, b.project, &[], &mut out.ignored);
    out.missing = gather(a.missing, b.missing, &[], &mut out.ignored);
    let union = |a: Vec<String>, b: Vec<String>| {
        let mut list = a;
        for item in b {
            if !list.contains(&item) {
                list.push(item);
            }
        }
        list
    };
    out.overview = union(a.overview, b.overview);
    // Everything is the map only, so a named branch says more.
    if out.overview.iter().any(|n| n != ALL) {
        out.overview.retain(|n| n != ALL);
    }
    out.overview.truncate(OVERVIEWS);
    out.opened = union(a.opened, b.opened);
    out.priorities = union(a.priorities, b.priorities);
    out.priorities.truncate(NOTES);
    // One answer that sees a solution is enough.
    out.solution = match (a.solution, b.solution) {
        (Some(a), Some(b)) => Some(a || b),
        (Some(true), None) | (None, Some(true)) => Some(true),
        _ => None,
    };
    out.unavailable = union(a.unavailable, b.unavailable);
    out.unavailable.truncate(NOTES);
    out
}

/// One walk with its requests.
struct Walk {
    end: End,
    steps: Vec<Step>,
}

/// Walks the tree: each step shows more of it, until an answer opens
/// nothing.
// piton: KnowledgeTree.selection
async fn walk(call: &Call<'_>, library: &Library, tree: &Tree, signals: &Signals, task: Task<'_>) -> Walk {
    let mut steps: Vec<Step> = Vec::new();
    let Some((system, user)) = prompt(library, tree, signals, task) else {
        return Walk { end: End::Fallback("the library has no KnowledgeSelector".into()), steps };
    };
    let mut messages = vec![Message::user(user)];
    let mut best: Option<Discovery> = None;
    let mut opened: Vec<String> = Vec::new();
    let failed = loop {
        let started = std::time::Instant::now();
        let size = crate::usage::estimate_tokens(&system) + messages.iter().map(|m| crate::usage::estimate_tokens(&m.text())).sum::<u64>();
        let request = Request { model: call.model.clone(), system: system.clone(), tools: Vec::new(), messages: messages.clone(), max_tokens: call.max_tokens, params: call.params.clone(), options: call.options.clone() };
        let cancel = call.cancel.clone();
        let mut ignore = |_event: crate::provider::Event| {};
        // piton: ExecutionReliability.waits
        // The time limit drops the request. The cancel of the turn stays.
        let result = tokio::time::timeout(call.timeout, call.provider.stream(&request, &cancel, &mut ignore)).await;
        let mut step = Step { usage: None, size, elapsed_ms: started.elapsed().as_millis() as u64 };
        let text = match result {
            Err(_) => {
                steps.push(step);
                break format!("no answer in {} seconds", call.timeout.as_secs_f32());
            }
            Ok(Err(crate::provider::ProviderError::Cancelled { .. })) => {
                steps.push(step);
                return Walk { end: End::Cancelled, steps };
            }
            Ok(Err(error)) => {
                steps.push(step);
                break error.to_string();
            }
            Ok(Ok(answer)) => {
                step.usage = Some(answer.usage);
                steps.push(step);
                answer.message.text()
            }
        };
        let mut found = match parse(&text, library, tree, signals) {
            Ok(found) => found,
            Err(why) => break why,
        };
        let mut open = std::mem::take(&mut found.open);
        open.retain(|id| !opened.contains(id));
        opened.extend(open.iter().cloned());
        // An answer that only opens branches is not a choice yet.
        if best.is_none() || !found.is_empty() || open.is_empty() {
            best = Some(found);
        }
        if open.is_empty() || steps.len() >= STEPS {
            break String::new();
        }
        messages.push(Message { role: Role::Assistant, content: vec![crate::provider::Block::Text { text }] });
        messages.push(Message::user(next(tree, &open, steps.len() + 1 >= STEPS)));
    };
    let end = match best {
        // The last valid choice stands when a later step fails.
        Some(mut found) if failed.is_empty() || !found.is_empty() => {
            if !failed.is_empty() {
                found.ignored.push(format!("a later step failed: {failed}"));
            }
            found.opened = opened;
            End::Found(found)
        }
        _ => End::Fallback(failed),
    };
    Walk { end, steps }
}

/// The key of a decision apart from its task: the library with its
/// packages, the settings and the tools that the permissions give.
pub fn key(signals: &Signals, library: &Library) -> String {
    let settings = &library.settings;
    let names: Vec<&str> = library.entries.iter().filter(|e| e.level == "discipline" || e.listed()).map(|e| e.name.as_str()).collect();
    let joined = format!("{}\0{}\0{:?}\0{:?}\0{:?}\0{:?}", library.fingerprint, names.join(","), library.packages, settings.exclude, settings.selection_model, signals.tools);
    piton_source::revision(joined.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guidance::Role;

    fn library() -> Library {
        let mut library = Library::bundled().unwrap();
        library.activate();
        library
    }

    // piton: InstructionLibrary.assistance
    /// The answer is data: the harness drops an invented name, a repeated
    /// one and a name past the bound, and keeps the rest.
    #[test]
    fn only_known_names_survive() {
        let library = library();
        let tree = crate::tree::of_library(&library);
        let signals = Signals::new(Role::Author);
        let value = json!({"primary": [{"id": "egui/EguiDevelopment", "reason": "The\nUI"}, {"id": "egui/Invented"}, {"id": "RustEngineering", "reason": "x".repeat(400)}], "supporting": [{"id": "EguiDevelopment"}, {"id": "Animation"}], "priorities": ["Motion first"], "unavailable": ["Audio"]});
        let found = validate(&library, &tree, &value, &signals).unwrap();
        assert_eq!(found.primary.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["EguiDevelopment", "RustEngineering"]);
        assert_eq!(found.primary[0].reason, "The UI");
        assert!(found.primary[1].reason.len() < 200);
        assert_eq!(found.supporting.len(), 1);
        assert_eq!(found.ignored.len(), 2, "{:?}", found.ignored);
        for (text, why) in [("no json here", "no object"), (r#"{"primary": [{"id": "x/Y"}]}"#, "only invented names"), (r#"{"primary": [{"id": "#, "cut"), (r#"{"primary": "rust"}"#, "not a list")] {
            assert!(parse(text, &library, &tree, &signals).is_err(), "{why}");
        }
        assert!(parse(r#"{"primary": [], "supporting": []}"#, &library, &tree, &signals).unwrap().is_empty(), "an empty answer is valid");
        let many: Vec<Value> = tree.items().map(|i| json!({"id": i.id})).collect();
        assert_eq!(validate(&library, &tree, &json!({"primary": many}), &signals).unwrap().primary.len(), PRIMARY);
    }

    // piton: InstructionLibrary.assistance
    /// An overview names branches of the tree, or everything. A chosen
    /// branch without knowledge of its own gives its contents.
    #[test]
    fn an_overview_holds_known_branches() {
        let library = library();
        let tree = crate::tree::of_library(&library);
        let signals = Signals::new(Role::Author);
        let found = validate(&library, &tree, &json!({"overview": ["interface/VisualDesign", "Invented", "CdeMotif"]}), &signals).unwrap();
        assert_eq!(found.overview, ["VisualDesign"]);
        assert_eq!(found.ignored.len(), 2);
        let found = validate(&library, &tree, &json!({"overview": ["VisualDesign", "all"]}), &signals).unwrap();
        assert_eq!(found.overview, ["all"]);
        let found = validate(&library, &tree, &json!({"primary": ["InterfaceWork"]}), &signals).unwrap();
        assert_eq!((found.overview, found.primary.len()), (vec!["InterfaceWork".to_string()], 0));
    }

    fn call<'a>(provider: &'a crate::provider::mock::Mock) -> Call<'a> {
        Call { provider, model: "m".into(), max_tokens: 1000, params: Default::default(), options: Default::default(), cancel: piton_source::process::Cancel::new(), timeout: TIMEOUT }
    }

    // piton: KnowledgeTree.selection
    /// A step shows the branches that the last answer opened. The steps
    /// have a bound, and a failed step leaves the last valid choice.
    #[tokio::test]
    async fn a_selection_walks_the_tree() {
        use crate::provider::mock::Mock;
        let library = library();
        let tree = crate::tree::of_library(&library);
        let signals = Signals::new(Role::Author);
        let mock = Mock::new(vec![Mock::text(r#"{"open": ["HistoricalInterfaces"]}"#), Mock::text(r#"{"primary": [{"id": "BeOs"}]}"#)]);
        let answer = discover(&call(&mock), &library, &tree, &signals, Task::Message("A style")).await;
        let End::Found(found) = answer.end else { panic!("no choice") };
        assert_eq!((found.primary[0].id.as_str(), found.steps, answer.steps.len()), ("BeOs", 4, 4));
        let requests = mock.requests.lock().unwrap().clone();
        assert!(requests[1].messages.len() == 3 && requests[1].messages[2].text().contains("- BeOs: "));

        let mock = Mock::new(vec![Mock::text(r#"{"open": ["HistoricalInterfaces"], "primary": [{"id": "BeOs"}]}"#), Mock::text("hm")]);
        let End::Found(found) = discover(&call(&mock), &library, &tree, &signals, Task::Message("A style")).await.end else { panic!("no choice") };
        assert!(found.primary[0].id == "BeOs" && found.ignored.iter().any(|i| i.contains("a later step failed")));

        let mock = Mock::new(vec![Mock::text(r#"{"open": ["HistoricalInterfaces"]}"#), Mock::text("hm")]);
        assert!(matches!(discover(&call(&mock), &library, &tree, &signals, Task::Message("A style")).await.end, End::Fallback(_)));

        let open = ["HistoricalInterfaces", "VisualDesign", "Accessibility", "Animation", "Rendering"].map(|b| Mock::text(&json!({"open": [b]}).to_string()));
        let mock = Mock::new(open.into());
        let answer = discover(&call(&mock), &library, &tree, &signals, Task::Message("A style")).await;
        assert_eq!(answer.steps.len(), 2 * STEPS);
    }

    // piton: KnowledgeTree.selection
    /// Two walks give the choices of both, the common ones first. One that
    /// fails leaves the other.
    #[tokio::test]
    async fn two_walks_join_their_choices() {
        use crate::provider::mock::Mock;
        let library = library();
        let tree = crate::tree::of_library(&library);
        let signals = Signals::new(Role::Author);
        let ids = |list: &[Choice]| list.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let first = r#"{"primary": [{"id": "BeOs"}, {"id": "Animation"}], "supporting": [{"id": "VisualDesign"}], "overview": ["all"]}"#;
        for (second, primary, supporting, overview) in [
            (Mock::text(r#"{"primary": [{"id": "VisualDesign"}, {"id": "Animation"}], "project": [{"id": "ModalFocus"}], "overview": ["HistoricalInterfaces"]}"#), vec!["Animation", "VisualDesign", "BeOs"], vec!["ModalFocus"], "HistoricalInterfaces"),
            (Mock::text("hm"), vec!["BeOs", "Animation"], vec!["VisualDesign"], "all"),
        ] {
            let mock = Mock::new(vec![Mock::text(first)]);
            mock.second.lock().unwrap().push_back(second);
            let answer = discover(&call(&mock), &library, &tree, &signals, Task::Message("A style")).await;
            let End::Found(found) = answer.end else { panic!("no choice") };
            assert_eq!((answer.steps.len(), found.overview.as_slice()), (2, [overview.to_string()].as_slice()));
            let mut got = ids(&found.primary);
            got[1..].sort();
            let mut want: Vec<String> = primary.iter().map(|s| s.to_string()).collect();
            want[1..].sort();
            assert_eq!((got, ids(&found.supporting)), (want, supporting.iter().map(|s| s.to_string()).collect()));
        }
    }
}
