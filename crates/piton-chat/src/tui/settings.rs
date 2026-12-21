//! `/settings`: one window for what the user can set in the user file.
//!
//! The window knows each setting by a name, a kind and an explanation. A
//! change goes to the file at once. The session gets it when the window
//! closes.

// piton: SettingsWindow

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;
use serde_json::{json, Value};

use super::overlay::{self, Outcome, Overlay};
use super::text::{self, width};
use super::{widgets, App, Theme};
use piton_chat_core::config::Config;
use piton_chat_core::settings::Setting;

const SECTIONS: &[&str] = &["General", "Appearance", "Connections", "Advanced"];

/// How a number reads, and the text that 0 stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    /// A part of 1 in the file, from 0.1 to 0.95.
    Percent,
    Tokens,
    Bytes,
    /// At least one second.
    Seconds,
    Dollars,
    Count(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Switch,
    /// One of the values, as value and label. An empty list comes from the
    /// configuration, such as the models.
    Choice(&'static [(&'static str, &'static str)]),
    Number(Unit),
    Text,
    /// A list with any items.
    Items,
    /// A list with known items.
    Checks(&'static [(&'static str, &'static str)]),
    /// Opens another dialog.
    Link,
}

#[derive(Debug)]
struct Info {
    /// The key in the user file, or a name that starts with `@` for a link.
    key: &'static str,
    section: &'static str,
    name: &'static str,
    kind: Kind,
    /// The text for no value, or for 0 in a number.
    none: &'static str,
    help: &'static str,
}

const fn info(section: &'static str, key: &'static str, name: &'static str, kind: Kind, none: &'static str, help: &'static str) -> Info {
    Info { key, section, name, kind, none, help }
}

const INFOS: &[Info] = &[
    info("General", "model", "Model", Kind::Choice(&[]), "", "The model that a new session starts with. /model or Session > Choose model changes it for this session."),
    info("General", "instructions", "Your instructions", Kind::Text, "none", "Instructions that the agent gets in every project, such as how you like replies. Instructions of more than one line open in your editor."),
    info("General", "permissions.mode", "Access mode", Kind::Choice(&[("read-only", "Read only"), ("ask", "Ask"), ("auto", "Auto"), ("full", "Full")]), "", "What the agent may do without a question in a project that you open for the first time. /mode changes it for this session, and the project keeps that choice."),
    info("General", "before_writing", "Before writing a spec", Kind::Choice(&[("auto", "Automatic"), ("no-research", "Without web research"), ("off", "Write at once")]), "", "What happens with a request first. Automatic lets the model decide: an open request is studied, researched once for a project and compared in three ways, and a small, clear one is written at once."),
    info("General", "permissions.deny_read", "Files never read", Kind::Items, "none", "The agent never reads files that match these patterns, such as secrets/**. A project can add patterns but remove none."),
    info("General", "limits.max_cost", "Cost of a session", Kind::Number(Unit::Dollars), "no limit", "The work stops when the session has cost this much. Requests without a known price do not count. /budget changes it for this session."),
    info("General", "limits.compact_at", "Shorten the conversation at", Kind::Number(Unit::Percent), "", "The conversation is summarized when it fills this part of what the model can hold. From 10 % to 95 %."),
    info("Appearance", "appearance.reasoning", "Reasoning of the model", Kind::Choice(&[("collapsed", "First lines"), ("expanded", "All of it"), ("hidden", "Hidden")]), "", "How much the conversation shows of what the model thinks."),
    info("Appearance", "appearance.tool_density", "Tool results", Kind::Choice(&[("compact", "One line"), ("detailed", "With details")]), "", "How much a tool call shows before you open it."),
    info("Appearance", "appearance.inline_diffs", "Show small edits", Kind::Switch, "", "Small edits show their changed lines in the conversation."),
    info("Appearance", "appearance.turn_summary", "Summary after a reply", Kind::Switch, "", "A line after each reply with the requests, the time and the cost."),
    info("Connections", "@providers", "Providers", Kind::Link, "", "The services that run the models, and your key for each. The same as /providers."),
    info("Connections", "@models", "Models", Kind::Link, "", "The models that you can choose: add, change or remove one. The same as /models."),
    info("Connections", "@web", "Web research", Kind::Link, "", "Whether and how the agent searches the web. The same as /web."),
    info("Connections", "@judge", "Decision model", Kind::Link, "", "A small model that compares your requests with the specification and sorts the texts of an import. The same as /judge."),
    info("Advanced", "log_requests", "Log of requests", Kind::Text, "off", "A folder that gets a copy of each request to a model, without secrets. For the search of a problem."),
    info("Advanced", "@file", "Configuration file", Kind::Link, "", "Opens the file with all of these settings in your editor. Comments and order stay when this window changes it."),
    info("Advanced", "@notes", "Notes", Kind::Link, "none", ""),
    // The rest shows only while the file has it, or while commands can run.
    info("Advanced", "profile", "Profile", Kind::Choice(&[]), "", "The set of prompts, tools and features that a new session works with. /profile changes it for this session."),
    info("Advanced", "permissions.allow_groups", "Allowed kinds of commands", Kind::Checks(&[("inspect", "Inspect: look at files and the state of the project"), ("build", "Build: compile the project"), ("test", "Test: run the tests"), ("serve", "Serve: start a local server")]), "none", "Commands of these kinds run without a question in the modes Ask and Auto."),
    info("Advanced", "permissions.allow_commands", "Allowed commands", Kind::Items, "none", "A command that starts with one of these runs without a question, such as cargo test."),
    info("Advanced", "permissions.allow_paths", "Allowed folders", Kind::Items, "none", "Folders outside the project where the agent reads and edits without a question."),
    info("Advanced", "permissions.allow_sites", "Allowed sites", Kind::Items, "none", "Sites that the agent reads without a question, such as docs.rs."),
    info("Advanced", "permissions.allow_actions", "Allowed actions", Kind::Checks(&[("web-search", "Search the web"), ("repair", "Correct the code to match the specification"), ("acknowledge", "Record that the code matches the specification")]), "none", "Actions of the agent that need no question."),
    info("Advanced", "permissions.confirm_repairs", "Ask before a repair", Kind::Switch, "", "Ask before the agent corrects code, also in the mode Auto."),
    info("Advanced", "permissions.auto_reviewer", "Command reviewer", Kind::Choice(&[]), "none", "Only for the mode Auto on a computer without bubblewrap: the model that reviews a command that the rules do not know. With none, such a command runs."),
    info("Advanced", "limits.compact_tokens", "Shorten at most at", Kind::Number(Unit::Tokens), "no limit", "The conversation is also summarized at this size, however much the model can hold. 0 is no limit."),
    info("Advanced", "limits.working_tokens", "Size after shortening", Kind::Number(Unit::Tokens), "half of the limit", "The size that a shorter conversation aims for. 0 is half of the size at which it is summarized."),
    info("Advanced", "limits.keep_turns", "Recent messages kept", Kind::Number(Unit::Count("message")), "none", "This many of your latest messages, with what followed them, stay word for word."),
    info("Advanced", "limits.prune_superseded", "Drop outdated results at", Kind::Number(Unit::Tokens), "never", "Results that a later result replaced leave the conversation when they reach this size together. 0 is never."),
    info("Advanced", "limits.tool_output", "Longest tool result", Kind::Number(Unit::Bytes), "", "The model sees at most this much of one result. The whole result stays in the session."),
    info("Advanced", "limits.command_timeout", "Time for a command", Kind::Number(Unit::Seconds), "", "A command that runs longer is stopped, unless the agent asked for more time."),
    info("Advanced", "limits.request_timeout", "Time for a request", Kind::Number(Unit::Seconds), "", "The longest time that one request to a model may take."),
    info("Advanced", "limits.stream_idle", "Silence of the model", Kind::Number(Unit::Seconds), "", "A request starts again when the model sends nothing for this time."),
    info("Advanced", "limits.stall_calls", "Calls without progress", Kind::Number(Unit::Count("call")), "no limit", "The implementer is stopped after this many calls in a row that find nothing new. 0 is no limit."),
];

/// The settings that show only while the file has them.
// piton: SettingsWindow.selection
const RARE: &[&str] = &[
    "profile", "permissions.allow_paths", "permissions.allow_sites", "permissions.allow_actions", "limits.compact_tokens", "limits.working_tokens", "limits.keep_turns",
    "limits.prune_superseded", "limits.tool_output", "limits.request_timeout", "limits.stream_idle",
];

/// The settings that only serve commands.
const COMMANDS: &[&str] = &["permissions.allow_groups", "permissions.allow_commands", "permissions.auto_reviewer", "limits.command_timeout"];
/// The settings that only serve the implementation.
const IMPLEMENTATION: &[&str] = &["permissions.confirm_repairs", "limits.stall_calls"];

/// What the window asks the application to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Write(&'static str, Setting),
    /// Opens the dialog of a link, or the file.
    Open(&'static str),
}

/// The text field of a row, or of one item of a list.
#[derive(Debug, Default)]
struct Input {
    text: String,
    /// The characters after the cursor.
    after: usize,
    /// The item that it edits: one past the end is a new one.
    item: Option<usize>,
}

impl Input {
    fn new(text: String, item: Option<usize>) -> Input {
        Input { text, after: 0, item }
    }

    /// The byte position of the cursor.
    fn at(&self) -> usize {
        let count = self.text.chars().count().saturating_sub(self.after);
        self.text.char_indices().nth(count).map_or(self.text.len(), |(i, _)| i)
    }

    fn on_key(&mut self, key: KeyEvent) {
        let count = self.text.chars().count();
        match key.code {
            KeyCode::Left => self.after = (self.after + 1).min(count),
            KeyCode::Right => self.after = self.after.saturating_sub(1),
            KeyCode::Home => self.after = count,
            KeyCode::End => self.after = 0,
            KeyCode::Backspace if self.after < count => {
                self.after += 1;
                let at = self.at();
                self.text.remove(at);
                self.after -= 1;
            }
            KeyCode::Delete if self.after > 0 => {
                let at = self.at();
                self.text.remove(at);
                self.after -= 1;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.text.clear();
                self.after = 0;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                let at = self.at();
                self.text.insert(at, c);
            }
            _ => {}
        }
    }

    /// The text with the cursor, cut to a width around the cursor.
    fn shown(&self, room: usize) -> String {
        let mut text = self.text.clone();
        text.insert(self.at(), '▏');
        let chars: Vec<char> = text.chars().collect();
        let cursor = chars.len() - 1 - self.after;
        let first = (cursor + 1).saturating_sub(room.max(4));
        text::truncate(&chars[first..].iter().collect::<String>(), room, "…")
    }
}

/// What the window knows about the configuration.
#[derive(Default)]
struct Data {
    /// The user file as data. Only the keys that the user set are there.
    user: Value,
    defaults: Value,
    /// The choices that come from the configuration, by key.
    choices: BTreeMap<&'static str, Vec<(String, String)>>,
    /// The state of each link.
    links: BTreeMap<&'static str, String>,
    /// What the project or the profile changes, by key.
    overrides: BTreeMap<&'static str, String>,
    notes: Vec<String>,
    /// The agent can run commands, because the profile has no specification
    /// workflow.
    commands: bool,
}

fn pointer<'a>(data: &'a Value, key: &str) -> Option<&'a Value> {
    data.pointer(&format!("/{}", key.replace('.', "/"))).filter(|v| !v.is_null())
}

