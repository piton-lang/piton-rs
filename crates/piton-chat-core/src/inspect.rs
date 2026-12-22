//! The state of the context inspector.
//!
//! piton: ContextInspector
//!
//! The inspector shows what each inference context receives. Its state comes
//! from the request as the harness serializes it for the provider. A
//! guidance entry is loaded only when its rendered text is in that body. The
//! assembly, the retrievals and the compactions give the reasons. They never
//! make an entry loaded.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::guidance::{Entry, Library, Role, Selection};
use crate::prompt::Assembly;
use crate::provider::{Block, Message, Request};
use crate::usage::estimate_tokens;

/// The first line of the block of task guidance in a user message.
pub const ACTIVITY_GUIDANCE: &str = "[Harness: guidance for the current activity of the implementation. It is advice: it grants no tool or permission, and the specification of the work wins.]";
pub const TASK_GUIDANCE: &str = "[Harness: guidance for this task, selected from the words of this message. It is advice: it grants no tool or permission, and the instructions of the user win.]";

/// The state of one item in a context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Core,
    Selected,
    Retrieved,
    Pending,
    Compacted,
    Excluded,
    Available,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Core => "core",
            State::Selected => "selected",
            State::Retrieved => "retrieved",
            State::Pending => "pending",
            State::Compacted => "compacted",
            State::Excluded => "excluded",
            State::Available => "available",
        }
    }

    /// True when the full text is in the request.
    pub fn loaded(self) -> bool {
        matches!(self, State::Core | State::Selected | State::Retrieved | State::Pending)
    }
}

/// The groups of the inspector, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Core,
    Role,
    Selected,
    Packages,
    Project,
    Model,
    Retrieved,
    Brief,
    Specification,
    Injected,
    Conversation,
}

impl Group {
    pub const ALL: [Group; 11] = [
        Group::Core,
        Group::Role,
        Group::Selected,
        Group::Packages,
        Group::Project,
        Group::Model,
        Group::Retrieved,
        Group::Brief,
        Group::Specification,
        Group::Injected,
        Group::Conversation,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Group::Core => "Core instructions",
            Group::Role => "Role instructions",
            Group::Selected => "Selected guidance",
            Group::Packages => "Project packages",
            Group::Project => "Project guidance",
            Group::Model => "Model guidance",
            Group::Retrieved => "Retrieved on demand",
            Group::Brief => "Execution brief",
            Group::Specification => "Specification context",
            Group::Injected => "Other injected instructions",
            Group::Conversation => "Conversation and tool results",
        }
    }
}

/// One item of a context: a guidance entry, a part of the system prompt,
/// or a measured segment of the messages.
#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub group: Group,
    pub state: State,
    /// True for a guidance entry of the library.
    pub guidance: bool,
    pub tokens: u64,
    pub summary: String,
    /// The source: built in, a package with its version, the project, or
    /// the source of a prompt part.
    pub origin: String,
    pub file: String,
    pub roles: Vec<String>,
    /// Why it is in the context, or why not.
    pub reason: String,
    pub includes: Vec<String>,
    /// How it reached the context, as the request shows.
    pub via: String,
    /// The text as the request holds it. Empty when it is not loaded.
    pub text: String,
}

/// The token measures of one context. All are estimates, except
/// `provider_input`.
#[derive(Debug, Clone, Default)]
pub struct Tokens {
    pub core: u64,
    pub role: u64,
    pub selected: u64,
    pub retrieved: u64,
    pub instructions: u64,
    pub specification: u64,
    pub conversation: u64,
    pub tools: u64,
    pub total: u64,
    /// The guidance of the library for the role that is not loaded.
    pub available: u64,
    pub available_count: usize,
    pub library_count: usize,
    /// The input tokens that the provider reported for the last response.
    pub provider_input: Option<u64>,
}

/// The state of one inference context at its last request.
#[derive(Debug, Clone)]
pub struct View {
    /// author, implementer or reviewer.
    pub role: String,
    pub model: String,
    /// The number of the request in the session.
    pub request: usize,
    /// False while the request waits for its response.
    pub sent: bool,
    pub items: Vec<Item>,
    pub tokens: Tokens,
    /// What the inspector cannot attribute, in words.
    pub notes: Vec<String>,
    /// The guidance names that the context had in full at some request.
    pub loaded_ever: BTreeSet<String>,
}

