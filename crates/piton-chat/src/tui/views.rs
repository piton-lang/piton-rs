//! The content of the pickers and viewers. Each function reads the state
//! of the agent and returns an overlay. The slash commands, the palette
//! and the keys use the same functions.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::overlay::{Entry, Extra, Overlay, Picker, Purpose, Viewer};
use super::theme::Theme;
use crate::agent::Agent;
use crate::usage::Ledger;

/// The commands of the palette and of `/`: name, arguments and help.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("/help", "", "keys and commands"),
    ("/model", "[name]", "choose the model"),
    ("/models", "", "add, find, edit and remove models"),
    ("/providers", "", "add providers, enter keys, test connections"),
    ("/web", "[mode|provider|endpoint|key|results|test|clear]", "web research: search provider, key, permissions, cache"),
    ("/judge", "[test|off|key remove]", "the decision model that checks your requests and imports"),
    ("/profile", "[name]", "choose the harness profile"),
    ("/reasoning", "[off|low|medium|high|xhigh|max|default]", "reasoning of the model"),
    ("/mode", "[read-only|ask|auto|full]", "access mode; Shift-Tab switches ask, auto and read-only"),
    ("/settings", "", "the settings, by category"),
    ("/usage", "", "tokens, cache, requests, time and cost"),
    ("/context", "", "what the context holds and how full it is"),
    ("/prompt", "[author|implementer|reviewer]", "the assembled system prompt of a role, by part"),
    ("/guidance", "[why <name>]", "the guidance library and the selection of each role; why tells why an entry is in a request or not"),
    ("/inspector", "[context|library]", "the Guidance view: what each request loaded and why (Alt-G)"),
    ("/brief", "[clear]", "the execution brief of this request"),
    ("/report", "", "end the work now: no more edits or commands, only the report"),
    ("/budget", "[dollars|off]", "the cost budget of the session; also during a turn"),
    ("/review", "[off|auto|always|explicit|adversarial|next [mode]]", "the independent review: mode, rounds and results"),
    ("/roles", "[author|implementer|reviewer <model>|default]", "the model of each role"),
    ("/tools", "", "the tool definitions that the model gets"),
    ("/request", "", "the last request, as the provider got it"),
    ("/permissions", "", "the permission policy and the grants"),
    ("/changes", "", "files changed in this session, and before it"),
    ("/diff", "", "git diff of the working tree"),
    ("/undo", "[edit]", "revert the last request that changed files, or with edit only its last edit"),
    ("/build", "[<note>|spec|done]", "send the specification to a coding agent, or compile it, or record the implementation as complete"),
    ("/test", "[list|write|failed|fix|results|stop|<name>]", "run the tests of the specification, list, add and edit them, or correct failures"),
    ("/compact", "", "compact the context now"),
    ("/renew", "", "renew the working context before the next request"),
    ("/continue", "", "ask the model to continue after a stop"),
    ("/outstanding", "[drop <name>]", "the implementation obligations that wait, and their attempts"),
    ("/spec", "[browse|changes|check|unused|format|<name>]", "the specification: browse it, its changes, errors and unused parts, format it, or one declaration"),
    ("/before-writing", "[auto|no-research|off]", "what happens with a request before the specification is written"),
    ("/spec-only", "[on|off]", "only write the specification; nothing is implemented"),
    ("/import", "[progress|pause|resume|cancel]", "bring an existing project into the specification"),
    ("/sessions", "", "resume, rename and delete sessions (Ctrl-R)"),
    ("/rename", "<title>", "give this session a title"),
    ("/new", "", "start a new session"),
    ("/clear", "", "clear the conversation of this session"),
    ("/reload", "", "read the configuration again and continue the session"),
    ("/config", "", "edit the user configuration in $EDITOR"),
    ("/status", "", "model, provider, session and last request"),
    ("/copy", "[code]", "copy the selection or the last answer, or its last code block"),
    ("/search", "[text]", "search the conversation (Ctrl-F)"),
    ("/mouse", "", "give the mouse to the terminal, or take it back"),
    ("/suspend", "", "give the shell back until fg"),
    ("/quit", "", "quit"),
];

/// The commands that only serve an implementation.
// piton: SpecificationOnlyMode.availability
pub const IMPLEMENTATION_COMMANDS: &[&str] = &["/spec-only", "/report", "/review", "/brief", "/outstanding"];

/// Whether a slash command is available in this version.
pub fn available(name: &str) -> bool {
    crate::workflow::IMPLEMENTATION || !IMPLEMENTATION_COMMANDS.contains(&name)
}

/// The slash commands that are available.
pub fn commands() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    COMMANDS.iter().filter(|(name, _, _)| available(name))
}

