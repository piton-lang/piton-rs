//! The conversation as entries, and the view on them.
//!
//! Each entry keeps its rendered lines for the width, the expansion and
//! its version. An entry with a spinner or a clock renders again on each
//! frame; the others render once. The view is an anchor: the entry and
//! the line at the top. New output below never moves it, and a resize
//! keeps the same entry at the top. When the view is at the bottom, it
//! follows the output.

use std::collections::HashMap;
use std::time::Instant;

use ratatui::text::Line;
use serde_json::Value;

use piton_chat_core::agent::{HandoffResult, HandoffScope};
use piton_chat_core::tools::ToolOutput;
use piton_source::edit::FileChange;

use super::entries::{self, Context};
use super::text::plain;

#[derive(Debug, Clone, PartialEq)]
pub enum ToolState {
    Streaming { bytes: usize },
    Running,
    Done,
    Failed,
    Denied,
    Stopped,
    Reverted,
}

impl ToolState {
    pub fn live(&self) -> bool {
        matches!(self, ToolState::Streaming { .. } | ToolState::Running)
    }
}

#[derive(Debug, Clone)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub input: Value,
    pub summary: String,
    pub state: ToolState,
    pub started: Instant,
    pub elapsed_ms: Option<u64>,
    /// The last lines of output, with their ANSI codes.
    pub output: Vec<String>,
    pub output_total: usize,
    /// The result that the model got.
    pub content: String,
    pub changes: Vec<piton_source::edit::FileChange>,
}