/// The inspector state of a session. The agent writes it; the interface
/// reads it at each frame.
#[derive(Debug, Default)]
pub struct Inspector {
    /// The views by role, in the order of their first request.
    pub views: Vec<View>,
    /// The role of the context that runs.
    pub current: Option<String>,
    /// The task guidance of each role, by name, with its reason.
    pub task: BTreeMap<String, BTreeMap<String, String>>,
    /// The library of the last observation.
    pub library: Option<Arc<Library>>,
    /// A number that changes at each update, for the display.
    pub generation: u64,
    /// The last knowledge selection of each role.
    pub selections: BTreeMap<String, Selection>,
    /// The selection before the last one, of each role.
    pub previous: BTreeMap<String, Selection>,
    /// The renewals of the session, oldest first.
    // piton: ContextRenewal.interface
    pub renewals: Vec<crate::renewal::RenewalReport>,
    /// How the discovery of the last message ended, with its choices.
    // piton: ContextInspector.discovery
    pub discovery: Vec<String>,
}

pub type Handle = Arc<Mutex<Inspector>>;

impl Inspector {
    pub fn view(&self, role: &str) -> Option<&View> {
        self.views.iter().find(|v| v.role == role)
    }

    /// The view of the context that runs, else the last view.
    pub fn current_view(&self) -> Option<&View> {
        self.current.as_deref().and_then(|r| self.view(r)).or(self.views.last())
    }

    /// Records the task guidance that a user message carries.
    pub fn task(&mut self, role: &str, selection: &Selection) {
        self.selection(role, selection);
        let map = self.task.entry(role.to_string()).or_default();
        for selected in &selection.selected {
            map.insert(selected.name.clone(), format!("selected for the task: {}", selected.reason));
        }
        self.generation += 1;
    }

    /// Records the knowledge selection of a role. The selection before it
    /// stays as the previous one.
    // piton: ContextInspector.summary
    pub fn selection(&mut self, role: &str, selection: &Selection) {
        if let Some(old) = self.selections.insert(role.to_string(), selection.clone()) {
            self.previous.insert(role.to_string(), old);
        }
        self.generation += 1;
    }

    /// The summary of a selection by discipline, one line for each.
    pub fn summary(selection: &Selection) -> Vec<String> {
        let mut out = vec![format!("{} · budget ~{} · selected ~{} tokens ({} bytes){}", selection.tier.label(), selection.budget, selection.tokens, selection.bytes, if selection.overflow > 0 { format!(" · overflow ~{}", selection.overflow) } else { String::new() })];
        // piton: InstructionLibrary.inspection
        for o in &selection.objectives {
            out.push(format!("objective ({}, from {}): {}", o.kind.as_str(), o.source, o.text));
        }
        for d in &selection.disciplines {
            let entries: Vec<&str> = selection.selected.iter().filter(|s| s.discipline == d.name).map(|s| s.name.as_str()).collect();
            let tokens: u64 = selection.selected.iter().filter(|s| s.discipline == d.name).map(|s| s.tokens).sum();
            out.push(format!("{}: {} entries, ~{tokens} tokens ({}: {})", d.title, entries.len(), d.strength.as_str(), d.reason));
        }
        for u in &selection.unavailable {
            out.push(format!("not installed: {} ({}) · {}", u.package, u.discipline, u.command()));
        }
        // piton: ContextInspector.discovery
        out.extend(selection.discovery.iter().cloned());
        for name in &selection.unconfirmed {
            out.push(format!("not used: {name}; the discovery chose it, and the specification names other technologies"));
        }
        for (name, why) in &selection.withheld {
            out.push(format!("not used: {name}; {why}"));
        }
        out
    }