/// The keys of the interface by task. Each one works in the interface now.
// piton: Workstation.keys
pub const KEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "Function keys",
        &[
            ("F2", "these keys; F1 too"),
            ("F3, F4", "browse the specification; its changes since the last commit"),
            ("F5, Ctrl-F5", "build the specification; build the implementation"),
            ("F6", "spec writing on or off"),
            ("F7, Ctrl-F7, F8", "run the tests; add a test; the results"),
            ("F10", "the menu: arrows move, Enter runs, the marked letter runs an item, Esc closes"),
        ],
    ),
    (
        "Menus and views (Alt opens)",
        &[
            ("Alt-N, Alt-P, Alt-E, Alt-S", "the Session, Project, Edit and Spec menus"),
            ("Alt-I, Alt-T, Alt-O, Alt-H", "the Implementation, Test, Options and Help menus"),
            ("Alt-G, Alt-C", "Guidance: what the last request loaded, and why; the changes"),
            ("Alt-A, Alt-U", "the activity; the usage"),
            ("Alt-X", "all commands"),
            ("Tab in a view", "change the tab"),
        ],
    ),
    (
        "Actions (Ctrl does)",
        &[
            ("Ctrl-N, Ctrl-R", "a new session; resume a session"),
            ("Ctrl-Shift-I", "import a project"),
            ("Ctrl-comma", "settings"),
            ("Ctrl-Q", "quit"),
            ("Del in a list", "delete or remove the selected item; it asks first"),
            ("Ctrl-E in Resume", "rename the session"),
        ],
    ),
    (
        "Write and send",
        &[
            ("Enter", "send; while the agent works, it waits for the next step"),
            ("Shift-Enter, Ctrl-Enter", "new line; a backslash at the end too"),
            ("Up, Down", "move in the text, or browse earlier messages"),
            ("Up in an empty composer", "take back the last waiting message"),
            ("Tab", "complete a command, or a file or declaration after @"),
            ("Ctrl-Z, Ctrl-Y", "undo and redo"),
            ("Shift-arrows, Ctrl-A", "select; select all"),
            ("Ctrl-C, Ctrl-X, Ctrl-V", "copy, cut and paste"),
            ("Ctrl-Left, Ctrl-Right", "move by words"),
            ("Ctrl-Backspace, Ctrl-Del", "delete the word before or after"),
        ],
    ),
    (
        "Control the agent",
        &[
            ("Esc", "close the innermost menu, view or search; else interrupt the agent"),
            ("Ctrl-C", "without a selection: interrupt; else clear the composer; else quit on a second press"),
            ("Shift-Tab", "switch the access mode: ask, auto, read-only"),
            ("y, s, p", "in a question: allow once, for the session, always for this command"),
            ("a, f f", "in a question: switch to auto; press f twice for full access"),
            ("n, Esc", "in a question: deny"),
        ],
    ),
    (
        "Read the conversation",
        &[
            ("PageUp, PageDown", "scroll; Ctrl-Home and Ctrl-End go to the top and the bottom"),
            ("Ctrl-F", "search; Enter and Shift-Enter move between matches"),
            ("Ctrl-Up, Ctrl-Down", "select a message or a call: Enter expands, y copies, c copies code"),
            ("Ctrl-O", "expand or collapse all output, diffs and reasoning"),
            ("Ctrl-L", "draw the screen again"),
            ("Mouse", "the wheel scrolls, a click expands, a drag copies"),
        ],
    ),
];

fn heading(text: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(text.to_string(), theme.heading))
}

fn row(key: &str, value: impl Into<String>, theme: &Theme) -> Line<'static> {
    // A long key gets two spaces and then its value.
    if key.chars().count() > 27 {
        return Line::from(vec![Span::styled(format!("  {key}  "), theme.dim), Span::raw(value.into())]);
    }
    Line::from(vec![Span::styled(format!("  {key:<28}"), theme.dim), Span::raw(value.into())])
}

fn plain(text: impl Into<String>, style: Style) -> Line<'static> {
    Line::from(Span::styled(text.into(), style))
}

fn tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

pub fn palette() -> Overlay {
    let entries = commands()
        .map(|(name, args, help)| Entry {
            key: name.to_string(),
            label: if args.is_empty() { name.to_string() } else { format!("{name} {args}") },
            detail: help.to_string(),
            ..Entry::default()
        })
        .collect();
    let mut picker = Picker::new("Commands", Purpose::Palette, entries);
    picker.selected = 0;
    Overlay::Picker(picker)
}

/// The keyboard shortcuts, by task. The commands are in the palette.
pub fn help(theme: &Theme) -> Overlay {
    let mut lines = Vec::new();
    for (index, (task, keys)) in KEYS.iter().enumerate() {
        if index > 0 {
            lines.push(Line::default());
        }
        lines.push(heading(task, theme));
        for (key, help) in keys.iter() {
            lines.push(row(key, *help, theme));
        }
    }
    let mut details = vec![heading("Commands (Alt-X lists them too)", theme)];
    for (name, args, help) in commands() {
        details.push(row(&format!("{name} {args}"), *help, theme));
    }
    let mut viewer = Viewer::new("Keyboard shortcuts", lines);
    viewer.details = Some(details);
    Overlay::Viewer(viewer)
}

// piton: Workstation.views
/// The access modes as exclusive choices, each with what it permits.
pub fn modes(current: &str, commands: bool) -> Overlay {
    // The author of a specification has no command tool.
    let author = [
        ("read-only", "Read only", "reads and searches; changes nothing"),
        ("ask", "Ask", "changes the specification; to read outside the project asks"),
        ("auto", "Auto", "changes the specification; only a sensitive file asks"),
        ("full", "Full", "changes the specification; nothing asks"),
    ];
    let choices = if !commands { author } else { [
        ("read-only", "Read only", "reads and searches; no edits and no commands"),
        ("ask", "Ask", "edits files; each command and each other action asks unless you allowed it"),
        ("auto", "Auto", "edits and runs commands; only risky actions ask, with the reason"),
        ("full", "Full", "edits and runs every command without a question"),
    ] };
    let entries = choices
        .iter()
        .map(|(key, label, detail)| Entry { key: key.to_string(), label: label.to_string(), detail: detail.to_string(), current: *key == current, ..Entry::default() })
        .collect();
    let mut picker = Picker::new("Access mode", Purpose::AccessMode, entries);
    picker.search = false;
    picker.hint = format!("Enter applies it to this session.{}", if commands { " Commands are never sandboxed." } else { "" });
    Overlay::Picker(picker)
}