impl Data {
    fn read(config: &Config) -> Data {
        let file = std::fs::read_to_string(&config.user_path).unwrap_or_default();
        let user = toml::from_str::<Value>(&file).unwrap_or_default();
        let mut permissions = serde_json::to_value(piton_chat_core::config::PermissionConfig::default()).unwrap_or_default();
        permissions["mode"] = json!("auto");
        let defaults = json!({
            "model": "opus", "before_writing": piton_chat_core::understand::Choice::default(), "profile": piton_chat_core::profile::Harness::default().name, "permissions": permissions,
            "limits": piton_chat_core::config::Limits::default(), "appearance": piton_chat_core::config::Appearance::default(),
        });
        let plain = |names: Vec<String>| names.into_iter().map(|n| (n.clone(), n)).collect::<Vec<_>>();
        let models: Vec<String> = config.models.keys().cloned().collect();
        let mut choices = BTreeMap::from([("model", plain(models.clone())), ("profile", plain(piton_chat_core::profile::all(&config.user_profiles).into_keys().collect()))]);
        choices.insert("permissions.auto_reviewer", std::iter::once((String::new(), "none".to_string())).chain(plain(models)).collect());

        let ready = config.providers.keys().filter(|n| !config.needs_key(n) || config.has_credential(n)).count();
        let notes = config.notes.clone();
        let links = BTreeMap::from([
            ("@providers", format!("{ready} of {} ready", config.providers.len())),
            ("@models", config.models.len().to_string()),
            ("@web", config.web.mode.as_str().to_string()),
            ("@judge", if config.judge.address().is_some() { "on" } else { "off" }.to_string()),
            ("@file", config.user_path.display().to_string()),
            ("@notes", if notes.is_empty() { "none".into() } else { notes.len().to_string() }),
        ]);

        let mut overrides = BTreeMap::new();
        for (key, origin, value) in [("model", "model", config.model.clone()), ("permissions.mode", "mode", config.mode.as_str().to_string())] {
            if let Some(origin) = config.origins.get(origin).filter(|o| !matches!(o.as_str(), "user" | "built in")) {
                overrides.insert(key, format!("In this directory the {origin} sets {value}."));
            }
        }
        let own = pointer(&user, "permissions.deny_read").and_then(Value::as_array).map_or(0, Vec::len);
        if config.deny_read.len() > own {
            overrides.insert("permissions.deny_read", format!("This project adds {}.", config.deny_read[own..].join(", ")));
        }
        Data { user, defaults, choices, links, overrides, notes, commands: !config.harness.spec_first }
    }