    /// Why a guidance entry is in the last selection of a role, or why not.
    // piton: InstructionLibrary.inspection
    pub fn why(&self, role: &str, name: &str) -> String {
        let library = self.library.as_deref();
        let entry = library.and_then(|l| l.entries.iter().find(|e| e.name.eq_ignore_ascii_case(name)));
        let Some(entry) = entry else {
            return format!("{name} is not in the guidance library. An uninstalled package can hold it: see /guidance and piton tether.");
        };
        let relations = {
            let mut parts = Vec::new();
            for (label, names) in [("prerequisites", &entry.includes), ("companions", &entry.companions), ("specializations", &entry.specializations), ("verified by", &entry.verified_by), ("conflicts", &entry.conflicts)] {
                if !names.is_empty() {
                    parts.push(format!("{label} {}", names.join(", ")));
                }
            }
            let source = if entry.activated { format!("{} (bundled, activated; piton tether guidance:{} makes it permanent)", entry.origin, entry.origin.trim_start_matches("guidance-")) } else { entry.origin.clone() };
            format!("\nSource: {source}.{}", if parts.is_empty() { String::new() } else { format!(" Relations: {}.", parts.join("; ")) })
        };
        let explained = self.explain(role, entry, library);
        format!("{explained}{relations}")
    }