// piton: RequestBrief.choice
/// What happens with a request before the author works.
pub fn before_writing(current: crate::understand::Choice) -> Overlay {
    let entries = crate::understand::Choice::ALL.iter().map(|(choice, key, label, detail)| Entry { key: key.to_string(), label: label.to_string(), detail: detail.to_string(), current: *choice == current, ..Entry::default() }).collect();
    let mut picker = Picker::new("Before writing a specification", Purpose::BeforeWriting, entries);
    picker.search = false;
    picker.hint = "Your choice is kept for all projects.".into();
    Overlay::Picker(picker)
}

/// The model picker: models by provider, the recent ones first. Each one
/// shows the context window, the reasoning efforts and the price. It also
/// shows whether the credential is set.
pub fn models(agent: &Agent, recent: &[String]) -> Overlay {
    let config = &agent.config;
    let mut entries = Vec::new();
    // A compact row: the name, the context, the price and the availability.
    let describe = |name: &str, model: &crate::config::ModelConfig| {
        let mut detail = Vec::new();
        detail.push(if model.unknown.iter().any(|u| u == "context_window") { "context unknown".to_string() } else { format!("{} context", tokens(model.context_window)) });
        detail.push(match &model.pricing {
            Some(p) => format!("${}/${} per M", p.input, p.output),
            None => "price unknown".into(),
        });
        if model.id != name {
            detail.push(model.id.clone());
        }
        if !config.has_credential(&model.provider) {
            detail.insert(0, "○ no key".into());
        }
        Entry { key: name.to_string(), label: name.to_string(), detail: detail.join(" · "), group: String::new(), disabled: None, current: name == agent.model_name }
    };
    for name in recent.iter().filter(|n| config.models.contains_key(*n)).take(3) {
        let mut entry = describe(name, &config.models[name]);
        entry.group = "Recent".into();
        entries.push(entry);
    }
    let mut by_provider: Vec<(&String, &crate::config::ModelConfig)> = config.models.iter().collect();
    by_provider.sort_by(|a, b| a.1.provider.cmp(&b.1.provider).then(a.0.cmp(b.0)));
    for (name, model) in by_provider {
        let mut entry = describe(name, model);
        let kind = config.provider_kind(model).as_str();
        entry.group = if kind == model.provider { model.provider.clone() } else { format!("{} ({kind})", model.provider) };
        if recent.iter().take(3).any(|r| r == name) {
            entry.current = false;
        }
        entries.push(entry);
    }
    entries.push(Entry { key: "@add-model".into(), label: "+ More models".into(), detail: "add, find and edit models".into(), group: "More".into(), ..Entry::default() });
    let mut picker = Picker::new("Model", Purpose::Model, entries);
    picker.tabs = vec!["Models", "Providers"];
    picker.hint = "For this session; the conversation stays · ○ no key: Enter sets one up".into();
    Overlay::Picker(picker)
}

pub fn profiles(agent: &Agent) -> Overlay {
    let entries = crate::profile::all(&agent.config.user_profiles)
        .into_iter()
        .map(|(name, profile)| Entry {
            current: name == agent.config.harness.name,
            group: if agent.config.user_profiles.contains_key(&name) { "User profiles".into() } else { "Built in".into() },
            detail: profile.description.unwrap_or_default(),
            key: name.clone(),
            label: name,
            disabled: None,
        })
        .collect();
    let mut picker = Picker::new("Harness profile", Purpose::Profile, entries);
    picker.hint = "the session continues with the new profile".into();
    Overlay::Picker(picker)
}

pub fn reasoning(agent: &crate::live::Published) -> Overlay {
    let capability = &agent.model.reasoning;
    let current = &agent.settings;
    let mut entries = vec![Entry {
        key: "default".into(),
        label: "default".into(),
        detail: format!("the profile and model setting ({})", crate::inference::resolve(&agent.config, &agent.model, &Default::default()).label()),
        current: agent.reasoning == Default::default(),
        ..Entry::default()
    }];
    let off_disabled = match capability.can_disable {
        Some(false) => Some(format!("{} cannot turn it off", agent.model.id)),
        _ => None,
    };
    entries.push(Entry {
        key: "off".into(),
        label: "off".into(),
        detail: "no reasoning before the answer: fast and cheap".into(),
        disabled: off_disabled,
        current: agent.reasoning.enabled == Some(false),
        ..Entry::default()
    });
    let efforts: Vec<String> = if capability.efforts.is_empty() { vec!["low".into(), "medium".into(), "high".into()] } else { capability.efforts.clone() };
    for effort in efforts {
        let detail = match effort.as_str() {
            "low" => "short reasoning; for simple steps",
            "medium" => "balanced",
            "high" => "deeper reasoning; for most engineering work",
            "xhigh" => "more depth, more time and tokens",
            "max" => "the most depth; slow and costly",
            _ => "",
        };
        entries.push(Entry {
            current: agent.reasoning.effort.as_deref() == Some(effort.as_str()) && agent.reasoning.enabled != Some(false),
            key: effort.clone(),
            label: effort.clone(),
            detail: detail.into(),
            ..Entry::default()
        });
    }
    let mut picker = Picker::new(format!("Reasoning · {} · now {}", agent.model.id, current.label()), Purpose::Reasoning, entries);
    if !capability.is_known() {
        picker.hint = "the harness does not know this model's reasoning options".into();
    }
    Overlay::Picker(picker)
}

