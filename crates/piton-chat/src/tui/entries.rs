//! The lines of each kind of entry.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;

use super::text::{self, line_width, plural, truncate, width, wrap};
use super::theme::Theme;
use super::transcript::{explores, Body, Entry, Level, Tool, ToolState};
use super::{diff, highlight, markdown};
use piton_chat_core::config::Appearance;

pub struct Context<'a> {
    pub theme: &'a Theme,
    pub width: usize,
    pub appearance: Appearance,
}

/// The width of the content of an entry: the work of the implementer has
/// a rule at its left.
pub fn content_width(ctx: &Context, entry: &Entry) -> usize {
    ctx.width.saturating_sub(if entry.implementer { 2 } else { 0 }).max(10)
}

pub fn verb(name: &str) -> String {
    match name {
        "read" => "Read",
        "list" => "List",
        "search" => "Search",
        "outline" => "Outline",
        "find_symbol" => "Find",
        "edit" => "Edit",
        "run" => "Run",
        "process" => "Process",
        "recall" => "Recall",
        "load_skill" => "Skill",
        "piton_search" => "Search spec",
        "piton_list" => "List spec",
        "piton_query" => "Query",
        "piton_relations" => "Relations",
        "piton_context" => "Context",
        "piton_diff" => "Spec diff",
        "piton_check" => "Check spec",
        "import_evidence" => "Evidence",
        "import_update" => "Import",
        "import_adopt" => "Adopt",
        "piton_associations" => "Associations",
        "piton_outstanding" => "Outstanding",
        "piton_acknowledge" => "Acknowledge",
        "begin_implementation" => "Hand off",
        "repair_implementation" => "Repair",
        "request_specification_change" => "Give back",
        "web_search" => "Searching",
        "web_fetch" => "Reading",
        "web_find" => "Finding",
        "docs" => "Local",
        other => return other.replace('_', " "),
    }
    .to_string()
}

// piton: Workstation.status
/// The action of a call that runs, as the status line shows it: a verb in
/// the -ing form, then the subject. It comes from the events only.
pub fn action(name: &str, input: &Value) -> String {
    let subject = subject(name, input);
    let verb = match name {
        "read" | "web_fetch" => "reading",
        "list" | "piton_list" => "listing",
        "search" | "piton_search" | "web_search" => "searching",
        "outline" => "outlining",
        "find_symbol" | "web_find" => "finding",
        "edit" => "updating",
        "run" if piton_chat_core::workflow::is_check(&subject) => "checking with",
        "run" => "running",
        "process" => "managing the process",
        "recall" => "recalling",
        "load_skill" => "loading the skill",
        "piton_query" | "piton_context" | "piton_relations" | "piton_associations" => "reading the specification:",
        "piton_diff" => "comparing the specification",
        "piton_check" => "checking the specification",
        "import_evidence" => "reading the source",
        "import_update" => "planning the import",
        "import_adopt" => "adopting the specification",
        "piton_outstanding" => "finding outstanding work",
        "piton_acknowledge" => "acknowledging",
        "begin_implementation" => "handing off",
        "repair_implementation" => "repairing",
        "request_specification_change" => "giving back to the author:",
        piton_chat_core::accounting::TOOL => "accounting for",
        "docs" => "reading local documentation:",
        other => return format!("{} {subject}", verb(other).to_lowercase()).trim().to_string(),
    };
    format!("{verb} {subject}").trim().to_string()
}