    fn explain(&self, role: &str, entry: &Entry, library: Option<&Library>) -> String {
        let name = entry.name.as_str();
        let Some(selection) = self.selections.get(role) else {
            return format!("The {role} has no selection yet. {name}: {}", entry.summary);
        };
        if let Some(s) = selection.selected.iter().find(|s| s.name == name) {
            let form = if s.form == crate::guidance::Form::Concise { "in concise form" } else { "in full" };
            let present = self.view(role).is_some_and(|v| v.items.iter().any(|i| i.name == name && i.state.loaded()));
            let state = if present { "It is in the latest request." } else { "The latest request does not hold it now: compaction removed it or the request is not sent yet." };
            let why_form = if s.form == crate::guidance::Form::Concise { " It is concise because the budget was short or only context brought it." } else { "" };
            return format!("{name} was selected for the {role} ({}), {form}, ~{} tokens, {} importance, under {}. Reason: {}.{why_form} {state}", s.via(), s.tokens, s.priority.as_str(), crate::guidance::discipline_title(library.unwrap(), &s.discipline), s.reason);
        }
        if let Some((_, why)) = selection.dropped.iter().find(|(n, _)| n == name) {
            return format!("{name} matched but is not in the text: {why}. The catalogue lists it for guidance_query.");
        }
        if let Some((_, why)) = selection.available.iter().find(|(n, _)| n == name) {
            return format!("{name} is in the catalogue only: {why}");
        }
        if selection.catalogue.iter().any(|n| n == name) {
            return format!("{name} is in the catalogue only, for guidance_query.");
        }
        let role_value = crate::guidance::Role::parse(role);
        if role_value.is_some_and(|r| !entry.for_role(r)) {
            return format!("{name} is not for the {role}: its roles are {}.", entry.roles.join(", "));
        }
        let discipline = crate::guidance::discipline_of(entry);
        if !selection.disciplines.iter().any(|d| d.name == discipline) {
            return format!("{name} belongs to {}, which the task did not involve. Its words: {}.", crate::guidance::discipline_title(library.unwrap(), &discipline), entry.words.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
        }
        format!("{name} was never discovered: it belongs to a discipline of the task, but its words did not match, it is no start point and no relation reached it. Its words: {}.", entry.words.iter().take(8).cloned().collect::<Vec<_>>().join(", "))
    }

    /// Records a correction of the harness or guidance that a read
    /// delivered, with its reason. The view shows it when the request holds
    /// its text.
    pub fn correction(&mut self, role: &str, name: &str, event: &str, subject: &str) {
        let why = if event == "path" { format!("delivered with the read of {subject}") } else { format!("correction at the event {event}: {subject}") };
        self.task.entry(role.to_string()).or_default().insert(name.to_string(), why);
        self.generation += 1;
    }

    /// Stores a view, and makes its context the current one.
    pub fn set(&mut self, view: View, library: Arc<Library>) {
        self.current = Some(view.role.clone());
        match self.views.iter_mut().find(|v| v.role == view.role) {
            Some(old) => *old = view,
            None => self.views.push(view),
        }
        self.library = Some(library);
        self.generation += 1;
    }

    /// Records a renewal of a conversation.
    pub fn renewal(&mut self, report: &crate::renewal::RenewalReport) {
        self.renewals.push(report.clone());
        self.generation += 1;
    }

    /// The response of the current request arrived.
    pub fn sent(&mut self, input: Option<u64>) {
        let Some(role) = self.current.clone() else { return };
        if let Some(view) = self.views.iter_mut().find(|v| v.role == role) {
            view.sent = true;
            view.tokens.provider_input = input.or(view.tokens.provider_input);
            for item in &mut view.items {
                if item.state == State::Pending {
                    item.state = if item.group == Group::Retrieved { State::Retrieved } else { State::Selected };
                }
            }
        }
        self.generation += 1;
    }
}

/// The JSON form of a text inside a JSON string: the serialized body holds
/// the text in this form.
fn escaped(text: &str) -> String {
    let json = serde_json::to_string(text).unwrap_or_default();
    json[1..json.len().saturating_sub(1)].to_string()
}

/// One segment of a serialized request.
struct Segment {
    /// system, a user text, a harness block, a tool result or the assistant.
    kind: Kind,
    /// The JSON text of the segment, as the body holds it.
    json: String,
    /// The index of its message, or none for the system prompt.
    message: Option<usize>,
    /// The tool that made a tool result.
    tool: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    System,
    User,
    Harness,
    TaskGuidance,
    Summary,
    ToolResult,
    Assistant,
}

/// The segments of a serialized body. It reads the forms of the Anthropic
/// and both OpenAI protocols, and the generic form.
fn segments(body: &Value) -> Vec<Segment> {
    let mut out = Vec::new();
    match body.get("system") {
        Some(Value::String(text)) => out.push(Segment { kind: Kind::System, json: escaped(text), message: None, tool: None }),
        Some(Value::Array(blocks)) => {
            for block in blocks {
                out.push(Segment { kind: Kind::System, json: block.to_string(), message: None, tool: None });
            }
        }
        _ => {}
    }
    // The names of the tool calls, by id.
    let mut tools: BTreeMap<String, String> = BTreeMap::new();
    fn calls(value: &Value, tools: &mut BTreeMap<String, String>) {
        match value {
            Value::Object(map) => {
                if let (Some(Value::String(id)), Some(name)) = (map.get("call_id").or_else(|| map.get("id")), map.get("name").or_else(|| map.get("function").and_then(|f| f.get("name")))) {
                    if let Some(name) = name.as_str() {
                        tools.insert(id.clone(), name.to_string());
                    }
                }
                map.values().for_each(|v| calls(v, tools));
            }
            Value::Array(items) => items.iter().for_each(|v| calls(v, tools)),
            _ => {}
        }
    }
    let messages = body.get("messages").or_else(|| body.get("input")).and_then(Value::as_array).cloned().unwrap_or_default();
    calls(&Value::Array(messages.clone()), &mut tools);
    for (index, message) in messages.iter().enumerate() {
        // The Responses API has items without a role.
        let role = message.get("role").and_then(Value::as_str).unwrap_or_else(|| match message.get("type").and_then(Value::as_str) {
            Some("function_call_output") => "tool",
            Some("function_call" | "reasoning") => "assistant",
            _ => "",
        });
        let classify = |text: &str| {
            if is_guidance(text) {
                Kind::TaskGuidance
            } else if text.starts_with("[Summary of the earlier conversation") {
                Kind::Summary
            } else if text.starts_with("[Session note") || text.starts_with("[Harness") {
                Kind::Harness
            } else {
                Kind::User
            }
        };
        let push = |out: &mut Vec<Segment>, kind: Kind, value: &Value, tool: Option<String>| out.push(Segment { kind, json: value.to_string(), message: Some(index), tool });
        match role {
            "system" => push(&mut out, Kind::System, message, None),
            "assistant" => push(&mut out, Kind::Assistant, message, None),
            "tool" => {
                let tool = message.get("tool_call_id").or_else(|| message.get("call_id")).and_then(Value::as_str).and_then(|id| tools.get(id).cloned());
                push(&mut out, Kind::ToolResult, message, tool);
            }
            _ => match message.get("content") {
                Some(Value::Array(blocks)) => {
                    for block in blocks {
                        let kind = match block.get("type").and_then(Value::as_str) {
                            Some("tool_result") => Kind::ToolResult,
                            _ => classify(block.get("text").and_then(Value::as_str).unwrap_or("")),
                        };
                        let tool = block.get("tool_use_id").and_then(Value::as_str).and_then(|id| tools.get(id).cloned());
                        push(&mut out, kind, block, tool);
                    }
                }
                Some(Value::String(text)) => push(&mut out, classify(text), message, None),
                _ => push(&mut out, Kind::User, message, None),
            },
        }
    }
    out
}

/// True for a block that the harness selected for a piece of work. A
/// compaction removes it.
pub fn is_guidance(text: &str) -> bool {
    [TASK_GUIDANCE, ACTIVITY_GUIDANCE, crate::deliver::CHOSEN_ITEMS].iter().any(|start| text.starts_with(start))
}

/// The guidance names whose full text a system prompt or the messages hold.
/// Selection skips them.
pub fn present(library: &Library, system: &str, messages: &[Message]) -> BTreeSet<String> {
    let mut texts: Vec<&str> = vec![system];
    for message in messages {
        for block in &message.content {
            match block {
                Block::Text { text } => texts.push(text),
                Block::ToolResult { content, .. } => texts.push(content),
                _ => {}
            }
        }
    }
    // piton: InstructionLibrary.placement
    // An entry is present when the context holds one of its texts, its
    // concise form, or most of its paragraphs: the assembly leaves out a
    // paragraph that an earlier entry gave. A changed entry is not present.
    let joined = texts.join("\n");
    library
        .entries
        .iter()
        .filter(|e| !e.text.is_empty())
        .filter(|e| {
            e.texts().any(|text| !text.is_empty() && (joined.contains(text) || mostly(text, &joined)))
                || (e.level != "event" && e.level != "core" && joined.contains(library.concise(e).as_str()))
        })
        .map(|e| e.name.clone())
        .collect()
}

/// True when at least four fifths of the long paragraphs of a text are in
/// the context, and the text has at least two of them.
fn mostly(text: &str, context: &str) -> bool {
    let paragraphs: Vec<&str> = text.split("\n\n").map(str::trim).filter(|p| p.len() >= 80).collect();
    if paragraphs.len() < 2 {
        return false;
    }
    let found = paragraphs.iter().filter(|p| context.contains(*p)).count();
    found * 5 >= paragraphs.len() * 4
}

/// What the agent knows about a context beyond its request.
pub struct Facts<'a> {
    pub role: Role,
    pub model: &'a str,
    pub request: usize,
    pub assembly: Option<&'a Assembly>,
    /// The task guidance of the context, by name, with its reason.
    pub task: Option<&'a BTreeMap<String, String>>,
    /// The guidance names that guidance_query returned in the session.
    pub retrieved: &'a [String],
    pub previous: Option<&'a View>,
}