impl Tool {
    pub fn new(id: String, name: String, input: Value, state: ToolState) -> Tool {
        Tool {
            id,
            name,
            input,
            summary: String::new(),
            state,
            started: Instant::now(),
            elapsed_ms: None,
            output: Vec::new(),
            output_total: 0,
            content: String::new(),
            changes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Warning,
    Error,
    Accent,
}

#[derive(Debug, Clone)]
pub enum Body {
    User { text: String, steered: bool },
    Assistant { text: String, thinking: String, streaming: bool, think_started: Option<Instant>, think_ms: Option<u64> },
    Tools(Vec<Tool>),
    Handoff { scope: HandoffScope, result: Option<HandoffResult>, started: Instant, ms: Option<u64> },
    Outcome(HandoffResult),
    Notice { text: String, level: Level },
    Summary(String),
    Markdown(String),
    Lines(Vec<Line<'static>>),
    /// A run of the tests.
    Tests(super::testing::Progress),
}

/// The tools that read and search. Several in a row group into one line.
pub fn explores(name: &str) -> bool {
    matches!(
        name,
        "read" | "list" | "search" | "outline" | "find_symbol" | "recall" | "load_skill" | "piton_search" | "piton_list" | "piton_query" | "piton_relations"
            | "piton_context" | "piton_diff" | "piton_check" | "piton_associations" | "piton_outstanding"
    )
}

pub struct Entry {
    pub body: Body,
    pub expanded: bool,
    /// The entry belongs to the work of the implementer.
    pub implementer: bool,
    /// A blank line before the entry.
    pub gap: bool,
    version: u64,
    cache: Option<(u64, usize, bool, Vec<Line<'static>>)>,
    /// The rendered lines of the complete part of a streaming answer: the
    /// bytes, the width and the lines.
    stable: Option<(usize, usize, Vec<Line<'static>>)>,
}

impl Entry {
    pub fn live(&self) -> bool {
        match &self.body {
            Body::Tools(tools) => tools.iter().any(|t| t.state.live()),
            Body::Assistant { streaming, think_started, think_ms, .. } => *streaming && think_started.is_some() && think_ms.is_none(),
            Body::Handoff { result, .. } => result.is_none(),
            Body::Tests(run) => run.live(),
            _ => false,
        }
    }

    pub fn selectable(&self) -> bool {
        !matches!(self.body, Body::Notice { .. } | Body::Summary(_))
    }

    /// The text of the entry for a copy.
    pub fn copy_text(&self) -> String {
        match &self.body {
            Body::User { text, .. } | Body::Markdown(text) | Body::Summary(text) => text.clone(),
            Body::Notice { text, .. } => text.trim().to_string(),
            Body::Assistant { text, thinking, .. } => {
                if text.is_empty() {
                    thinking.clone()
                } else {
                    text.clone()
                }
            }
            Body::Tools(tools) => tools
                .iter()
                .map(|t| {
                    let mut s = format!("{} {}", entries::tool_verb(t), t.summary.split_once(' ').filter(|_| t.summary.starts_with('@')).map(|(_, r)| r).unwrap_or(&t.summary));
                    if !t.changes.is_empty() {
                        for change in &t.changes {
                            s.push('\n');
                            s.push_str(&change.diff);
                        }
                    } else if !t.content.is_empty() {
                        s.push('\n');
                        s.push_str(&t.content);
                    }
                    s
                })
                .collect::<Vec<_>>()
                .join("\n\n"),
            Body::Handoff { scope, result, .. } => {
                let mut s = format!("Handoff ({}): {}\n", scope.kind, scope.summary);
                for (key, change) in &scope.changed {
                    s.push_str(&format!("changed {change}: {key}\n"));
                }
                for key in &scope.affected {
                    s.push_str(&format!("affected: {key}\n"));
                }
                if let Some(result) = result {
                    s.push_str(&format!("status: {}\n", result.status));
                }
                s
            }
            Body::Outcome(result) => result.status.clone(),
            Body::Tests(run) => run.text(),
            Body::Lines(lines) => lines.iter().map(plain).collect::<Vec<_>>().join("\n"),
        }
    }

    /// The fenced code blocks of the entry.
    pub fn code_blocks(&self) -> Vec<String> {
        let text = match &self.body {
            Body::Assistant { text, .. } | Body::Markdown(text) | Body::User { text, .. } => text,
            Body::Tools(tools) => return tools.iter().filter(|t| !t.content.is_empty()).map(|t| t.content.clone()).collect(),
            _ => return Vec::new(),
        };
        let mut blocks = Vec::new();
        let mut current: Option<String> = None;
        for line in text.lines() {
            let fence = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
            match (&mut current, fence) {
                (None, true) => current = Some(String::new()),
                (Some(block), true) => {
                    blocks.push(std::mem::take(block));
                    current = None;
                }
                (Some(block), false) => {
                    block.push_str(line);
                    block.push('\n');
                }
                (None, false) => {}
            }
        }
        if let Some(block) = current {
            blocks.push(block);
        }
        blocks
    }
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub matches: Vec<(usize, usize)>,
    pub current: usize,
}

#[derive(Default)]
pub struct Transcript {
    pub entries: Vec<Entry>,
    offsets: Vec<usize>,
    total: usize,
    width: usize,
    /// The view follows the bottom.
    pub follow: bool,
    /// The top of the view when it does not follow: entry and line.
    anchor: (usize, usize),
    /// The entry count when the view stopped following. The entries
    /// after it are new, also after a resize.
    detached_entries: usize,
    pub expand_all: bool,
    tools: HashMap<String, (usize, usize)>,
    pub search: Option<Search>,
}

impl Transcript {
    pub fn new() -> Transcript {
        Transcript { follow: true, ..Default::default() }
    }

    pub fn clear(&mut self) {
        *self = Transcript { follow: true, expand_all: self.expand_all, ..Default::default() };
    }

    pub fn push(&mut self, mut body: Body, implementer: bool) -> usize {
        // piton: Chat.interface.composer
        // A tab or a control character in a message or a notice must not
        // break the screen.
        if let Body::User { text, .. } | Body::Notice { text, .. } | Body::Markdown(text) | Body::Summary(text) = &mut body {
            if let std::borrow::Cow::Owned(clean) = super::text::clean(text) {
                *text = clean;
            }
        }
        // Related lines stay together: calls in a row, notices after calls,
        // and the work of the implementer under its handoff.
        let gap = match (self.entries.last(), &body) {
            (None, _) => false,
            (_, Body::User { .. }) => true,
            (Some(_), Body::Outcome(_)) => false,
            (Some(previous), _) if implementer && !previous.implementer => false,
            (Some(previous), Body::Tools(_) | Body::Notice { .. }) => !matches!(previous.body, Body::Tools(_) | Body::Notice { .. }),
            _ => true,
        };
        self.entries.push(Entry { body, expanded: false, implementer, gap, version: 0, cache: None, stable: None });
        self.entries.len() - 1
    }

    pub fn touch(&mut self, index: usize) {
        if let Some(entry) = self.entries.get_mut(index) {
            entry.version += 1;
        }
    }

    pub fn touch_all(&mut self) {
        for entry in &mut self.entries {
            entry.version += 1;
            entry.stable = None;
        }
    }

    pub fn last_mut(&mut self) -> Option<&mut Entry> {
        self.entries.last_mut()
    }

    /// Adds a tool call: to the group of reads before it, or as an entry
    /// of its own.
    pub fn add_tool(&mut self, tool: Tool, implementer: bool) {
        let id = tool.id.clone();
        let groups = explores(&tool.name);
        if let Some(index) = self.entries.len().checked_sub(1) {
            let entry = &mut self.entries[index];
            if let Body::Tools(tools) = &mut entry.body {
                if groups && entry.implementer == implementer && tools.iter().all(|t| explores(&t.name)) {
                    tools.push(tool);
                    self.tools.insert(id, (index, tools.len() - 1));
                    self.touch(index);
                    return;
                }
            }
        }
        let index = self.push(Body::Tools(vec![tool]), implementer);
        self.tools.insert(id, (index, 0));
    }

    pub fn tool_mut(&mut self, id: &str) -> Option<(usize, &mut Tool)> {
        let (entry, position) = *self.tools.get(id)?;
        let Body::Tools(tools) = &mut self.entries.get_mut(entry)?.body else { return None };
        tools.get_mut(position).map(|t| (entry, t))
    }

    /// The tool that runs a command now, for its output lines.
    pub fn running_command(&mut self) -> Option<(usize, &mut Tool)> {
        let (index, position) = self.entries.iter().enumerate().rev().take(12).find_map(|(i, e)| match &e.body {
            Body::Tools(tools) => tools.iter().position(|t| t.state == ToolState::Running && matches!(t.name.as_str(), "run" | "process")).map(|p| (i, p)),
            _ => None,
        })?;
        let Body::Tools(tools) = &mut self.entries[index].body else { return None };
        Some((index, &mut tools[position]))
    }

    /// Ends each call that has no result, as stopped.
    pub fn stop_live(&mut self) {
        for index in 0..self.entries.len() {
            let mut changed = false;
            match &mut self.entries[index].body {
                Body::Tools(tools) => {
                    for tool in tools.iter_mut().filter(|t| t.state.live()) {
                        tool.state = ToolState::Stopped;
                        tool.elapsed_ms = Some(tool.started.elapsed().as_millis() as u64);
                        changed = true;
                    }
                }
                Body::Assistant { streaming, think_started, think_ms, .. } if *streaming => {
                    *streaming = false;
                    if let (Some(start), None) = (think_started, &think_ms) {
                        *think_ms = Some(start.elapsed().as_millis() as u64);
                    }
                    changed = true;
                }
                Body::Handoff { result, ms, started, .. } if result.is_none() => {
                    *ms = Some(started.elapsed().as_millis() as u64);
                    *result = Some(HandoffResult { status: "stopped".into(), failed: true, ..Default::default() });
                    changed = true;
                }
                _ => {}
            }
            if changed {
                self.entries[index].stable = None;
                self.touch(index);
            }
        }
    }

    /// The lines of an entry, rendered when needed. It gives true when it
    /// rendered them.
    fn render(&mut self, index: usize, ctx: &Context) -> bool {
        let width = ctx.width;
        let expand_all = self.expand_all;
        let entry = &mut self.entries[index];
        let expanded = entry.expanded || expand_all;
        if !entry.live() {
            if let Some((version, w, e, _)) = &entry.cache {
                if *version == entry.version && *w == width && *e == expanded {
                    return false;
                }
            }
        }
        // A streaming answer renders its complete blocks once.
        let lines = if let Body::Assistant { text, streaming: true, .. } = &entry.body {
            let cut = super::markdown::stable_prefix(text);
            let reuse = matches!(&entry.stable, Some((bytes, w, _)) if *bytes == cut && *w == width);
            if !reuse {
                let lines = super::markdown::render(&text[..cut], entries::content_width(ctx, entry), ctx.theme);
                entry.stable = Some((cut, width, lines));
            }
            entries::render(entry, expanded, ctx, entry.stable.as_ref().map(|(b, _, l)| (*b, l.as_slice())))
        } else {
            entry.stable = None;
            entries::render(entry, expanded, ctx, None)
        };
        entry.cache = Some((entry.version, width, expanded, lines));
        true
    }

    /// The index of the last entry when it is an answer that streams.
    fn streaming_assistant(&self) -> Option<usize> {
        let index = self.entries.len().checked_sub(1)?;
        match &self.entries[index].body {
            Body::Assistant { streaming: true, .. } => Some(index),
            _ => None,
        }
    }

    /// Ends the answer that streams, and keeps its time of thought.
    pub fn close_assistant(&mut self) {
        if let Some(index) = self.streaming_assistant() {
            if let Body::Assistant { streaming, think_started, think_ms, .. } = &mut self.entries[index].body {
                *streaming = false;
                if let (Some(start), None) = (think_started, &think_ms) {
                    *think_ms = Some(start.elapsed().as_millis() as u64);
                }
            }
            self.touch(index);
        }
    }

    /// Adds a piece of the answer, in a new entry when none streams.
    pub fn add_text(&mut self, piece: &str, implementer: bool) {
        let index = match self.streaming_assistant() {
            Some(index) => index,
            None => self.push(Body::Assistant { text: String::new(), thinking: String::new(), streaming: true, think_started: None, think_ms: None }, implementer),
        };
        if let Body::Assistant { text, think_started, think_ms, .. } = &mut self.entries[index].body {
            if let (Some(start), None) = (think_started, &think_ms) {
                *think_ms = Some(start.elapsed().as_millis() as u64);
            }
            text.push_str(piece);
        }
        self.touch(index);
    }

    /// Adds a piece of the thought, in a new entry when none streams.
    pub fn add_thinking(&mut self, piece: &str, implementer: bool) {
        let index = match self.streaming_assistant() {
            Some(index) => index,
            None => self.push(Body::Assistant { text: String::new(), thinking: String::new(), streaming: true, think_started: Some(Instant::now()), think_ms: None }, implementer),
        };
        if let Body::Assistant { thinking, think_started, .. } = &mut self.entries[index].body {
            think_started.get_or_insert_with(Instant::now);
            thinking.push_str(piece);
        }
        self.touch(index);
    }

    /// Counts the bytes of the input of a call that streams.
    pub fn tool_bytes(&mut self, id: &str, bytes: usize) {
        if let Some((index, tool)) = self.tool_mut(id) {
            if let ToolState::Streaming { bytes: total } = &mut tool.state {
                *total += bytes;
            }
            self.touch(index);
        }
    }

    /// A call starts with its whole input.
    pub fn tool_running(&mut self, id: String, name: String, input: Value, implementer: bool) {
        if self.tool_mut(&id).is_none() {
            self.add_tool(Tool::new(id.clone(), name, input.clone(), ToolState::Running), implementer);
        }
        if let Some((index, tool)) = self.tool_mut(&id) {
            tool.input = input;
            tool.state = ToolState::Running;
            tool.started = Instant::now();
            self.touch(index);
        }
    }

    /// Adds a line of output to the command that runs.
    pub fn command_line(&mut self, line: String) {
        if let Some((index, tool)) = self.running_command() {
            tool.output.push(line);
            tool.output_total += 1;
            if tool.output.len() > 600 {
                tool.output.drain(..200);
            }
            self.touch(index);
        }
    }

    /// A call ends with its result.
    pub fn tool_done(&mut self, id: &str, output: ToolOutput) {
        if let Some((index, tool)) = self.tool_mut(id) {
            tool.summary = output.summary.clone();
            let denied = output.is_error && (output.content.starts_with("The user did not permit") || output.content.starts_with("Not permitted"));
            tool.state = if denied {
                ToolState::Denied
            } else if output.is_error {
                ToolState::Failed
            } else {
                ToolState::Done
            };
            tool.elapsed_ms = Some(tool.started.elapsed().as_millis() as u64);
            let command = matches!(tool.name.as_str(), "run" | "process");
            if !command || tool.output.is_empty() {
                let lines: Vec<String> = output.content.lines().map(str::to_string).collect();
                tool.output_total = lines.len();
                let skip = lines.len().saturating_sub(600);
                tool.output = lines[skip..].to_vec();
            }
            tool.content = output.content;
            tool.changes = output.changes;
            self.touch(index);
        }
    }

    // piton: Chat.specificationFirst.formatting
    /// The last edit of each file gets the formatted text, so that /undo
    /// accepts it.
    pub fn formatted(&mut self, files: Vec<FileChange>) {
        for file in files {
            let edits = self.entries.iter_mut().rev().filter_map(|e| if let Body::Tools(tools) = &mut e.body { Some(tools) } else { None });
            let last = edits.flat_map(|tools| tools.iter_mut().rev()).flat_map(|t| t.changes.iter_mut()).find(|c| c.path == file.path);
            if let Some(change) = last.filter(|c| c.after_revision == file.before_revision) {
                change.after_revision = file.after_revision;
            }
        }
    }

    /// The open handoff ends with its result and its time.
    pub fn end_handoff(&mut self, result: &HandoffResult) {
        if let Some(index) = self.entries.iter().rposition(|e| matches!(e.body, Body::Handoff { result: None, .. })) {
            if let Body::Handoff { result: slot, started, ms, .. } = &mut self.entries[index].body {
                *ms = Some(started.elapsed().as_millis() as u64);
                *slot = Some(result.clone());
            }
            self.touch(index);
        }
    }

    /// The places of the applied edits of the conversation, in their order.
    pub fn applied_edits(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if let Body::Tools(tools) = &entry.body {
                out.extend(tools.iter().enumerate().filter(|(_, t)| t.state == ToolState::Done && !t.changes.is_empty()).map(|(place, _)| (index, place)));
            }
        }
        out
    }

    /// The changes of the calls at the places.
    pub fn changes_of(&self, calls: &[(usize, usize)]) -> Vec<FileChange> {
        let mut out = Vec::new();
        for (index, place) in calls {
            if let Some(Body::Tools(tools)) = self.entries.get(*index).map(|e| &e.body) {
                out.extend(tools.get(*place).into_iter().flat_map(|t| t.changes.iter().cloned()));
            }
        }
        out
    }

    /// Removes the last message of the user that the model did not get.
    /// It gives true when there was one.
    pub fn withdraw_message(&mut self) -> bool {
        let Some(index) = self.entries.iter().rposition(|e| matches!(e.body, Body::User { steered: false, .. })) else { return false };
        self.entries.remove(index);
        let entries = std::mem::take(&mut self.entries);
        let expand = self.expand_all;
        self.clear();
        self.expand_all = expand;
        for entry in entries {
            let index = self.push(entry.body, entry.implementer);
            self.entries[index].expanded = entry.expanded;
        }
        true
    }

    /// Renders what changed and computes the offsets for a width.
    pub fn layout(&mut self, ctx: &Context) {
        if self.width != ctx.width {
            self.width = ctx.width;
        }
        self.offsets.clear();
        let mut total = 0;
        let mut changed = Vec::new();
        for index in 0..self.entries.len() {
            if self.render(index, ctx) {
                changed.push(index);
            }
            self.offsets.push(total);
            total += self.entries[index].cache.as_ref().map(|c| c.3.len()).unwrap_or(0);
        }
        self.total = total;
        self.refind(&changed);
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn lines(&self, index: usize) -> &[Line<'static>] {
        self.entries.get(index).and_then(|e| e.cache.as_ref()).map(|c| c.3.as_slice()).unwrap_or(&[])
    }

    pub fn offset(&self, index: usize) -> usize {
        self.offsets.get(index).copied().unwrap_or(self.total)
    }

    /// The entry and the line of an absolute line.
    pub fn locate(&self, line: usize) -> Option<(usize, usize)> {
        if self.offsets.is_empty() || line >= self.total {
            return None;
        }
        let index = match self.offsets.binary_search(&line) {
            Ok(mut i) => {
                // Entries without lines share an offset; take the last.
                while i + 1 < self.offsets.len() && self.offsets[i + 1] == line {
                    i += 1;
                }
                i
            }
            Err(i) => i - 1,
        };
        Some((index, line - self.offsets[index]))
    }

    /// The first line of the view for a height.
    pub fn top(&self, height: usize) -> usize {
        let max = self.total.saturating_sub(height);
        if self.follow {
            return max;
        }
        (self.offset(self.anchor.0) + self.anchor.1).min(max)
    }

    fn set_top(&mut self, top: usize, height: usize) {
        let max = self.total.saturating_sub(height);
        if top >= max {
            self.follow = true;
            return;
        }
        if self.follow {
            self.detached_entries = self.entries.len();
        }
        self.follow = false;
        self.anchor = self.locate(top).unwrap_or((0, 0));
    }

    pub fn scroll(&mut self, delta: isize, height: usize) {
        let top = self.top(height) as isize + delta;
        self.set_top(top.max(0) as usize, height);
    }

    pub fn to_bottom(&mut self) {
        self.follow = true;
    }

    pub fn to_top(&mut self, height: usize) {
        self.set_top(0, height);
    }

    /// Scrolls so that an entry shows, its start first.
    pub fn reveal(&mut self, index: usize, height: usize) {
        let start = self.offset(index);
        let end = start + self.lines(index).len();
        let top = self.top(height);
        if start < top {
            self.set_top(start, height);
        } else if end > top + height {
            let wanted = if end - start > height { start } else { end - height };
            self.set_top(wanted, height);
        }
    }

    /// Lines below the view, and new lines since the view stopped
    /// following.
    pub fn below(&self, height: usize) -> (usize, usize) {
        if self.follow {
            return (0, 0);
        }
        let below = self.total.saturating_sub(self.top(height) + height);
        let new = if self.detached_entries < self.entries.len() { self.total.saturating_sub(self.offset(self.detached_entries)) } else { 0 };
        (below, new.min(below))
    }

    // piton: Chat.interface.conversation
    /// Finds the query again in the entries that rendered again, such as
    /// after a resize, an expansion or new output. The current match stays.
    fn refind(&mut self, changed: &[usize]) {
        let Some(search) = &mut self.search else { return };
        if changed.is_empty() || search.query.is_empty() {
            return;
        }
        let current = search.matches.get(search.current).copied();
        let query = search.query.to_lowercase();
        search.matches.retain(|(entry, _)| changed.binary_search(entry).is_err() && *entry < self.entries.len());
        for &index in changed {
            let Some(cache) = &self.entries[index].cache else { continue };
            for (line_index, line) in cache.3.iter().enumerate() {
                if plain(line).to_lowercase().contains(&query) {
                    search.matches.push((index, line_index));
                }
            }
        }
        search.matches.sort_unstable();
        search.current = match current {
            Some(current) => search.matches.iter().position(|m| *m >= current).unwrap_or(search.matches.len()).min(search.matches.len().saturating_sub(1)),
            None => search.matches.len().saturating_sub(1),
        };
    }

    /// Finds the query in the rendered text.
    pub fn find(&mut self) {
        let Some(search) = &mut self.search else { return };
        search.matches.clear();
        if search.query.is_empty() {
            return;
        }
        let query = search.query.to_lowercase();
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(cache) = &entry.cache else { continue };
            for (line_index, line) in cache.3.iter().enumerate() {
                if plain(line).to_lowercase().contains(&query) {
                    search.matches.push((index, line_index));
                }
            }
        }
        search.current = search.matches.len().saturating_sub(1);
    }

    pub fn current_match(&self) -> Option<usize> {
        let search = self.search.as_ref()?;
        let (entry, line) = *search.matches.get(search.current)?;
        Some(self.offset(entry) + line)
    }

    /// The text of absolute lines, for a copy.
    pub fn text_between(&self, from: (usize, usize), to: (usize, usize)) -> String {
        let (start, end) = if from <= to { (from, to) } else { (to, from) };
        let mut out = Vec::new();
        for line in start.0..=end.0 {
            let Some((entry, at)) = self.locate(line) else { break };
            let text = plain(&self.lines(entry)[at]);
            let a = if line == start.0 { column_index(&text, start.1) } else { 0 };
            let b = if line == end.0 { column_index(&text, end.1 + 1) } else { text.len() };
            out.push(text[a..b.max(a)].trim_end().to_string());
        }
        out.join("\n")
    }
}

/// The byte offset of the grapheme at a display column. Columns count
/// graphemes, as the wrap of the lines does.
pub fn column_index(text: &str, column: usize) -> usize {
    let mut used = 0;
    for (index, g) in unicode_segmentation::UnicodeSegmentation::grapheme_indices(text, true) {
        let w = super::text::width(g);
        if used + w > column {
            return index;
        }
        used += w;
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::theme::Theme;

    fn ctx(theme: &Theme, width: usize) -> Context<'_> {
        Context { theme, width, appearance: piton_chat_core::config::Appearance::default() }
    }

    fn filled(n: usize) -> Transcript {
        let mut t = Transcript::new();
        for i in 0..n {
            t.push(Body::Notice { text: format!("line {i}"), level: Level::Info }, false);
        }
        t
    }

    #[test]
    fn output_below_does_not_move_a_scrolled_view() {
        let theme = Theme::plain();
        let mut t = filled(100);
        t.layout(&ctx(&theme, 40));
        assert!(t.follow);
        assert_eq!(t.top(10), t.total() - 10);
        t.scroll(-30, 10);
        assert!(!t.follow);
        let top = t.top(10);
        for i in 0..50 {
            t.push(Body::Notice { text: format!("more {i}"), level: Level::Info }, false);
        }
        t.layout(&ctx(&theme, 40));
        assert_eq!(t.top(10), top, "the view stays where the user put it");
        let (below, new) = t.below(10);
        assert!(below > 50 && new == 50, "{below} {new}");
        t.scroll(10_000, 10);
        assert!(t.follow, "scrolling to the bottom follows again");
    }

    #[test]
    fn resize_keeps_the_entry_at_the_top() {
        let theme = Theme::plain();
        let mut t = Transcript::new();
        for i in 0..40 {
            t.push(Body::Markdown(format!("paragraph {i} with words that wrap when the width is small enough to wrap them")), false);
        }
        t.layout(&ctx(&theme, 100));
        t.scroll(-40, 10);
        let (entry, _) = t.locate(t.top(10)).unwrap();
        t.layout(&ctx(&theme, 30));
        let (after, _) = t.locate(t.top(10)).unwrap();
        assert_eq!(entry, after);
    }

    // piton: Chat.interface.conversation
    #[test]
    fn search_matches_follow_new_output_and_expansion() {
        let theme = Theme::plain();
        let mut t = filled(3);
        t.layout(&ctx(&theme, 40));
        t.search = Some(Search { query: "line".into(), ..Default::default() });
        t.find();
        assert_eq!(t.search.as_ref().unwrap().matches.len(), 3);
        t.search.as_mut().unwrap().current = 1;
        let current = t.search.as_ref().unwrap().matches[1];
        // New output after the search shows as a match without a new query.
        t.push(Body::Notice { text: "line 3".into(), level: Level::Info }, false);
        t.layout(&ctx(&theme, 40));
        let search = t.search.as_ref().unwrap();
        assert_eq!(search.matches.len(), 4);
        assert_eq!(search.matches[search.current], current, "the current match stays");
        // A change of an entry finds it again too.
        if let Body::Notice { text, .. } = &mut t.entries[0].body {
            *text = "gone".into();
        }
        t.touch(0);
        t.layout(&ctx(&theme, 40));
        assert_eq!(t.search.as_ref().unwrap().matches.len(), 3);
    }

    #[test]
    fn reads_group_and_commands_do_not() {
        let mut t = Transcript::new();
        let tool = |id: &str, name: &str| Tool {
            id: id.into(),
            name: name.into(),
            input: Value::Null,
            summary: String::new(),
            state: ToolState::Running,
            started: Instant::now(),
            elapsed_ms: None,
            output: vec![],
            output_total: 0,
            content: String::new(),
            changes: vec![],
        };
        t.add_tool(tool("1", "read"), false);
        t.add_tool(tool("2", "search"), false);
        t.add_tool(tool("3", "run"), false);
        t.add_tool(tool("4", "read"), false);
        assert_eq!(t.entries.len(), 3);
        assert!(t.tool_mut("2").is_some_and(|(i, _)| i == 0));
        assert!(t.tool_mut("4").is_some_and(|(i, _)| i == 2));
    }

    #[test]
    fn streaming_answer_renders_its_complete_part_once() {
        let theme = Theme::plain();
        let mut t = Transcript::new();
        t.push(Body::Assistant { text: "first para\n\nsecond".into(), thinking: String::new(), streaming: true, think_started: None, think_ms: None }, false);
        t.layout(&ctx(&theme, 40));
        let texts: Vec<String> = t.lines(0).iter().map(plain).collect();
        assert!(texts.iter().any(|l| l.contains("first para")) && texts.iter().any(|l| l.contains("second")), "{texts:?}");
        if let Body::Assistant { text, .. } = &mut t.entries[0].body {
            text.push_str(" more");
        }
        t.touch(0);
        t.layout(&ctx(&theme, 40));
        let texts: Vec<String> = t.lines(0).iter().map(plain).collect();
        assert!(texts.iter().any(|l| l.contains("second more")), "{texts:?}");
    }
}