    fn set(&self, key: &str) -> bool {
        pointer(&self.user, key).is_some()
    }

    fn value(&self, key: &str) -> Option<&Value> {
        pointer(&self.user, key).or_else(|| pointer(&self.defaults, key))
    }

    fn choices(&self, info: &Info) -> Vec<(String, String)> {
        match info.kind {
            Kind::Choice([]) => self.choices.get(info.key).cloned().unwrap_or_default(),
            Kind::Choice(list) | Kind::Checks(list) => list.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect(),
            _ => Vec::new(),
        }
    }

    fn items(&self, key: &str) -> Vec<String> {
        self.value(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    }

    /// The value as a person says it.
    fn shown(&self, info: &Info, value: Option<&Value>) -> String {
        let none = || info.none.to_string();
        match info.kind {
            Kind::Link => self.links.get(info.key).cloned().unwrap_or_default(),
            Kind::Switch => if value.and_then(Value::as_bool).unwrap_or(false) { "on" } else { "off" }.into(),
            Kind::Choice(_) => {
                let value = value.and_then(Value::as_str).unwrap_or("");
                self.choices(info).into_iter().find(|(v, _)| v == value).map_or_else(|| value.to_string(), |(_, label)| label)
            }
            Kind::Number(unit) => value.and_then(Value::as_f64).map_or_else(none, |n| said(n, unit, info.none)),
            Kind::Text => value.and_then(Value::as_str).filter(|t| !t.trim().is_empty()).map_or_else(none, |t| t.split_whitespace().collect::<Vec<_>>().join(" ")),
            Kind::Items | Kind::Checks(_) => {
                let items: Vec<&str> = value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                if items.is_empty() { none() } else { items.join(", ") }
            }
        }
    }
}

fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn said(n: f64, unit: Unit, none: &str) -> String {
    let count = n.max(0.0).round() as u64;
    if count == 0 && !none.is_empty() && !matches!(unit, Unit::Dollars | Unit::Percent) {
        return none.into();
    }
    let word = |word: &str| format!("{} {word}{}", grouped(count), if count == 1 { "" } else { "s" });
    match unit {
        Unit::Percent => format!("{} %", (n * 100.0).round()),
        Unit::Tokens => word("token"),
        Unit::Bytes => word("byte"),
        Unit::Seconds if count >= 60 && count % 60 == 0 => format!("{} minute{}", count / 60, if count == 60 { "" } else { "s" }),
        Unit::Seconds => word("second"),
        Unit::Dollars => format!("${n:.2}"),
        Unit::Count(name) => word(name),
    }
}

/// The text that the field of a number starts with.
fn raw(value: Option<&Value>, unit: Unit) -> String {
    let Some(n) = value.and_then(Value::as_f64) else { return String::new() };
    match unit {
        Unit::Percent => format!("{}", (n * 100.0).round()),
        _ => n.to_string(),
    }
}

/// Reads a number from the words of the user, such as 75 %, 128k or $5.
fn number(text: &str, unit: Unit, none: &str) -> Result<Setting, String> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Ok(Setting::Unset);
    }
    if !none.is_empty() && text == none {
        return Ok(if unit == Unit::Dollars { Setting::Unset } else { Setting::Integer(0) });
    }
    let bare: String = text.chars().filter(|c| !matches!(c, ',' | '$' | '%') && !c.is_whitespace()).collect();
    let (digits, scale) = match bare.strip_suffix('k').map(|d| (d, 1e3)).or_else(|| bare.strip_suffix('m').map(|d| (d, if unit == Unit::Seconds { 60.0 } else { 1e6 }))) {
        Some((digits, scale)) if matches!(unit, Unit::Tokens | Unit::Bytes) || (unit == Unit::Seconds && scale == 60.0) => (digits.to_string(), scale),
        _ => (bare.clone(), 1.0),
    };
    let digits = if unit == Unit::Seconds { digits.trim_end_matches('s').to_string() } else { digits };
    let n = digits.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0).ok_or_else(|| format!("{text} is not a number."))? * scale;
    match unit {
        Unit::Percent => {
            let part = if n > 1.0 { n / 100.0 } else { n };
            if (0.1..=0.95).contains(&part) { Ok(Setting::Number(part)) } else { Err("Use a number from 10 % to 95 %.".into()) }
        }
        Unit::Dollars if n == 0.0 => Err("Use more than 0, or leave it empty for no limit.".into()),
        Unit::Dollars => Ok(Setting::Number(n)),
        _ if n.fract() != 0.0 || n > 1e12 => Err("Use a whole number.".into()),
        Unit::Seconds | Unit::Bytes if n < 1.0 => Err("Use 1 or more.".into()),
        _ => Ok(Setting::Integer(n as i64)),
    }
}