fn origin_of(entry: &Entry) -> String {
    match &entry.version {
        Some(version) => format!("{} {version}", entry.origin),
        None => entry.origin.clone(),
    }
}

/// Builds the view of a context from its serialized request.
// piton: ContextInspector.grounding
pub fn observe(library: &Library, request: &Request, protocol: &str, facts: Facts) -> View {
    let body = crate::provider::serialize(protocol, request);
    let segments = segments(&body);
    let role = facts.role;
    let mut items: Vec<Item> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    // Text that guidance or a part explains. The rest is measured by kind.
    let mut explained: BTreeMap<usize, u64> = BTreeMap::new();

    let find = |text: &str| -> Option<usize> {
        if text.trim().is_empty() {
            return None;
        }
        let needle = escaped(text);
        segments.iter().position(|s| s.json.contains(&needle))
    };
    let via = |index: usize| -> String {
        let segment = &segments[index];
        match segment.kind {
            Kind::System => "system prompt".into(),
            Kind::TaskGuidance => format!("task guidance in user message {}", segment.message.unwrap_or(0) + 1),
            Kind::ToolResult => format!("result of {} in message {}", segment.tool.clone().unwrap_or_else(|| "a tool".into()), segment.message.unwrap_or(0) + 1),
            Kind::Summary => "compaction summary".into(),
            Kind::Harness => format!("harness note in message {}", segment.message.unwrap_or(0) + 1),
            Kind::User => format!("user message {}", segment.message.unwrap_or(0) + 1),
            Kind::Assistant => format!("assistant message {}", segment.message.unwrap_or(0) + 1),
        }
    };

    // The parts of the system prompt that are not selected guidance.
    let mut core_names: BTreeSet<String> = BTreeSet::new();
    if let Some(assembly) = facts.assembly {
        for part in &assembly.parts {
            let Some(index) = find(&part.text) else {
                notes.push(format!("the part `{}` of the assembled prompt is not in the request", part.name));
                continue;
            };
            let core_part = match part.name.as_str() {
                "base" => Some("base"),
                "How this harness works" => Some("harness"),
                "Piton" => Some("piton"),
                n if n.starts_with("Your role") => Some("role"),
                _ => None,
            };
            let tokens = estimate_tokens(&part.text);
            *explained.entry(index).or_default() += tokens;
            if let Some(core_part) = core_part {
                // The part holds only the entries for the mode of the session.
                let entries: Vec<_> = library.core(role, core_part).into_iter().filter(|e| e.mode.is_empty() || part.text.contains(e.text.as_str())).collect();
                let group = if core_part == "role" { Group::Role } else { Group::Core };
                if entries.is_empty() || !entries.iter().all(|e| part.text.contains(e.text.as_str())) {
                    // A profile replaced the part.
                    items.push(part_item(&part.name, group, State::Core, tokens, &part.source, &part.text));
                    continue;
                }
                for entry in entries {
                    core_names.insert(entry.name.clone());
                    items.push(entry_item(entry, group, State::Core, "core guidance of the role".into(), "system prompt".into()));
                }
                continue;
            }
            match part.name.as_str() {
                "Guidance for this work" => {
                    // The entries come below; the catalogue is the rest.
                    let selected: u64 = assembly.selection.selected.iter().filter_map(|s| library.get(&s.name)).filter(|e| part.text.contains(e.text_for(role))).map(|e| e.tokens_for(role)).sum();
                    if !assembly.selection.catalogue.is_empty() {
                        items.push(part_item("Guidance catalogue", Group::Selected, State::Core, tokens.saturating_sub(selected), "the names and summaries of the guidance on demand", ""));
                    }
                }
                "Execution brief" => items.push(part_item(&part.name, Group::Brief, State::Selected, tokens, &part.source, &part.text)),
                name if name.starts_with("Guidance for this model") => items.push(part_item(name, Group::Model, State::Selected, tokens, &part.source, &part.text)),
                name => items.push(part_item(name, Group::Injected, State::Selected, tokens, &part.source, &part.text)),
            }
        }
    } else {
        notes.push("the assembly of this prompt is not known, so its parts are not attributed".into());
    }

    // The guidance entries: each one that this request, an earlier request,
    // the assembly, the task or a retrieval names.
    let mut candidates: Vec<String> = Vec::new();
    let mut reasons: BTreeMap<String, String> = BTreeMap::new();
    if let Some(assembly) = facts.assembly {
        for selected in &assembly.selection.selected {
            candidates.push(selected.name.clone());
            reasons.insert(selected.name.clone(), selected.reason.clone());
        }
        for (name, why) in &assembly.selection.dropped {
            candidates.push(name.clone());
            reasons.insert(name.clone(), format!("excluded: {why}"));
        }
    }
    for (name, why) in facts.task.into_iter().flatten() {
        candidates.push(name.clone());
        reasons.entry(name.clone()).or_insert_with(|| why.clone());
    }
    for name in facts.retrieved {
        let name = name.split('.').next().unwrap_or(name).to_string();
        reasons.entry(name.clone()).or_insert_with(|| "retrieved by the agent through guidance_query".into());
        candidates.push(name);
    }
    if let Some(previous) = facts.previous {
        candidates.extend(previous.loaded_ever.iter().cloned());
    }
    let mut seen: BTreeSet<String> = core_names.clone();
    let summaries: Vec<&Segment> = segments.iter().filter(|s| s.kind == Kind::Summary).collect();
    let mut loaded_ever: BTreeSet<String> = facts.previous.map(|p| p.loaded_ever.clone()).unwrap_or_default();
    loaded_ever.extend(core_names.iter().cloned());
    for name in candidates {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(entry) = library.get(&name) else { continue };
        let reason = reasons.get(&name).cloned().unwrap_or_default();
        let group = match entry.origin.as_str() {
            crate::guidance::PROJECT => Group::Project,
            crate::guidance::BUILT_IN if !entry.models.is_empty() => Group::Model,
            crate::guidance::BUILT_IN => Group::Selected,
            _ => Group::Packages,
        };
        // An event correction is its next action, inside a result.
        let text = if entry.level == "event" { library.event_text(entry) } else { entry.text_for(role).to_string() };
        // piton: ContextInspector.detail
        // The concise form of an entry is delivered too, as a concise form.
        let concise = library.concise_for(entry, Some(role));
        let (found, concise_found) = match find(&text) {
            Some(index) => (Some(index), false),
            None if entry.level != "event" => (find(&concise), true),
            None => (None, false),
        };
        let item = match found {
            Some(index) => {
                *explained.entry(index).or_default() += if concise_found { estimate_tokens(&concise) } else { entry.tokens_for(role) };
                loaded_ever.insert(name.clone());
                let segment = &segments[index];
                let delivered = reason.starts_with("correction") || reason.starts_with("delivered");
                let retrieved = segment.kind == Kind::ToolResult && !delivered;
                let group = if delivered { Group::Injected } else { group };
                let fresh = facts.previous.is_none_or(|p| !p.items.iter().any(|i| i.name == name && i.state.loaded()));
                let state = if fresh { State::Pending } else if retrieved { State::Retrieved } else { State::Selected };
                let group = if retrieved { Group::Retrieved } else { group };
                let reason = if retrieved { "retrieved by the agent through guidance_query".to_string() } else { reason };
                let mut item = entry_item(entry, group, state, reason, via(index));
                // The text that the request holds: a role gets its own part.
                if entry.level != "event" && !concise_found {
                    item.tokens = entry.tokens_for(role);
                    item.text = text.clone();
                }
                if concise_found {
                    item.tokens = estimate_tokens(&concise);
                    item.text = concise.clone();
                    item.via = format!("{} (concise form)", item.via);
                }
                item
            }
            None if facts.previous.is_some_and(|p| p.loaded_ever.contains(&name)) => {
                let title = crate::guidance::title(&name);
                let named = summaries.iter().any(|s| s.json.contains(&name) || s.json.contains(&title));
                let via = if named { "a compaction summary names it; its text is gone" } else { "its text left the context; no summary names it" };
                let mut item = entry_item(entry, group, State::Compacted, reason, via.into());
                item.text.clear();
                item
            }
            None if reason.starts_with("excluded") => {
                let mut item = entry_item(entry, group, State::Excluded, reason, "not sent".into());
                item.text.clear();
                item
            }
            None => {
                let mut item = entry_item(entry, group, State::Available, if reason.is_empty() { "in the library".into() } else { format!("{reason}; not in this request") }, "not sent".into());
                item.text.clear();
                item
            }
        };
        items.push(item);
    }
    // Guidance text in the request that no record explains: a profile can
    // name guidance, and a summary can keep it. The scan covers each entry.
    for entry in library.entries.iter().filter(|e| e.for_role(role)) {
        if seen.contains(&entry.name) {
            continue;
        }
        if let Some(index) = find(entry.text_for(role)) {
            seen.insert(entry.name.clone());
            loaded_ever.insert(entry.name.clone());
            *explained.entry(index).or_default() += entry.tokens_for(role);
            items.push(entry_item(entry, Group::Selected, State::Selected, "in the request; no selection record names it".into(), via(index)));
        }
    }

    // The segments of the messages, measured by kind.
    let mut specification = 0u64;
    let mut injected = 0u64;
    let mut conversation = 0u64;
    let mut summary = 0u64;
    let mut task_block = 0u64;
    for (index, segment) in segments.iter().enumerate() {
        let tokens = estimate_tokens(&segment.json).saturating_sub(*explained.get(&index).unwrap_or(&0));
        match segment.kind {
            Kind::System => {
                if facts.assembly.is_none() {
                    injected += tokens;
                }
            }
            // The first message of the implementer and the reviewer is the
            // resolved specification of the work.
            Kind::User if segment.message == Some(0) && role != Role::Author => specification += tokens,
            Kind::ToolResult if segment.tool.as_deref().is_some_and(|t| t.starts_with("piton_")) => specification += tokens,
            Kind::Harness => injected += tokens,
            Kind::TaskGuidance => task_block += tokens,
            Kind::Summary => summary += tokens,
            _ => conversation += tokens,
        }
    }
    if specification > 0 {
        let what = if role == Role::Author { "results of the Piton tools" } else { "the resolved specification of the work, and the results of the Piton tools" };
        items.push(part_item("Specification context", Group::Specification, State::Selected, specification, what, ""));
    }
    if injected > 0 {
        items.push(part_item("Session and harness notes", Group::Injected, State::Selected, injected, "notes of the harness in user messages", ""));
    }
    if task_block > 0 {
        items.push(part_item("Task guidance frame", Group::Injected, State::Selected, task_block, "the heading lines of task guidance blocks", ""));
    }
    if summary > 0 {
        items.push(part_item("Compaction summary", Group::Conversation, State::Selected, summary, "the summary of compacted turns", ""));
    }
    items.push(part_item("Conversation and tool results", Group::Conversation, State::Selected, conversation, "user text, assistant messages and tool results", ""));

    let tools_json = serde_json::to_string(&request.tools).unwrap_or_default();
    let mut tokens = Tokens { tools: estimate_tokens(&tools_json), ..Tokens::default() };
    for item in &items {
        if !item.state.loaded() {
            continue;
        }
        match item.group {
            Group::Core => tokens.core += item.tokens,
            Group::Role => tokens.role += item.tokens,
            Group::Retrieved => tokens.retrieved += item.tokens,
            Group::Selected | Group::Packages | Group::Project | Group::Model if item.guidance => tokens.selected += item.tokens,
            Group::Specification => tokens.specification += item.tokens,
            Group::Conversation => tokens.conversation += item.tokens,
            _ => {}
        }
        if !matches!(item.group, Group::Specification | Group::Conversation) {
            tokens.instructions += item.tokens;
        }
    }
    tokens.total = tokens.instructions + tokens.specification + tokens.conversation + tokens.tools;
    let loaded: BTreeSet<&str> = items.iter().filter(|i| i.state.loaded() && i.guidance).map(|i| i.name.as_str()).collect();
    for entry in library.entries.iter().filter(|e| e.for_role(role)) {
        tokens.library_count += 1;
        if !loaded.contains(entry.name.as_str()) {
            tokens.available_count += 1;
            tokens.available += entry.tokens;
        }
    }
    tokens.provider_input = facts.previous.and_then(|p| p.tokens.provider_input);
    items.sort_by(|a, b| a.group.cmp(&b.group).then(a.state.loaded().cmp(&b.state.loaded()).reverse()));
    View { role: role.as_str().to_string(), model: facts.model.to_string(), request: facts.request, sent: false, items, tokens, notes, loaded_ever }
}