/// The session browser: this project first, then other projects.
pub fn sessions(root: &std::path::Path, current: Option<&str>) -> Overlay {
    let mine = crate::session::list(root);
    let root_text = root.display().to_string();
    let others: Vec<_> = crate::session::list_all().into_iter().filter(|s| s.root != root_text).collect();
    let mut entries = Vec::new();
    for (group, list) in [("This project", &mine), ("Other projects (resume with --force there)", &others)] {
        for s in list.iter().take(200) {
            let project = if group.starts_with("Other") {
                format!("{} · ", std::path::Path::new(&s.root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            } else {
                String::new()
            };
            let profile = s.profile.as_deref().map(|p| format!(" · {p}")).unwrap_or_default();
            entries.push(Entry {
                key: s.path.display().to_string(),
                label: s.label().chars().take(60).collect(),
                detail: format!("{project}{} · {} · {} messages{profile}", s.created[..16.min(s.created.len())].replace('T', " "), s.model, s.messages),
                group: group.into(),
                disabled: if group.starts_with("Other") { Some("another project".into()) } else { None },
                current: current.is_some_and(|c| s.id == c),
            });
        }
    }
    let mut picker = Picker::new("Sessions", Purpose::Sessions, entries);
    picker.extras = vec![Extra { key: 'r', name: "rename" }, Extra { key: 'd', name: "delete" }];
    picker.hint = "Enter resumes".into();
    Overlay::Picker(picker)
}

/// The usage view.
// piton: Workstation.views
pub fn usage(agent: &crate::live::Published, ledger: &Ledger, turn_start: usize, theme: &Theme) -> Overlay {
    let all = ledger.totals();
    // The summary leads: the cost, the tokens, the cache and the context.
    let mut summary = vec![heading("This session", theme)];
    let cost = if all.requests == 0 {
        "$0.00 · no request yet".to_string()
    } else if all.unknown_cost == all.requests {
        format!("unknown · {} has no price", agent.model_name)
    } else {
        all.cost_text()
    };
    summary.push(row("cost", cost, theme));
    let estimated = if all.estimated > 0 { " (some estimated)" } else { "" };
    summary.push(row("input", format!("{} tokens{estimated}", tokens(all.input + all.cache_read)), theme));
    summary.push(row("output", format!("{} tokens{estimated}", tokens(all.output)), theme));
    summary.push(row(
        "cache read",
        match all.cache_ratio() {
            Some(ratio) => format!("{} tokens · {:.0}% of the input", tokens(all.cache_read), ratio * 100.0),
            None => "not reported".into(),
        },
        theme,
    ));
    let estimate = agent.estimate();
    let window = agent.model.context_window;
    summary.push(row("context", format!("~{} of {} tokens · {:.0}% (estimate)", tokens(estimate), tokens(window), estimate as f64 * 100.0 / window.max(1) as f64), theme));
    summary.push(row("requests", format!("{}{}", all.requests, if all.failed + all.cancelled > 0 { format!(" ({} failed, {} cancelled)", all.failed, all.cancelled) } else { String::new() }), theme));
    let mut lines = Vec::new();
    let turn = Ledger { records: ledger.records.get(turn_start..).unwrap_or(&[]).to_vec() }.totals();
    for (title, totals) in [("Last turn", &turn), ("Session", &all)] {
        lines.push(heading(title, theme));
        lines.push(row("requests", format!("{} ({} cancelled, {} failed)", totals.requests, totals.cancelled, totals.failed), theme));
        lines.push(row("input (not cached)", tokens(totals.input), theme));
        lines.push(row("cache read · write", format!("{} · {}", tokens(totals.cache_read), tokens(totals.cache_write)), theme));
        if let Some(ratio) = totals.cache_ratio() {
            lines.push(row("input from the cache", format!("{:.0}% (as the provider reported)", ratio * 100.0), theme));
        } else {
            lines.push(row("input from the cache", "not reported", theme));
        }
        lines.push(row("output", format!("{}{}", tokens(totals.output), if totals.reasoning > 0 { format!(" (reasoning {})", tokens(totals.reasoning)) } else { String::new() }), theme));
        lines.push(row("model time", format!("{:.1} s", totals.elapsed_ms as f64 / 1000.0), theme));
        lines.push(row("cost", totals.cost_text(), theme));
        if totals.estimated > 0 {
            lines.push(row("estimated", format!("{} request(s) without provider counts; their tokens are estimates", totals.estimated), theme));
        }
        lines.push(Line::default());
    }
    let (results, tool_ms) = agent.results;
    lines.push(heading("Tools", theme));
    lines.push(row("tool results", format!("{results} · {:.1} s of tool time", tool_ms as f64 / 1000.0), theme));
    if let Some(web) = agent.web.clone() {
        lines.push(row("web research", web.trim_start_matches("web: ").to_string(), theme));
    }
    lines.push(Line::default());
    lines.push(heading("By model", theme));
    let mut by_model: std::collections::BTreeMap<String, Ledger> = Default::default();
    for record in &ledger.records {
        by_model.entry(record.model.clone()).or_default().push(record.clone());
    }
    for (model, ledger) in by_model {
        let t = ledger.totals();
        lines.push(row(&model, format!("{} requests · in {} · cached {} · out {} · {}", t.requests, tokens(t.input), tokens(t.cache_read), tokens(t.output), t.cost_text()), theme));
    }
    // piton: Chat.usage
    let roles = ledger.by_role();
    if !roles.is_empty() {
        lines.push(Line::default());
        lines.push(heading("By role", theme));
        for (role, t) in roles {
            let cached = match t.cache_ratio() {
                Some(ratio) => format!("{} ({:.0}%)", tokens(t.cache_read), ratio * 100.0),
                None => "not reported".into(),
            };
            lines.push(row(&role, format!("{} requests · in {} · cached {cached} · out {} · {:.1} s · {}", t.requests, tokens(t.input), tokens(t.output), t.elapsed_ms as f64 / 1000.0, t.cost_text()), theme));
        }
    }
    lines.push(Line::default());
    lines.push(heading("Price", theme));
    match &agent.model.pricing {
        Some(p) => lines.push(row(
            &agent.model_name,
            format!(
                "${} in · ${} out · ${} cache read per M ({})",
                p.input,
                p.output,
                p.cache_read.map(|v| v.to_string()).unwrap_or_else(|| "input price".into()),
                agent.model.pricing_source.clone().unwrap_or_else(|| "user configuration".into())
            ),
            theme,
        )),
        None => lines.push(row(&agent.model_name, "unknown: the cost shows as unknown, never as free", theme)),
    }
    match agent.config.limits.max_cost {
        Some(budget) => lines.push(row("budget", format!("${budget:.2} · /budget changes it, also during a turn"), theme)),
        None => lines.push(row("budget", "none · /budget <dollars> sets one, also during a turn", theme)),
    }
    let last = &agent.last;
    if last.stop.is_some() {
        lines.push(Line::default());
        lines.push(heading("Last request", theme));
        lines.push(row("time", format!("{} ms, first event after {} ms", last.elapsed_ms, last.first_event_ms.map(|m| m.to_string()).unwrap_or_else(|| "?".into())), theme));
        lines.push(row("served by", last.model.clone().unwrap_or_else(|| "?".into()), theme));
        lines.push(row("request id", last.request_id.clone().unwrap_or_else(|| "?".into()), theme));
    }
    let mut viewer = Viewer::new("Usage", summary);
    viewer.details = Some(lines);
    Overlay::Viewer(viewer)
}

pub fn context(agent: &Agent, theme: &Theme) -> Overlay {
    let mut lines = Vec::new();
    let estimate = agent.estimate();
    let window = agent.model.context_window;
    let threshold = agent.threshold();
    lines.push(heading("Size", theme));
    lines.push(row("estimate", format!("~{} of {} ({:.1}%)", tokens(estimate), tokens(window), estimate as f64 * 100.0 / window.max(1) as f64), theme));
    lines.push(row("compaction at", format!("~{} ({:.0}% of what the model holds{})", tokens(threshold), agent.config.limits.compact_at * 100.0, if agent.config.limits.compact_tokens > 0 { format!(", at most {}", tokens(agent.config.limits.compact_tokens)) } else { String::new() }), theme));
    lines.push(row(
        "basis",
        if agent.conversation.is_reported() { "the last input count that the provider reported, plus 4 bytes a token after it" } else { "4 bytes a token (no count reported yet)" },
        theme,
    ));
    // piton: ContextInspector.commands
    // The measured breakdown of the last request, as the inspector shows it.
    if let Some(view) = agent.inspector.lock().ok().and_then(|i| i.current_view().cloned()) {
        let t = &view.tokens;
        lines.push(Line::default());
        lines.push(heading(&format!("Last request of the {} (request {}, measured, Alt-G for the detail)", view.role, view.request), theme));
        lines.push(row("instructions", format!("~{} (core ~{}, role ~{}, selected ~{}, retrieved ~{})", tokens(t.instructions), tokens(t.core), tokens(t.role), tokens(t.selected), tokens(t.retrieved)), theme));
        lines.push(row("specification", format!("~{}", tokens(t.specification)), theme));
        lines.push(row("conversation", format!("~{} (tool definitions ~{})", tokens(t.conversation), tokens(t.tools)), theme));
        lines.push(row("total", format!("~{} estimated · {} reported", tokens(t.total), t.provider_input.map(tokens).unwrap_or_else(|| "not yet".into())), theme));
        lines.push(row("not loaded", format!("{} library entries, ~{}", t.available_count, tokens(t.available)), theme));
    }
    // piton: ContextRenewal.interface
    // The working context: role, objective, budgets, required reasoning,
    // memory, cached input and the renewals.
    let budget = agent.budget();
    let conversation = &agent.conversation;
    lines.push(Line::default());
    lines.push(heading("Working context", theme));
    lines.push(row("role", agent.current_role().as_str().to_string(), theme));
    if agent.workflow.implementing() {
        lines.push(row("objective", agent.current_objective().unwrap_or_else(|| "not known yet".into()), theme));
    }
    lines.push(row(
        "budgets",
        format!("working ~{} · compaction at ~{} · hard limit ~{} · window {}", tokens(budget.working), tokens(budget.threshold), tokens(budget.hard), tokens(window)),
        theme,
    ));
    lines.push(row(
        "reasoning",
        format!("~{} in the history, ~{} that the provider needs back unchanged", tokens(conversation.reasoning_tokens()), tokens(conversation.required_reasoning(agent.history_rules()))),
        theme,
    ));
    let role = agent.current_role();
    let notes = agent.memory.of(role.as_str()).count();
    lines.push(row("memory", format!("{notes} notes of the {} · {} requests · {} outcomes", role.as_str(), agent.memory.requests.len(), agent.memory.outcomes.len()), theme));
    let usage = &agent.last.usage;
    if usage.is_reported() {
        let cached = usage.cache_read.unwrap_or(0);
        lines.push(row("last input", format!("{} cached · {} uncached · {} written to the cache", tokens(cached), tokens(usage.input.unwrap_or(0)), tokens(usage.cache_write.unwrap_or(0))), theme));
    }
    lines.push(row("renewals", format!("{} in this conversation", conversation.renewals.len()), theme));
    for report in conversation.renewals.iter().rev().take(5) {
        lines.push(plain(
            format!(
                "    {} · {} → {} · {} · memory ~{} · specification ~{} · {} bytes · {} rereads",
                report.role,
                tokens(report.before_tokens),
                tokens(report.after_tokens),
                report.trigger.describe(),
                tokens(report.memory_tokens),
                tokens(report.specification_tokens),
                report.request_bytes,
                report.rereads
            ),
            theme.dim,
        ));
    }
    lines.push(Line::default());
    lines.push(heading("System prompt", theme));
    for part in crate::prompt::parts(&agent.config, &agent.ctx, &agent.model_name, &agent.model) {
        lines.push(row(&part.name.chars().take(26).collect::<String>(), format!("~{} tokens · {}", crate::usage::estimate_tokens(&part.text), part.source), theme));
    }
    let specs = agent.tool_specs();
    let tool_bytes: usize = specs.iter().map(|t| t.description.len() + t.schema.to_string().len()).sum();
    lines.push(row("tool definitions", format!("{} tools · ~{} tokens", specs.len(), tool_bytes / 4), theme));
    lines.push(Line::default());
    let stubbed = conversation.results.values().filter(|r| r.stubbed).count();
    let superseded = conversation.results.values().filter(|r| r.superseded_by.is_some()).count();
    lines.push(heading("Conversation", theme));
    lines.push(row("messages", conversation.messages.len().to_string(), theme));
    lines.push(row("tool results", format!("{} ({superseded} superseded, {stubbed} stubbed)", conversation.results.len()), theme));
    lines.push(row("superseded, not stubbed", format!("~{} tokens", tokens(conversation.superseded_tokens())), theme));
    lines.push(row("compactions", conversation.compactions.len().to_string(), theme));
    for report in conversation.compactions.iter().rev().take(5) {
        lines.push(plain(format!("    {}", report.describe()), theme.dim));
    }
    // piton: ContextInspector.tokens
    // The local estimate of the history, and its largest parts.
    lines.push(row("local estimate", format!("~{} (text of the request, 4 bytes a token)", tokens(conversation.local_estimate(agent.fixed_tokens()))), theme));
    lines.push(heading("Largest parts of the conversation", theme));
    for (label, size) in conversation.largest(8) {
        lines.push(row(&label.chars().take(26).collect::<String>(), format!("~{} tokens", tokens(size)), theme));
    }
    if !conversation.changed_files.is_empty() {
        lines.push(row("files changed", conversation.changed_files.join(", "), theme));
    }
    let notes = agent.pending_notes();
    if !notes.is_empty() {
        lines.push(Line::default());
        lines.push(heading("Notes for the next message", theme));
        for note in notes {
            lines.push(plain(format!("  {note}"), theme.dim));
        }
    }
    lines.push(Line::default());
    lines.push(heading("Instruction files", theme));
    if agent.ctx.instructions.root.is_empty() && agent.ctx.instructions.scoped.is_empty() {
        lines.push(plain("  none (AGENTS.md, CLAUDE.md or .piton/chat.md)", theme.dim));
    }
    for file in &agent.ctx.instructions.root {
        lines.push(row(&file.path, format!("in the prompt{}", if file.same_as.is_empty() { String::new() } else { format!("; same text as {}", file.same_as.join(", ")) }), theme));
    }
    for file in &agent.ctx.instructions.scoped {
        lines.push(row(&file.path, format!("for {}/; sent with the first result there", file.scope), theme));
    }
    Overlay::Viewer(Viewer::new("Context", lines))
}

pub fn prompt(agent: &Agent, role: &str, theme: &Theme) -> Overlay {
    let mut lines = Vec::new();
    let harness = &agent.config.harness;
    let role = if role.is_empty() { agent.current_role().as_str() } else { role };
    let parts = match agent.assemblies.get(role) {
        Some(assembly) => assembly.parts.clone(),
        None => crate::prompt::parts(&agent.config, &agent.ctx, &agent.model_name, &agent.model),
    };
    let text = crate::prompt::join(&parts);
    let shown = if agent.assemblies.contains_key(role) { role } else { "author" };
    lines.push(plain(
        format!("Prompt of the {shown} · profile {} ({}) · ~{} tokens · fingerprint {}", harness.name, harness.chain.join(" → "), crate::usage::estimate_tokens(&text), piton_source::revision(text.as_bytes())),
        theme.dim,
    ));
    if !agent.assemblies.contains_key("reviewer") {
        lines.push(plain("The reviewer prompt is assembled at the first review.", theme.dim));
    }
    lines.push(Line::default());
    for part in parts {
        lines.push(Line::from(vec![Span::styled(format!("▍{}", part.name), theme.heading), Span::styled(format!("  {}", part.source), theme.dim)]));
        for line in part.text.lines() {
            lines.push(Line::from(format!("  {line}")));
        }
        lines.push(Line::default());
    }
    let mut viewer = Viewer::new("System prompt", lines);
    viewer.file = harness.base.as_ref().and_then(|b| b.source.strip_prefix("file ")).map(std::path::PathBuf::from);
    Overlay::Viewer(viewer)
}

// piton: InstructionLibrary.inspection
pub fn guidance(agent: &Agent, theme: &Theme) -> Overlay {
    let library_now = agent.ctx.library();
    let library = &*library_now;
    let mut lines = vec![heading("Library", theme)];
    lines.push(row("source", library.source.clone(), theme));
    lines.push(row("location", library.dir.display().to_string(), theme));
    lines.push(row("fingerprint", library.fingerprint.clone(), theme));
    // piton: GuidanceStatus
    lines.push(row("revision", format!("{} (embedded guidance of this executable)", crate::guidance::revision()), theme));
    if !library.activated.is_empty() {
        lines.push(row("activatable", format!("{} (bundled, not tethered; piton tether guidance:<name> makes one permanent)", library.activated.join(", ")), theme));
    }
    lines.push(row("selection", crate::selector::Mode::of(&library.settings).as_str().to_string(), theme));
    // piton: ContextInspector.discovery
    for (index, line) in agent.inspector.lock().unwrap().discovery.iter().enumerate() {
        lines.push(row(if index == 0 { "discovery" } else { "" }, line.trim_start().to_string(), theme));
    }
    lines.push(row("entries", library.entries.len().to_string(), theme));
    if !library.overlay.is_empty() {
        lines.push(row("user files", library.overlay.join(", "), theme));
    }
    // The sources in order: built in, the packages, the project.
    let count = |origin: &str| library.entries.iter().filter(|e| e.origin == origin).count();
    lines.push(row("built in", format!("{} entries", count(crate::guidance::BUILT_IN)), theme));
    for (name, version, entries) in &library.packages {
        lines.push(row(name, format!("{entries} entries · {}", version.clone().unwrap_or_else(|| "no version".into())), theme));
    }
    if count(crate::guidance::PROJECT) > 0 {
        lines.push(row("project", format!("{} entries", count(crate::guidance::PROJECT)), theme));
    }
    for (name, why) in &library.recommended {
        lines.push(plain(format!("  recommended: {name} ({why}); install it with piton tether guidance:{}", name.trim_start_matches("guidance-")), theme.dim));
    }
    for warning in &library.warnings {
        lines.push(plain(format!("  warning: {warning}"), theme.dim));
    }
    let settings = &library.settings;
    lines.push(row(
        "profile",
        format!(
            "include [{}] · exclude [{}] · budget {}",
            settings.include.join(", "),
            settings.exclude.join(", "),
            settings.budget.unwrap_or(crate::guidance::SELECTED_TOKENS)
        ),
        theme,
    ));
    lines.push(Line::default());
    for role in [crate::guidance::Role::Author, crate::guidance::Role::Implementer, crate::guidance::Role::Reviewer] {
        lines.push(heading(&format!("{} core", role.as_str()), theme));
        for part in ["base", "harness", "piton", "role"] {
            for entry in library.core(role, part) {
                lines.push(row(&entry.name, format!("{part} · ~{} tokens", entry.tokens), theme));
            }
        }
        match agent.assemblies.get(role.as_str()) {
            Some(assembly) => {
                lines.push(plain(format!("  selected for the last {} prompt (~{} tokens):", role.as_str(), assembly.selection.tokens), theme.dim));
                if assembly.selection.selected.is_empty() {
                    lines.push(plain("    none", theme.dim));
                }
                for selected in &assembly.selection.selected {
                    lines.push(row(&format!("  {}", selected.name), format!("{} · ~{} tokens", selected.reason, selected.tokens), theme));
                }
                for (name, why) in &assembly.selection.dropped {
                    lines.push(row(&format!("  {name}"), format!("not selected: {why}"), theme));
                }
                if !assembly.selection.catalogue.is_empty() {
                    lines.push(plain(format!("  on demand: {}", assembly.selection.catalogue.join(", ")), theme.dim));
                }
            }
            None => lines.push(plain("  not assembled yet in this session", theme.dim)),
        }
        lines.push(Line::default());
    }
    lines.push(heading("Retrieved in this session", theme));
    let retrieved = agent.ctx.retrieved.lock().unwrap().clone();
    if retrieved.is_empty() {
        lines.push(plain("  none", theme.dim));
    }
    for name in retrieved {
        lines.push(plain(format!("  {name}"), theme.dim));
    }
    Overlay::Viewer(Viewer::new("Guidance", lines))
}

/// The review mode, the rounds and the reviews of this request.
// piton: IndependentReview
pub fn review(agent: &crate::live::Published, theme: &Theme) -> Overlay {
    let (mode, source) = agent.review_mode();
    let mut lines = vec![heading("Review", theme)];
    lines.push(row("mode", format!("{} (from {source})", mode.as_str()), theme));
    lines.push(row("rounds", format!("{} (review.rounds)", agent.review_rounds()), theme));
    let (name, model) = agent.reviewer.clone();
    lines.push(row("reviewer model", format!("{name} ({})", model.id), theme));
    lines.push(Line::default());
    for (handoff, outcome) in &agent.outcomes {
        lines.push(heading(&format!("{} · {}", handoff.summary, outcome.status.label()), theme));
        if outcome.reviews.is_empty() {
            lines.push(plain("  no review", theme.dim));
        }
        for round in &outcome.reviews {
            lines.push(row(&format!("round {}", round.number), format!("{:?} · {} · {}", round.verdict, round.reason, round.summary), theme));
            for finding in &round.findings {
                lines.push(plain(format!("    {}", finding.text().replace('\n', " ")), theme.dim));
            }
        }
        for finding in &outcome.unresolved {
            lines.push(plain(format!("  unresolved: {}", finding.text().replace('\n', " ")), theme.dim));
        }
    }
    Overlay::Viewer(Viewer::new("Review", lines))
}

pub fn tools(agent: &Agent, theme: &Theme) -> Overlay {
    let mut lines = Vec::new();
    let wording = if agent.config.harness.reference_tools { "reference" } else { "current" };
    lines.push(plain(format!("Wording: {wording}; overrides of profile {}: {} tools, {} parameters", agent.config.harness.name, agent.config.harness.tool_descriptions.len(), agent.config.harness.parameter_descriptions.len()), theme.dim));
    for spec in agent.tool_specs() {
        let read_only = agent.registry.get(&spec.name).is_some_and(|t| t.read_only());
        lines.push(Line::default());
        lines.push(Line::from(vec![Span::styled(spec.name.clone(), theme.heading), Span::styled(if read_only { "  read-only, runs in parallel" } else { "  changes state" }, theme.dim)]));
        lines.push(Line::from(format!("  {}", spec.description)));
        if let Some(properties) = spec.schema.get("properties").and_then(|p| p.as_object()) {
            let required: Vec<&str> = spec.schema.get("required").and_then(|r| r.as_array()).map(|r| r.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
            for (name, property) in properties {
                let kind = property.get("type").and_then(|t| t.as_str()).unwrap_or("");
                let description = property.get("description").and_then(|d| d.as_str()).unwrap_or("");
                let mark = if required.contains(&name.as_str()) { "*" } else { " " };
                lines.push(plain(format!("   {mark}{name} ({kind}) {description}"), theme.dim));
            }
        }
    }
    Overlay::Viewer(Viewer::new("Tools", lines))
}

pub fn request(agent: &Agent) -> Overlay {
    let Some(request) = &agent.last_request else {
        return Overlay::Viewer(Viewer::new("Last request", vec![Line::from("No request yet in this session.")]));
    };
    let body = crate::provider::serialize(agent.provider.protocol(), request);
    let text = crate::secrets::redact(&serde_json::to_string_pretty(&body).unwrap_or_default(), &agent.ctx.secret_values);
    let lines = text.lines().map(|l| Line::from(l.to_string())).collect();
    Overlay::Viewer(Viewer::new(format!("Last request · {} protocol · credentials are in headers, not shown", agent.provider.protocol()), lines))
}

pub fn permissions(agent: &crate::live::Published, theme: &Theme) -> Overlay {
    let mut lines: Vec<Line> = agent.policy.lines().map(|l| Line::from(l.to_string())).collect();
    lines.push(Line::default());
    lines.push(plain("Change them in /settings (Permissions), or answer [p] to a question to save a command rule.", theme.dim));
    if !agent.config.deny_read.is_empty() {
        lines.push(plain(format!("deny_read: {}", agent.config.deny_read.join(", ")), theme.dim));
    }
    Overlay::Viewer(Viewer::new("Permissions", lines))
}

/// The changes view. It shows the files of this session, and the changes
/// in the work tree from before the session.
pub fn changes(agent: &Agent, edits: &[(String, String, usize, usize)], before: &[String], theme: &Theme) -> Overlay {
    let mut lines = vec![heading("Changed in this session", theme)];
    if edits.is_empty() {
        lines.push(plain("  none", theme.dim));
    }
    // A Piton project shows the specification apart from the code.
    type Edit = (String, String, usize, usize);
    let groups: Vec<(&str, Vec<&Edit>)> = if agent.spec_first() {
        vec![
            ("Specification", edits.iter().filter(|e| crate::workflow::is_specification(&e.1)).collect()),
            ("Implementation", edits.iter().filter(|e| !crate::workflow::is_specification(&e.1)).collect()),
        ]
    } else {
        vec![("", edits.iter().collect())]
    };
    for (name, group) in groups {
        if group.is_empty() {
            continue;
        }
        if !name.is_empty() {
            lines.push(plain(format!(" {name}"), theme.dim.add_modifier(ratatui::style::Modifier::BOLD)));
        }
        for (state, path, added, removed) in group {
            lines.push(Line::from(vec![
                Span::styled(format!("  {state:<18} "), theme.dim),
                Span::raw(path.clone()),
                Span::styled(format!("  +{added}"), theme.added),
                Span::styled(format!(" -{removed}"), theme.removed),
            ]));
        }
    }
    lines.push(Line::default());
    lines.push(heading("In the working tree before this session (yours; the agent did not make them)", theme));
    if before.is_empty() {
        lines.push(plain("  none, or not a git repository", theme.dim));
    }
    let session: Vec<&String> = agent.conversation.changed_files.iter().collect();
    for line in before {
        let path = line.get(3..).unwrap_or(line);
        let also = if session.iter().any(|p| *p == path) { "  (also changed in this session)" } else { "" };
        lines.push(Line::from(vec![Span::raw(format!("  {line}")), Span::styled(also, theme.warning)]));
    }
    lines.push(Line::default());
    let spec = if agent.spec_first() { " /spec diff shows the structural changes of the specification." } else { "" };
    lines.push(plain(format!("/undo reverts the last edit of this session if its files did not change since. /diff shows the git diff.{spec}"), theme.dim));
    Overlay::Viewer(Viewer::new("Changes", lines))
}

/// A viewer of Markdown text.
pub fn markdown(title: &str, text: &str, theme: &Theme) -> Overlay {
    Overlay::Viewer(Viewer::new(title, super::markdown::render(text, 100, theme)))
}