/// The window.
#[derive(Default)]
pub struct Sheet {
    data: Data,
    section: usize,
    row: usize,
    filter: String,
    /// The choices or the items of the selected setting are open, with the
    /// selected line.
    open: Option<usize>,
    input: Option<Input>,
    /// The model of the session with the tokens that it holds.
    pub model: Option<(String, u64)>,
    pub error: Option<String>,
}

impl Sheet {
    pub fn new(config: &Config) -> Sheet {
        Sheet { data: Data::read(config), ..Sheet::default() }
    }

    /// Reads the file again after a change.
    pub fn refresh(&mut self, config: &Config) {
        self.data = Data::read(config);
        self.error = None;
        self.input = None;
        if let Some(line) = self.open {
            self.open = Some(line.min(self.lines().saturating_sub(1)));
        }
    }

    /// The settings that the window has for this user.
    // piton: SettingsWindow.selection
    fn infos(&self) -> impl Iterator<Item = &'static Info> + '_ {
        let implementation = piton_chat_core::workflow::IMPLEMENTATION;
        INFOS.iter().filter(move |i| match i.key {
            "@notes" => !self.data.notes.is_empty(),
            key if COMMANDS.contains(&key) => implementation || self.data.commands,
            key if IMPLEMENTATION.contains(&key) => implementation,
            key => !RARE.contains(&key) || self.data.set(key),
        })
    }