fn part_item(name: &str, group: Group, state: State, tokens: u64, origin: &str, text: &str) -> Item {
    Item {
        name: name.to_string(),
        group,
        state,
        guidance: false,
        tokens,
        summary: String::new(),
        origin: origin.to_string(),
        file: String::new(),
        roles: Vec::new(),
        reason: String::new(),
        includes: Vec::new(),
        via: "measured in the request".into(),
        text: text.to_string(),
    }
}

fn entry_item(entry: &Entry, group: Group, state: State, reason: String, via: String) -> Item {
    Item {
        name: entry.name.clone(),
        group,
        state,
        guidance: true,
        tokens: entry.tokens,
        summary: entry.summary.clone(),
        origin: origin_of(entry),
        file: entry.file.clone(),
        roles: entry.roles.clone(),
        reason,
        includes: entry.includes.clone(),
        via,
        text: entry.text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_text_is_found_in_a_serialized_body() {
        let text = "line one\n\"quoted\"\tand a tab";
        let body = serde_json::json!({"system": format!("before {text} after")});
        let segments = segments(&body);
        assert!(segments[0].json.contains(&escaped(text)));
    }

    #[test]
    fn the_items_of_the_responses_api_have_their_kinds() {
        let body = serde_json::json!({"input": [
            {"role": "system", "content": "S"},
            {"role": "user", "content": "hi"},
            {"type": "reasoning", "encrypted_content": "x"},
            {"type": "function_call", "call_id": "c1", "name": "read", "arguments": "{}"},
            {"type": "function_call_output", "call_id": "c1", "output": "ok"},
        ]});
        let segments = segments(&body);
        let kinds: Vec<Kind> = segments.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [Kind::System, Kind::User, Kind::Assistant, Kind::Assistant, Kind::ToolResult]);
        assert_eq!(segments[4].tool.as_deref(), Some("read"));
    }
}