/// A short subject of a call, from its input.
pub fn subject(name: &str, input: &Value) -> String {
    let get = |key: &str| input.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let text = match name {
        "run" => get("command"),
        "edit" => input.get("changes").and_then(|c| c.as_array()).map(|changes| {
            let mut paths: Vec<&str> = changes.iter().filter_map(|c| c.get("path").and_then(|p| p.as_str())).collect();
            paths.dedup();
            paths.join(", ")
        }),
        "search" | "piton_search" => get("pattern").or_else(|| get("query")).map(|p| format!("`{p}`")),
        "piton_context" => input.get("targets").and_then(|t| t.as_array()).map(|t| t.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")),
        "begin_implementation" => Some(if input.get("outstanding").and_then(Value::as_bool) == Some(true) { "outstanding work".into() } else { "the changes of this request".into() }),
        "repair_implementation" => get("defect"),
        "request_specification_change" => get("description").or_else(|| get("problem")).or_else(|| get("reason")),
        piton_chat_core::accounting::TOOL => input.get("groups").and_then(|g| g.as_array()).map(|groups| {
            let count: usize = groups.iter().filter_map(|g| g.get("declarations").and_then(|d| d.as_array())).map(Vec::len).sum();
            format!("{count} declaration{}", if count == 1 { "" } else { "s" })
        }),
        "web_search" => get("query"),
        "web_fetch" => get("url").map(|u| piton_chat_core::tools::web::short_url(&u)),
        "web_find" => get("heading").map(|h| format!("§ {h}")).or_else(|| get("pattern")),
        "docs" => Some([get("package"), get("path").or_else(|| get("pattern"))].into_iter().flatten().collect::<Vec<_>>().join(" · ")).filter(|s| !s.is_empty()).or(Some("dependencies".into())),
        _ => ["path", "name", "target", "query", "id", "action", "command"].iter().find_map(|k| get(k)),
    };
    let text = text.unwrap_or_default();
    text.lines().next().unwrap_or("").to_string()
}

/// The subject that shows: the summary of the result without the name
/// of the tool, or the subject of the input.
fn shown_subject(tool: &Tool) -> String {
    if tool.summary.is_empty() {
        return subject(&tool.name, &tool.input);
    }
    let rest = tool.summary.strip_prefix(&format!("{} ", tool.name)).unwrap_or(&tool.summary);
    let rest = rest.strip_prefix("$ ").unwrap_or(rest);
    let rest = split_verb(rest).map(|(_, rest)| rest).unwrap_or(rest);
    rest.lines().next().unwrap_or("").to_string()
}

/// A summary can start with `@Verb `, which replaces the verb of the tool,
/// such as `@Cached` for a page from the cache.
fn split_verb(summary: &str) -> Option<(&str, &str)> {
    let rest = summary.strip_prefix('@')?;
    let (verb, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    verb.chars().all(char::is_alphabetic).then_some((verb, rest))
}

/// The verb that shows for a call: the one of its summary, else the one
/// of its tool.
pub fn tool_verb(tool: &Tool) -> String {
    let rest = tool.summary.strip_prefix(&format!("{} ", tool.name)).unwrap_or(&tool.summary);
    split_verb(rest).map(|(verb, _)| verb.to_string()).unwrap_or_else(|| verb(&tool.name))
}

fn mark(state: &ToolState, theme: &Theme, since: std::time::Instant) -> (String, Style) {
    let g = &theme.glyphs;
    match state {
        ToolState::Streaming { .. } | ToolState::Running => (text::spinner(theme, since).to_string(), theme.accent),
        ToolState::Done => (g.ok.to_string(), theme.ok),
        ToolState::Failed => (g.fail.to_string(), theme.error),
        ToolState::Denied => (g.denied.to_string(), theme.warning),
        ToolState::Stopped => (g.stopped.to_string(), theme.warning),
        ToolState::Reverted => ("↺".to_string(), theme.dim),
    }
}

/// A line with text at the left and facts at the right.
pub(super) fn split_line(mut left: Vec<Span<'static>>, right: Vec<Span<'static>>, width_: usize, theme: &Theme) -> Line<'static> {
    let right_w: usize = right.iter().map(|s| width(&s.content)).sum();
    let room = width_.saturating_sub(right_w + if right_w > 0 { 2 } else { 0 });
    let line = text::truncate_line(Line::from(std::mem::take(&mut left)), room, theme.glyphs.ellipsis);
    let used = line_width(&line);
    let mut spans = line.spans;
    if right_w > 0 {
        spans.push(Span::raw(" ".repeat(width_.saturating_sub(used + right_w).max(2))));
        spans.extend(right);
    }
    Line::from(spans)
}

fn is_spec(path: &str) -> bool {
    path.ends_with(".pi")
}

fn tool_line(tool: &Tool, indent: usize, width_: usize, theme: &Theme) -> Line<'static> {
    let (m, m_style) = mark(&tool.state, theme, tool.started);
    let subject = shown_subject(tool);
    let subject_style = if tool.changes.iter().any(|c| is_spec(&c.path)) || (tool.name == "edit" && subject.ends_with(".pi")) { theme.specification } else { theme.dim };
    let left = vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(format!("{m} "), m_style),
        Span::styled(tool_verb(tool), Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(subject, subject_style),
    ];
    let mut right = Vec::new();
    let (added, removed) = tool.changes.iter().fold((0, 0), |(a, r), c| (a + c.added, r + c.removed));
    if !tool.changes.is_empty() {
        right.push(Span::styled(format!("+{added}"), theme.added));
        right.push(Span::styled(format!(" -{removed}"), theme.removed));
    }
    let facts = match &tool.state {
        // The demo and some providers send the input at once, so no count shows.
        ToolState::Streaming { bytes: 0 } => format!("waiting · {}", text::since(tool.started)),
        ToolState::Streaming { bytes } => format!("writing {} · {}", bytes_text(*bytes), text::since(tool.started)),
        ToolState::Running if tool.output_total > 0 => format!("{} · {}", plural(tool.output_total, "line"), text::since(tool.started)),
        ToolState::Running => text::since(tool.started),
        ToolState::Denied => "not permitted".into(),
        ToolState::Stopped => "stopped".into(),
        ToolState::Reverted => "reverted".into(),
        _ => tool.elapsed_ms.filter(|ms| *ms >= 1000).map(text::duration).unwrap_or_default(),
    };
    if !facts.is_empty() {
        if !right.is_empty() {
            right.push(Span::styled("  ", theme.faint));
        }
        right.push(Span::styled(facts, theme.faint));
    }
    split_line(left, right, width_, theme)
}