    /// The settings that show: a section, or all that match the search.
    fn rows(&self) -> Vec<&'static Info> {
        let words: Vec<String> = self.filter.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return self.infos().filter(|i| i.section == SECTIONS[self.section]).collect();
        }
        let text = |i: &Info| format!("{} {} {} {}", i.name, i.section, i.key, i.help).to_lowercase();
        let mut found: Vec<&'static Info> = self.infos().filter(|i| words.iter().all(|w| text(i).contains(w))).collect();
        // A name says more than an explanation, and the words in their order
        // say the most.
        found.sort_by_key(|i| {
            let name = i.name.to_lowercase();
            (!name.contains(&words.join(" ")), !words.iter().all(|w| name.contains(w)))
        });
        found
    }

    fn current(&self) -> Option<&'static Info> {
        let rows = self.rows();
        rows.get(self.row.min(rows.len().saturating_sub(1))).copied()
    }

    /// The count of lines of the open setting. A free list has a last line
    /// that adds an item.
    fn lines(&self) -> usize {
        match self.current() {
            Some(i) if i.kind == Kind::Items => self.data.items(i.key).len() + 1,
            Some(i) => self.data.choices(i).len(),
            None => 0,
        }
    }

    fn write(&self, info: &'static Info, setting: Setting) -> Outcome {
        Outcome::Settings(Act::Write(info.key, setting))
    }

    fn step(&self, info: &'static Info, by: isize) -> Outcome {
        match info.kind {
            Kind::Switch => self.write(info, Setting::Bool(!self.data.value(info.key).and_then(Value::as_bool).unwrap_or(false))),
            Kind::Choice(_) => {
                let choices = self.data.choices(info);
                if choices.is_empty() {
                    return Outcome::Stay;
                }
                let now = self.data.value(info.key).and_then(Value::as_str).unwrap_or("");
                let at = choices.iter().position(|(v, _)| v == now).unwrap_or(0) as isize;
                let next = (at + by).rem_euclid(choices.len() as isize) as usize;
                self.choose(info, &choices[next].0)
            }
            _ => Outcome::Stay,
        }
    }

    fn choose(&self, info: &'static Info, value: &str) -> Outcome {
        self.write(info, if value.is_empty() { Setting::Unset } else { Setting::Text(value.into()) })
    }

    fn list(&self, info: &'static Info, items: Vec<String>) -> Outcome {
        self.write(info, if items.is_empty() { Setting::Unset } else { Setting::List(items) })
    }

    pub fn paste(&mut self, pasted: &str) {
        let pasted = pasted.split_whitespace().collect::<Vec<_>>().join(" ");
        match &mut self.input {
            Some(input) => {
                let at = input.at();
                input.text.insert_str(at, &pasted);
            }
            None if self.open.is_none() => {
                self.filter.push_str(&pasted);
                self.row = 0;
            }
            None => {}
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Outcome {
        if self.input.is_some() {
            return self.input_key(key);
        }
        if self.open.is_some() {
            return self.open_key(key);
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let last = self.rows().len().saturating_sub(1);
        self.row = self.row.min(last);
        let current = self.current();
        self.error = None;
        match key.code {
            KeyCode::Esc if !self.filter.is_empty() => {
                self.filter.clear();
                self.row = 0;
            }
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Up => self.row = self.row.saturating_sub(1),
            KeyCode::Down => self.row = (self.row + 1).min(last),
            KeyCode::Home | KeyCode::PageUp => self.row = 0,
            KeyCode::End | KeyCode::PageDown => self.row = last,
            KeyCode::Tab | KeyCode::BackTab => {
                let by = if key.code == KeyCode::Tab { 1 } else { SECTIONS.len() - 1 };
                self.section = (self.section + by) % SECTIONS.len();
                self.filter.clear();
                self.row = 0;
            }
            KeyCode::Left | KeyCode::Right => {
                if let Some(info) = current {
                    return self.step(info, if key.code == KeyCode::Left { -1 } else { 1 });
                }
            }
            KeyCode::Char(' ') if self.filter.is_empty() => {
                if let Some(info) = current.filter(|i| i.kind == Kind::Switch) {
                    return self.step(info, 1);
                }
            }
            KeyCode::Enter => {
                if let Some(info) = current {
                    return self.enter(info);
                }
            }
            KeyCode::Delete => {
                if let Some(info) = current.filter(|i| self.data.set(i.key)) {
                    return self.write(info, Setting::Unset);
                }
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.row = 0;
            }
            KeyCode::Char('u') if ctrl => self.filter.clear(),
            KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                self.filter.push(c);
                self.row = 0;
            }
            _ => {}
        }
        Outcome::Stay
    }

    fn enter(&mut self, info: &'static Info) -> Outcome {
        match info.kind {
            Kind::Switch => return self.step(info, 1),
            Kind::Link if info.key == "@notes" => {}
            Kind::Link => return Outcome::Settings(Act::Open(info.key)),
            Kind::Choice(_) => {
                let now = self.data.value(info.key).and_then(Value::as_str).unwrap_or("").to_string();
                self.open = Some(self.data.choices(info).iter().position(|(v, _)| *v == now).unwrap_or(0));
            }
            Kind::Items | Kind::Checks(_) => self.open = Some(0),
            Kind::Number(unit) => self.input = Some(Input::new(raw(self.data.value(info.key), unit), None)),
            Kind::Text => {
                let text = self.data.value(info.key).and_then(Value::as_str).unwrap_or("").trim().to_string();
                // One row cannot hold lines, and an edit there would join them.
                if text.contains('\n') {
                    return Outcome::Settings(Act::Open("@file"));
                }
                self.input = Some(Input::new(text, None));
            }
        }
        Outcome::Stay
    }

    fn open_key(&mut self, key: KeyEvent) -> Outcome {
        let (Some(info), Some(at)) = (self.current(), self.open) else { return Outcome::Stay };
        let last = self.lines().saturating_sub(1);
        self.error = None;
        match key.code {
            KeyCode::Esc => self.open = None,
            KeyCode::Up => self.open = Some(at.saturating_sub(1)),
            KeyCode::Down => self.open = Some((at + 1).min(last)),
            KeyCode::Home | KeyCode::PageUp => self.open = Some(0),
            KeyCode::End | KeyCode::PageDown => self.open = Some(last),
            KeyCode::Enter | KeyCode::Char(' ') => match info.kind {
                Kind::Items if key.code == KeyCode::Enter => {
                    let text = self.data.items(info.key).get(at).cloned().unwrap_or_default();
                    self.input = Some(Input::new(text, Some(at)));
                }
                Kind::Checks(_) => {
                    let Some((value, _)) = self.data.choices(info).get(at).cloned() else { return Outcome::Stay };
                    let mut items = self.data.items(info.key);
                    match items.iter().position(|i| *i == value) {
                        Some(there) => {
                            items.remove(there);
                        }
                        None => items.push(value),
                    }
                    return self.list(info, items);
                }
                Kind::Choice(_) => {
                    let Some((value, _)) = self.data.choices(info).get(at).cloned() else { return Outcome::Stay };
                    self.open = None;
                    return self.choose(info, &value);
                }
                _ => {}
            },
            KeyCode::Delete | KeyCode::Backspace if info.kind == Kind::Items => {
                let mut items = self.data.items(info.key);
                if at < items.len() {
                    items.remove(at);
                    return self.list(info, items);
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    fn input_key(&mut self, key: KeyEvent) -> Outcome {
        let (Some(info), Some(input)) = (self.current(), &mut self.input) else { return Outcome::Stay };
        match key.code {
            KeyCode::Esc => {
                self.input = None;
                self.error = None;
            }
            KeyCode::Enter => {
                let text = input.text.trim().to_string();
                let item = input.item;
                return match (info.kind, item) {
                    (Kind::Number(unit), _) => match number(&text, unit, info.none) {
                        Ok(setting) => self.write(info, setting),
                        Err(why) => {
                            self.error = Some(why);
                            Outcome::Stay
                        }
                    },
                    (_, Some(at)) => {
                        let mut items = self.data.items(info.key);
                        let same = items.iter().position(|i| *i == text).is_some_and(|p| p != at);
                        if same {
                            self.error = Some(format!("{text} is in the list already."));
                            return Outcome::Stay;
                        }
                        match (at < items.len(), text.is_empty()) {
                            (true, true) => {
                                items.remove(at);
                            }
                            (true, false) => items[at] = text,
                            (false, true) => {
                                self.input = None;
                                return Outcome::Stay;
                            }
                            (false, false) => {
                                items.push(text);
                                // The next item can follow at once.
                                self.open = Some(at + 1);
                            }
                        }
                        self.list(info, items)
                    }
                    _ => self.choose(info, &text),
                };
            }
            _ => {
                input.on_key(key);
                self.error = None;
            }
        }
        Outcome::Stay
    }

    /// The keys that work now, for the bottom of the frame.
    fn keys(&self) -> String {
        let Some(info) = self.current() else { return "Esc clear the search".into() };
        if self.input.is_some() {
            return "Enter save · Esc cancel".into();
        }
        if self.open.is_some() {
            return match info.kind {
                Kind::Items => "Enter edit · Del remove · Esc back",
                Kind::Checks(_) => "Space on or off · Esc back",
                _ => "Enter choose · Esc back",
            }
            .into();
        }
        let act = match info.kind {
            Kind::Switch => "←→ on or off · ",
            Kind::Choice(_) => "←→ change · Enter all choices · ",
            Kind::Link if info.key == "@notes" => "",
            Kind::Link => "Enter open · ",
            _ => "Enter edit · ",
        };
        let reset = if self.data.set(info.key) { "Del default · " } else { "" };
        format!("Tab section · {act}{reset}Esc close")
    }

    /// The lines under the list: the explanation, then the source.
    fn about(&self, room: usize, theme: &Theme) -> Vec<Line<'static>> {
        let Some(info) = self.current() else { return Vec::new() };
        let wrap = |text: &str, style: Style| text::wrap(vec![Span::styled(text.to_string(), style)], room, Vec::new(), Vec::new());
        if let Some(error) = &self.error {
            return wrap(&format!("{} {error}", theme.glyphs.fail), theme.error);
        }
        if info.key == "@notes" {
            let notes = if self.data.notes.is_empty() { vec!["The configuration has no notes.".to_string()] } else { self.data.notes.clone() };
            return notes.iter().flat_map(|n| wrap(n, Style::default())).collect();
        }
        let mut lines = wrap(info.help, Style::default());
        if let Some(text) = self.data.overrides.get(info.key) {
            lines.extend(wrap(text, theme.warning));
        }
        // piton: SettingsWindow.sections
        if let (Some((model, window)), "limits.compact_at") = (&self.model, info.key) {
            let part = self.data.value(info.key).and_then(Value::as_f64).unwrap_or_default();
            let most = self.data.value("limits.compact_tokens").and_then(Value::as_u64).filter(|n| *n > 0).unwrap_or(u64::MAX);
            let at = ((*window as f64 * part) as u64).min(most);
            lines.extend(wrap(&format!("{model} holds {} tokens, so this is at {} tokens.", grouped(*window), grouped(at)), theme.accent));
        }
        if info.kind != Kind::Link {
            let source = if self.data.set(info.key) { format!("* you set this; the default is {}", self.data.shown(info, pointer(&self.data.defaults, info.key))) } else { "the default".into() };
            lines.push(Line::from(Span::styled(format!("{} · {source}", info.key), theme.dim)));
        }
        lines
    }
}

/// The rows for the settings and for the explanation.
const LIST: u16 = 11;
const ABOUT: u16 = 5;
/// The width under which the sections have no list.
const NARROW: u16 = 64;

// piton: SettingsWindow.layout
pub fn draw(frame: &mut Frame, sheet: &mut Sheet, screen: Rect, theme: &Theme) {
    let area = overlay::area_of(screen, 100, LIST + ABOUT + 5);
    let inner = overlay::open_box(frame, area, "Settings", &sheet.keys(), theme);
    let base = theme.ws.raised;
    let searching = !sheet.filter.is_empty();
    let mut head = vec![Span::styled("Search ", theme.dim), Span::styled("› ", theme.accent), Span::raw(sheet.filter.clone())];
    if sheet.open.is_none() && sheet.input.is_none() {
        head.push(Span::styled("▏", theme.accent));
    }
    widgets::put(frame, inner.x, inner.y, inner.width, Line::from(head), base);

    // The explanation keeps its rows, and a low window cuts the list.
    let about = ABOUT.min(inner.height.saturating_sub(6));
    let top = inner.y + 2;
    let height = inner.height.saturating_sub(3 + about);
    let narrow = inner.width < NARROW;
    let side = if narrow { 0 } else { SECTIONS.iter().map(|s| width(s)).max().unwrap_or(0) as u16 + 4 };
    if narrow {
        let label = if searching { "All sections".to_string() } else { format!("‹ {} ›", SECTIONS[sheet.section]) };
        widgets::put(frame, inner.x, inner.y + 1, inner.width, Line::from(Span::styled(label, theme.heading)), base);
    } else {
        for (index, name) in SECTIONS.iter().enumerate().take(height as usize) {
            let here = index == sheet.section && !searching;
            let style = if here { theme.ws.highlight.add_modifier(Modifier::BOLD) } else if searching { base.patch(theme.dim) } else { base };
            let room = side as usize - 2;
            widgets::put(frame, inner.x, top + index as u16, side - 2, text::pad(Line::from(Span::styled(format!(" {name}"), style)), room, style), style);
        }
        widgets::vrule(frame, inner.x + side - 1, top, height, theme);
    }

    let list = Rect { x: inner.x + side + u16::from(!narrow), y: top, width: inner.width.saturating_sub(side + u16::from(!narrow)), height };
    let lines = if sheet.open.is_some() { opened(sheet, list.width as usize, theme) } else { settings(sheet, list.width as usize, theme) };
    let (lines, selected) = lines;
    let first = (selected + 1).saturating_sub(height as usize);
    for (index, line) in lines.into_iter().skip(first).take(height as usize).enumerate() {
        widgets::put(frame, list.x, list.y + index as u16, list.width, line, base);
    }

    let below = top + height;
    widgets::rule(frame, Rect { x: inner.x, y: below, width: inner.width, height: 1 }, theme);
    let mut text = sheet.about(inner.width as usize, theme);
    if text.len() > about as usize {
        // The source is the last line, and it stays.
        let last = text.pop();
        text.truncate((about as usize).saturating_sub(1));
        text.extend(last);
    }
    for (index, line) in text.into_iter().take(about as usize).enumerate() {
        widgets::put(frame, inner.x, below + 1 + index as u16, inner.width, line, base);
    }
}

/// One row with its selection band.
fn band(spans: Vec<Span<'static>>, selected: bool, room: usize, theme: &Theme) -> Line<'static> {
    let base = if selected { theme.selection } else { Style::default() };
    let spans = spans.into_iter().map(|s| Span::styled(s.content, base.patch(s.style))).collect::<Vec<_>>();
    text::pad(Line::from(spans), room, base)
}

fn settings(sheet: &Sheet, room: usize, theme: &Theme) -> (Vec<Line<'static>>, usize) {
    let rows = sheet.rows();
    if rows.is_empty() {
        return (vec![Line::from(Span::styled("  no setting matches; Esc clears the search", theme.dim))], 0);
    }
    let searching = !sheet.filter.is_empty();
    let name_of = |i: &Info| if searching { format!("{} › {}", i.section, i.name) } else { i.name.to_string() };
    let names = rows.iter().map(|i| width(&name_of(i))).max().unwrap_or(0).min(room / 2) + 2;
    let row = sheet.row.min(rows.len() - 1);
    let mut lines = Vec::new();
    for (index, info) in rows.iter().enumerate() {
        let selected = index == row;
        let name = text::truncate(&name_of(info), names - 2, "…");
        let left = room.saturating_sub(names + 5);
        let value = match &sheet.input {
            Some(input) if selected => Span::styled(input.shown(left), Style::default().add_modifier(Modifier::BOLD)),
            _ => {
                let shown = text::truncate(&sheet.data.shown(info, sheet.data.value(info.key)), left.saturating_sub(4), "…");
                let turns = selected && matches!(info.kind, Kind::Choice(_) | Kind::Switch);
                Span::styled(if turns { format!("‹ {shown} ›") } else { shown }, if selected { Style::default().add_modifier(Modifier::BOLD) } else { theme.dim })
            }
        };
        let mark = if sheet.data.set(info.key) { "* " } else { "  " };
        let gap = " ".repeat(names.saturating_sub(width(&name)));
        lines.push(band(vec![Span::styled(if selected { "› " } else { "  " }, theme.accent), Span::raw(name), Span::raw(gap), Span::styled(mark, theme.accent), value], selected, room, theme));
    }
    (lines, row)
}

/// The choices or the items of the selected setting.
fn opened(sheet: &Sheet, room: usize, theme: &Theme) -> (Vec<Line<'static>>, usize) {
    let (Some(info), Some(at)) = (sheet.current(), sheet.open) else { return (Vec::new(), 0) };
    let mut lines = vec![Line::from(Span::styled(info.name, theme.heading))];
    let mark = |on: bool| if on { format!("{} ", theme.ws.frame.check) } else { "  ".to_string() };
    let items = sheet.data.items(info.key);
    let now = sheet.data.value(info.key).and_then(Value::as_str).unwrap_or("").to_string();
    let entries: Vec<(String, String)> = match info.kind {
        Kind::Items => items.iter().map(|i| (String::new(), i.clone())).chain([(String::new(), "Add…".to_string())]).collect(),
        Kind::Checks(_) => sheet.data.choices(info).into_iter().map(|(v, l)| (if items.contains(&v) { "[x] " } else { "[ ] " }.to_string(), l)).collect(),
        _ => sheet.data.choices(info).into_iter().map(|(v, l)| (mark(v == now), l)).collect(),
    };
    for (index, (mark, label)) in entries.into_iter().enumerate() {
        let selected = index == at;
        let label = match &sheet.input {
            Some(input) if selected => input.shown(room.saturating_sub(4)),
            _ => text::truncate(&label, room.saturating_sub(8), "…"),
        };
        lines.push(band(vec![Span::styled(if selected { "› " } else { "  " }, theme.accent), Span::styled(mark, theme.accent), Span::raw(label)], selected, room, theme));
    }
    (lines, at + 1)
}

impl App {
    pub(super) fn open_settings(&mut self) {
        // The window shows the file, also when the session has an older copy.
        self.read_settings();
        let model = self.shared.view_state(&self.agent).map(|s| (s.model_name, s.model.context_window));
        self.dialogs.overlay = Some(Overlay::Settings(Box::new(Sheet { model, ..Sheet::new(&self.shared.config) })));
    }

    /// Reads the configuration for the window and for the appearance. The
    /// agent gets it later.
    fn read_settings(&mut self) {
        let root = self.shared.options.root.canonicalize().unwrap_or_else(|_| self.shared.options.root.clone());
        let overrides = piton_chat_core::config::Overrides { profile: Some(self.shared.config.harness.name.clone()) };
        match Config::load_with(&root, &overrides) {
            Ok(config) => self.shared.config = config,
            Err(error) => self.error(format!("The configuration has a problem: {error}")),
        }
    }

    // piton: SettingsWindow.effect
    pub(super) async fn settings_act(&mut self, act: Act) {
        match act {
            Act::Write(key, setting) => {
                let saved = piton_chat_core::settings::set(&self.shared.config.user_path, key, setting);
                if saved.is_ok() {
                    self.screens.settings_changed = true;
                    self.read_settings();
                    if key.starts_with("appearance.") {
                        self.look.appearance = self.shared.config.appearance.clone();
                        self.look.theme = Theme::named(&self.look.appearance.theme);
                        self.transcript.touch_all();
                    }
                }
                if let Some(Overlay::Settings(sheet)) = &mut self.dialogs.overlay {
                    match saved {
                        Ok(()) => sheet.refresh(&self.shared.config),
                        Err(error) => sheet.error = Some(format!("The setting was not saved: {error}")),
                    }
                }
            }
            Act::Open(link) => {
                self.dialogs.overlay = None;
                self.settings_closed().await;
                match link {
                    "@providers" => self.open_providers(),
                    "@models" => self.open_models(),
                    "@judge" => self.open_judge(None),
                    "@web" => self.command("/web").await,
                    _ => self.requests.edit = Some(self.shared.config.user_path.clone()),
                }
            }
        }
    }

    /// Gives the changes to the session after the window closed.
    pub(super) async fn settings_closed(&mut self) {
        if std::mem::take(&mut self.screens.settings_changed) {
            self.apply_config().await;
        }
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