fn bytes_text(n: usize) -> String {
    if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

/// The body of an expanded or failed call.
fn tool_body(tool: &Tool, expanded: bool, ctx: &Context, width_: usize, out: &mut Vec<Line<'static>>) {
    let theme = ctx.theme;
    let indent = "    ";
    let inner = width_.saturating_sub(indent.len());
    // Edits show their diffs.
    if !tool.changes.is_empty() {
        let small = tool.changes.iter().map(|c| c.added + c.removed).sum::<usize>() <= 24;
        if expanded || (ctx.appearance.inline_diffs && small && tool.state == ToolState::Done) {
            let limit = if expanded { 2000 } else { 30 };
            for change in &tool.changes {
                if tool.changes.len() > 1 {
                    let style = if is_spec(&change.path) { theme.specification } else { theme.dim };
                    out.push(Line::from(vec![Span::raw(indent), Span::styled(format!("{} {}", change.action, change.path), style)]));
                }
                for line in diff::render(&change.diff, &change.path, inner, limit, theme) {
                    let mut spans = vec![Span::raw(indent)];
                    spans.extend(line.spans);
                    out.push(Line::from(spans));
                }
            }
        }
        return;
    }
    let command = matches!(tool.name.as_str(), "run" | "process");
    let failed = matches!(tool.state, ToolState::Failed | ToolState::Denied);
    let lines: Vec<String> = if command && !tool.output.is_empty() {
        tool.output.clone()
    } else if !tool.content.is_empty() && (expanded || failed) {
        tool.content.lines().map(str::to_string).collect()
    } else {
        tool.output.clone()
    };
    let tail = if tool.state.live() {
        if ctx.appearance.tool_density == "detailed" {
            12
        } else {
            6
        }
    } else if expanded {
        400
    } else if failed {
        8
    } else {
        0
    };
    if tail == 0 || lines.is_empty() {
        return;
    }
    let skip = lines.len().saturating_sub(tail);
    let gutter = Span::styled(format!("  {} ", theme.glyphs.gutter), if failed { theme.error } else { theme.faint });
    if skip > 0 {
        out.push(Line::from(vec![gutter.clone(), Span::styled(format!("{} {} earlier lines", theme.glyphs.ellipsis, skip + tool.output_total.saturating_sub(lines.len())), theme.faint)]));
    }
    let base = if command { Style::default() } else { theme.dim };
    for line in &lines[skip..] {
        let styled = highlight::ansi(line, base);
        for part in wrap(styled.spans, inner, vec![gutter.clone()], vec![gutter.clone()]) {
            out.push(part);
        }
    }
}

fn tools_lines(tools: &[Tool], expanded: bool, ctx: &Context, width_: usize) -> Vec<Line<'static>> {
    let theme = ctx.theme;
    let mut out = Vec::new();
    if tools.len() == 1 || !tools.iter().all(|t| explores(&t.name)) {
        for tool in tools {
            out.push(tool_line(tool, 0, width_, theme));
            tool_body(tool, expanded, ctx, width_, &mut out);
        }
        return out;
    }
    // A group of reads and searches.
    let running = tools.iter().find(|t| t.state.live());
    let failed = tools.iter().filter(|t| matches!(t.state, ToolState::Failed | ToolState::Denied)).count();
    let started = tools.iter().map(|t| t.started).min().unwrap_or_else(std::time::Instant::now);
    let state = if running.is_some() {
        ToolState::Running
    } else if failed == tools.len() {
        ToolState::Failed
    } else {
        ToolState::Done
    };
    let (m, m_style) = mark(&state, theme, started);
    let mut counts: Vec<(String, usize)> = Vec::new();
    for tool in tools {
        let noun = match tool.name.as_str() {
            "read" => "file",
            "search" | "piton_search" => "search",
            "list" | "piton_list" => "listing",
            "outline" => "outline",
            "find_symbol" => "symbol",
            "piton_query" | "piton_context" | "piton_relations" => "declaration",
            _ => "lookup",
        };
        match counts.iter_mut().find(|(n, _)| n == noun) {
            Some((_, c)) => *c += 1,
            None => counts.push((noun.to_string(), 1)),
        }
    }
    let what = counts.iter().map(|(n, c)| plural(*c, n)).collect::<Vec<_>>().join(", ");
    let caret = if expanded { theme.glyphs.expanded } else { theme.glyphs.collapsed };
    let left = vec![
        Span::styled(format!("{m} "), m_style),
        Span::styled(if running.is_some() { "Exploring" } else { "Explored" }, Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {what}"), theme.dim),
        Span::styled(format!(" {caret}"), theme.faint),
    ];
    let mut right = Vec::new();
    if failed > 0 {
        right.push(Span::styled(format!("{failed} failed"), theme.error));
        right.push(Span::raw("  "));
    }
    let total: u64 = tools.iter().filter_map(|t| t.elapsed_ms).sum();
    if running.is_none() && total >= 1000 {
        right.push(Span::styled(text::duration(total), theme.faint));
    }
    out.push(split_line(left, right, width_, theme));
    if expanded {
        for tool in tools {
            out.push(tool_line(tool, 2, width_, theme));
            tool_body(tool, true, ctx, width_, &mut out);
        }
    } else if let Some(tool) = running {
        out.push(tool_line(tool, 2, width_, theme));
    }
    out
}

fn short_key(key: &str) -> &str {
    key.rsplit('#').next().unwrap_or(key)
}

fn handoff_lines(scope: &piton_chat_core::agent::HandoffScope, result: Option<&piton_chat_core::agent::HandoffResult>, started: std::time::Instant, ms: Option<u64>, expanded: bool, ctx: &Context, width_: usize) -> Vec<Line<'static>> {
    let theme = ctx.theme;
    let title = match scope.kind.as_str() {
        "repair" => "Repair",
        "outstanding" => "Implementation of outstanding work",
        _ => "Implementation",
    };
    let (m, m_style) = match result {
        None => (text::spinner(theme, started).to_string(), theme.implementation),
        Some(r) if r.completed => (theme.glyphs.ok.to_string(), theme.ok),
        Some(r) if r.failed => (theme.glyphs.fail.to_string(), theme.error),
        Some(_) => (theme.glyphs.handoff.to_string(), theme.warning),
    };
    let mut scope_text = Vec::new();
    if !scope.changed.is_empty() {
        scope_text.push(format!("{} changed", scope.changed.len()));
    }
    if !scope.affected.is_empty() {
        scope_text.push(format!("{} affected", scope.affected.len()));
    }
    if !scope.governing.is_empty() {
        scope_text.push(plural(scope.governing.len(), "declaration"));
    }
    let caret = if expanded { theme.glyphs.expanded } else { theme.glyphs.collapsed };
    let left = vec![
        Span::styled(format!("{m} "), m_style),
        Span::styled(title.to_string(), theme.implementation.add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {}", scope_text.join(", ")), theme.dim),
        Span::styled(format!(" {caret}"), theme.faint),
    ];
    let time = ms.map(text::duration).unwrap_or_else(|| text::since(started));
    let right = vec![Span::styled(time, theme.faint)];
    let mut out = vec![split_line(left, right, width_, theme)];
    let names = |keys: &mut dyn Iterator<Item = String>| keys.collect::<Vec<_>>().join(", ");
    let label = |text: &str| Span::styled(format!("  {text:<9}"), theme.faint);
    if expanded {
        for (key, change) in &scope.changed {
            out.push(Line::from(vec![label(change), Span::styled(key.clone(), theme.specification)]));
        }
        for key in &scope.affected {
            out.push(Line::from(vec![label("affected"), Span::styled(key.clone(), theme.dim)]));
        }
        for key in &scope.governing {
            out.push(Line::from(vec![label("governs"), Span::styled(key.clone(), theme.specification)]));
        }
    } else {
        if !scope.changed.is_empty() {
            let text = names(&mut scope.changed.iter().map(|(k, _)| short_key(k).to_string()));
            out.extend(wrap(vec![Span::styled(text, theme.specification)], width_, vec![label("changed")], vec![Span::raw(" ".repeat(11))]).into_iter().take(2));
        }
        if !scope.affected.is_empty() {
            let text = names(&mut scope.affected.iter().map(|k| short_key(k).to_string()));
            out.extend(wrap(vec![Span::styled(text, theme.dim)], width_, vec![label("affected")], vec![Span::raw(" ".repeat(11))]).into_iter().take(2));
        }
    }
    out
}

fn outcome_line(result: &piton_chat_core::agent::HandoffResult, theme: &Theme) -> Vec<Span<'static>> {
    let style = if result.completed {
        theme.ok
    } else if result.failed {
        theme.error
    } else {
        theme.warning
    };
    let mut spans = vec![Span::styled(result.status.clone(), style)];
    let spec = result.files.iter().filter(|f| is_spec(f)).count();
    let code = result.files.len() - spec;
    if code > 0 {
        spans.push(Span::styled(format!(" · {} changed", plural(code, "file")), theme.dim));
    }
    if result.tally.passed + result.tally.failed > 0 {
        let (passed, failed) = (result.tally.passed, result.tally.failed);
        spans.push(Span::styled(" · checks ", theme.dim));
        if passed > 0 {
            spans.push(Span::styled(format!("{passed} passed"), theme.ok));
        }
        if failed > 0 {
            if passed > 0 {
                spans.push(Span::styled(", ", theme.dim));
            }
            spans.push(Span::styled(format!("{failed} failed"), theme.error));
        }
    }
    spans
}

fn reasoning_lines(thinking: &str, streaming: bool, think_ms: Option<u64>, think_started: Option<std::time::Instant>, expanded: bool, ctx: &Context, width_: usize) -> Vec<Line<'static>> {
    let theme = ctx.theme;
    if thinking.trim().is_empty() || ctx.appearance.reasoning == "hidden" {
        return Vec::new();
    }
    let style = theme.faint.add_modifier(Modifier::ITALIC);
    let show_all = expanded || ctx.appearance.reasoning == "expanded";
    let live = streaming && think_ms.is_none();
    let caret = if show_all { theme.glyphs.expanded } else { theme.glyphs.collapsed };
    let time = think_ms.map(text::duration).or_else(|| think_started.map(text::since)).unwrap_or_default();
    let head = if live { format!("Thinking {time}") } else { format!("Thought for {time}") };
    let mut out = vec![Line::from(vec![Span::styled(head, theme.dim.add_modifier(Modifier::ITALIC)), Span::styled(format!(" {caret}"), theme.faint)])];
    if show_all {
        for paragraph in thinking.trim().split('\n') {
            out.extend(wrap(vec![Span::styled(paragraph.to_string(), style)], width_, vec![Span::raw("  ")], vec![Span::raw("  ")]));
        }
    } else if live {
        // The last line of the reasoning shows while it streams.
        let last = thinking.trim().lines().next_back().unwrap_or("");
        out.push(Line::from(vec![Span::raw("  "), Span::styled(truncate(last, width_.saturating_sub(2), theme.glyphs.ellipsis), style)]));
    }
    out
}

/// The lines of an entry. `stable` is the rendered complete part of a
/// streaming answer: its bytes and lines.
pub fn render(entry: &Entry, expanded: bool, ctx: &Context, stable: Option<(usize, &[Line<'static>])>) -> Vec<Line<'static>> {
    let theme = ctx.theme;
    let width_ = content_width(ctx, entry);
    let mut body: Vec<Line<'static>> = Vec::new();
    match &entry.body {
        Body::User { text, steered } => {
            let bar = Span::styled(format!("{} ", theme.glyphs.bar), theme.user);
            for paragraph in text.split('\n') {
                body.extend(wrap(vec![Span::raw(paragraph.to_string())], width_, vec![bar.clone()], vec![bar.clone()]));
            }
            if *steered {
                body.push(Line::from(vec![bar, Span::styled("sent during the turn; reached the model with the tool results", theme.faint)]));
            }
        }
        Body::Assistant { text, thinking, streaming, think_started, think_ms } => {
            body.extend(reasoning_lines(thinking, *streaming, *think_ms, *think_started, expanded, ctx, width_));
            if !text.is_empty() {
                if !body.is_empty() {
                    body.push(Line::default());
                }
                match stable {
                    Some((bytes, lines)) => {
                        body.extend(lines.iter().cloned());
                        let tail = &text[bytes..];
                        if !tail.trim().is_empty() {
                            if !lines.is_empty() {
                                body.push(Line::default());
                            }
                            body.extend(markdown::render(tail, width_, theme));
                        }
                    }
                    None => body.extend(markdown::render(text, width_, theme)),
                }
                if entry.implementer {
                    body = body.into_iter().map(|l| Line::from(l.spans.into_iter().map(|s| Span::styled(s.content, theme.dim.patch(s.style))).collect::<Vec<_>>())).collect();
                }
            }
        }
        Body::Tools(tools) => body = tools_lines(tools, expanded, ctx, width_),
        Body::Handoff { scope, result, started, ms } => body = handoff_lines(scope, result.as_ref(), *started, *ms, expanded, ctx, width_),
        Body::Tests(run) => body = run.lines(expanded, theme, width_),
        Body::Outcome(result) => {
            let mut spans = vec![Span::styled(format!("{} ", theme.glyphs.arrow), theme.implementation)];
            spans.extend(outcome_line(result, theme));
            body.push(Line::from(spans));
        }
        Body::Notice { text, level } => {
            let (prefix, style) = match level {
                Level::Info => ("", theme.dim),
                Level::Warning => ("", theme.warning),
                Level::Error => (theme.glyphs.fail, theme.error),
                Level::Accent => ("", theme.accent),
            };
            let first = if prefix.is_empty() { vec![] } else { vec![Span::styled(format!("{prefix} "), style)] };
            let rest = if prefix.is_empty() { vec![] } else { vec![Span::raw("  ")] };
            for (index, paragraph) in text.trim().split('\n').enumerate() {
                body.extend(wrap(vec![Span::styled(paragraph.to_string(), style)], width_, if index == 0 { first.clone() } else { rest.clone() }, rest.clone()));
            }
        }
        Body::Summary(text) => {
            body.extend(wrap(vec![Span::styled(text.clone(), theme.faint)], width_, vec![], vec![]));
        }
        Body::Markdown(text) => body.extend(markdown::render(text, width_, theme)),
        Body::Lines(lines) => body.extend(text::rewrap(lines.clone(), width_, 2)),
    }
    let mut out = Vec::with_capacity(body.len() + 1);
    if entry.gap {
        out.push(Line::default());
    }
    if entry.implementer {
        let rule = Span::styled(format!("{} ", theme.glyphs.quote), theme.implementation.patch(theme.faint).fg(theme.implementation.fg.unwrap_or_default()).add_modifier(Modifier::DIM));
        out.extend(body.into_iter().map(|line| {
            let mut spans = vec![rule.clone()];
            spans.extend(line.spans);
            Line::from(spans)
        }));
    } else {
        out.extend(body);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::text::plain;
    use crate::tui::transcript::Transcript;

    #[test]
    fn a_tool_line_fits_and_keeps_its_facts() {
        let theme = Theme::plain();
        let tool = Tool {
            id: "1".into(),
            name: "run".into(),
            input: serde_json::json!({"command": "cargo test --workspace --all-features -- --nocapture something long"}),
            summary: String::new(),
            state: ToolState::Done,
            started: std::time::Instant::now(),
            elapsed_ms: Some(12_300),
            output: vec![],
            output_total: 0,
            content: String::new(),
            changes: vec![],
        };
        let line = tool_line(&tool, 0, 40, &theme);
        let text = plain(&line);
        assert!(width(&text) <= 40, "{text}");
        assert!(text.ends_with("12s"), "{text}");
        assert!(text.contains("Run cargo"), "{text}");
    }

    #[test]
    fn implementer_entries_have_a_rule() {
        let theme = Theme::plain();
        let mut t = Transcript::new();
        t.push(Body::Notice { text: "work".into(), level: Level::Info }, true);
        t.layout(&Context { theme: &theme, width: 30, appearance: Appearance::default() });
        assert!(plain(&t.lines(0)[0]).starts_with("│ "));
    }
}
