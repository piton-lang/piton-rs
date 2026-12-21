//! A preview of knowledge selection for a task, outside a session.
//!
//! piton: GuidancePreview
//!
//! It runs the selection and the assembly of the harness with the project
//! signals of the current directory. Without `assisted` it makes no model
//! call and changes nothing.

use std::path::Path;

use crate::guidance::{discipline_title, Form, Library, Role, Signals};

/// The options of a preview.
pub struct Options {
    pub role: Role,
    pub text: bool,
    pub assisted: bool,
}

/// The signals of a task for a role, as the harness builds them at the
/// boundary of that role.
pub fn signals(library: &Library, ctx: &crate::tools::ToolContext, role: Role, task: &str, window: u64) -> Signals {
    let mut signals = match role {
        Role::Author => Signals::of_message(role, ctx, library, "", task, None),
        // The task stands in for the resolved specification of a handoff.
        _ => Signals::of_work(role, ctx, library, "", task, &[], None),
    };
    signals.window = window;
    // piton: InstructionLibrary.budget
    // The preview uses the default working size, as a session does.
    if window > 0 {
        signals.working = crate::renewal::SHARE;
    }
    signals
}

/// The preview text.
pub fn run(root: &Path, task: &str, options: &Options) -> Result<String, String> {
    let config = crate::config::Config::load(root)?;
    let ctx = crate::setup::tool_context(root, &config);
    let library = ctx.library();
    let model = config.models.get(&config.model);
    let window = model.map(|m| m.context_window).unwrap_or(0);
    let mut signals = signals(&library, &ctx, options.role, task, window);
    signals.reserve = model.map(|m| m.max_output as u64).unwrap_or(0);
    // The system prompt of the role, as the request would hold it.
    let assembly = crate::prompt::assemble(&config, &ctx, &config.model.clone(), model.unwrap_or(&crate::config::ModelConfig::default()), options.role, None, None);
    // The notes that the system prompt already has are not selected again.
    signals.model = model.map(|m| m.id.clone()).unwrap_or_default();
    signals.present = crate::inspect::present(&library, &assembly.text(), &[]);
    signals.used = crate::usage::estimate_tokens(&assembly.text()) + crate::usage::estimate_tokens(task);
    let mut out = String::new();
    // piton: GuidancePreview.implementer
    if options.role != Role::Author {
        out.push_str("Synthetic: the text stands in for the specification of a handoff. A real handoff selects from the resolved declarations of its work.\n");
    }
    let tree = crate::tree::now(&ctx);
    if options.assisted {
        match assist(&config, &library, &tree, &signals, task, options.role) {
            Ok(found) => {
                out.push_str(&format!("{}\n\n", found.lines().join("\n")));
                signals.discovery = Some(found);
            }
            Err(error) => out.push_str(&format!("The discovery failed, deterministic selection follows: {error}\n\n")),
        }
    }
    let selection = library.select(&signals);
    // piton: GuidancePreview
    if !options.assisted {
        let mode = crate::selector::Mode::of(&library.settings);
        out.push_str(&match crate::selector::decide(mode, &signals, &selection) {
            Ok(why) => format!("Discovery: a session would ask for this task ({why}). This preview made no model call; --assisted makes it.\n"),
            Err(why) => format!("Discovery: none ({why})\n"),
        });
    }
    for name in &selection.unconfirmed {
        out.push_str(&format!("Not used: {name}; the task names other technologies\n"));
    }
    for (name, why) in &selection.withheld {
        out.push_str(&format!("Not used: {name}; {why}\n"));
    }
    out.push_str(&format!("Role: {}\nTask scale: {} · guidance budget ~{} · selected ~{} tokens (estimates)\n", options.role.as_str(), selection.tier.label(), selection.budget, selection.tokens));
    match selection.room {
        Some(room) => out.push_str(&format!("Context: window {} · request without guidance ~{} · room after reserves ~{}\n", signals.window, signals.used, room)),
        None => out.push_str("Context: the window of the model is unknown\n"),
    }
    out.push_str(&format!("Guidance revision {} · library {}\n", crate::guidance::revision(), library.fingerprint));
    if !selection.activated.is_empty() {
        out.push_str(&format!("Activated for this task, not tethered: {} (piton tether guidance:<name> makes one permanent)\n", selection.activated.join(", ")));
    }
    out.push_str(&format!("Rendered guidance: ~{} tokens, {} bytes{}\n", selection.tokens, selection.bytes, if selection.overflow > 0 { format!(", overflow ~{}", selection.overflow) } else { String::new() }));
    // piton: InstructionLibrary.inspection
    if !selection.objectives.is_empty() {
        out.push_str("\nObjectives\n");
        for o in &selection.objectives {
            out.push_str(&format!("  {:<13} {} (from {})\n", o.kind.as_str(), o.text, o.source));
        }
    }
    out.push('\n');
    out.push_str("Disciplines\n");
    if selection.disciplines.is_empty() {
        out.push_str("  none recognized\n");
    }
    for d in &selection.disciplines {
        let count = selection.selected.iter().filter(|s| s.discipline == d.name).count();
        let objective = if d.objective { "  objective" } else { "" };
        out.push_str(&format!("  {:<28} {:>2} entries  weight {:.2}  {}{objective} ({})\n", d.title, count, d.weight, d.strength.as_str(), d.reason));
    }
    out.push_str("\nSelected\n");
    for (title, names) in library.by_discipline(&selection) {
        out.push_str(&format!("  {title}\n"));
        for name in names {
            let s = selection.selected.iter().find(|s| s.name == name).unwrap();
            let form = if s.form == Form::Concise { " concise" } else { "" };
            let activated = if library.get(&s.name).is_some_and(|e| e.activated) { " activated" } else { "" };
            out.push_str(&format!("    {:<30} ~{:>5}{form}  [{}, {}{activated}] {}\n", s.name, s.tokens, s.priority.as_str(), s.via(), s.reason));
        }
    }
    if !selection.dropped.is_empty() {
        out.push_str("\nLeft out\n");
        for (name, why) in &selection.dropped {
            out.push_str(&format!("  {name}: {why}\n"));
        }
    }
    if !selection.available.is_empty() {
        out.push_str("\nAvailable, not selected\n");
        for (name, why) in selection.available.iter().take(12) {
            out.push_str(&format!("  {name}: {why}\n"));
        }
    }
    if !selection.catalogue.is_empty() {
        out.push_str(&format!("\nCatalogue: {}\n", selection.catalogue.join(", ")));
    }
    if !selection.unavailable.is_empty() {
        out.push_str("\nNot installed\n");
        for u in &selection.unavailable {
            out.push_str(&format!("  {} ({}): {} · {}\n", u.package, u.discipline, u.reason, u.command()));
        }
    }
    let _ = discipline_title;
    if options.text {
        out.push_str("\n--- The guidance text as the model gets it ---\n\n");
        out.push_str(&library.selected_text(&selection));
        out.push('\n');
        // piton: KnowledgeTree.delivery
        if let Some(items) = signals.discovery.as_ref().and_then(|d| crate::deliver::block(&ctx, &tree, d, &Default::default())) {
            out.push_str(&format!("\n{items}\n"));
        }
    }
    Ok(out)
}

/// The discovery of the preview, with the model that a session would use.
fn assist(config: &crate::config::Config, library: &Library, tree: &crate::tree::Tree, signals: &Signals, task: &str, role: Role) -> Result<crate::selector::Discovery, String> {
    let name = library.settings.selection_model.clone().unwrap_or_else(|| config.model.clone());
    let model = config.models.get(&name).cloned().ok_or_else(|| format!("the model {name} is not configured"))?;
    let provider = crate::agent::provider_for(config, &model)?;
    let settings = crate::inference::resolve(config, &model, &crate::profile::ReasoningChoice { enabled: Some(false), effort: Some("low".into()) });
    let call = crate::selector::Call { provider: provider.as_ref(), model: model.id.clone(), max_tokens: settings.max_tokens.clamp(256, 2048), params: settings.params, options: settings.options, cancel: piton_source::process::Cancel::new(), timeout: crate::selector::TIMEOUT };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let task = if role == Role::Author { crate::selector::Task::Message(task) } else { crate::selector::Task::Work(task) };
    let answer = runtime.block_on(crate::selector::discover(&call, library, tree, signals, task));
    let elapsed = answer.elapsed_ms;
    match answer.end {
        crate::selector::End::Found(mut found) => {
            let usages: Vec<crate::provider::Usage> = answer.steps.iter().filter_map(|s| s.usage.clone()).collect();
            let reported = usages.iter().all(|u| u.is_reported());
            found.why = "the preview asked".into();
            found.model = name;
            found.elapsed_ms = elapsed;
            found.input = reported.then(|| usages.iter().map(|u| u.total_input()).sum());
            found.output = reported.then(|| usages.iter().filter_map(|u| u.output).sum());
            found.cost = usages.iter().map(|u| crate::usage::cost(u, model.pricing.as_ref())).sum::<Option<f64>>().filter(|_| reported);
            Ok(found)
        }
        crate::selector::End::Fallback(why) => Err(why),
        crate::selector::End::Cancelled => Err("cancelled".into()),
    }
}

/// The status of the guidance: the executable, the embedded revision, the
/// effective library of the project and its cache.
// piton: GuidanceStatus
pub fn status(root: &Path) -> Result<String, String> {
    let config = crate::config::Config::load(root)?;
    let ctx = crate::setup::tool_context(root, &config);
    let library = ctx.library();
    let mut out = String::new();
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "unknown".into());
    out.push_str(&format!("Executable        {exe}\n"));
    out.push_str(&format!("Piton version     {}\n", crate::version()));
    out.push_str(&format!("Guidance revision {}\n", crate::guidance::revision()));
    out.push_str(&format!("Library           {} ({} entries, fingerprint {})\n", library.source, library.entries.len(), library.fingerprint));
    out.push_str(&format!("Cache             {} (named by fingerprint; an update needs no removal)\n", crate::guidance::cache_root().display()));
    if library.packages.is_empty() {
        out.push_str("Tethered          none\n");
    }
    let bundled = crate::guidance::bundled_packages();
    for (name, version, count) in &library.packages {
        let version = version.clone().unwrap_or_else(|| "no version".into());
        // A tethered copy of a bundled package that differs from the copy
        // of this binary wins over it, so the status says so.
        let stale = bundled.iter().find(|p| p.install_name() == *name).filter(|p| !version.ends_with(&p.fingerprint[..8.min(p.fingerprint.len())]));
        let note = match stale {
            Some(p) => format!("; differs from the bundled copy {}, piton tether --reinstall {} brings it", &p.fingerprint[..8.min(p.fingerprint.len())], name),
            None => String::new(),
        };
        out.push_str(&format!("Tethered          {name} {version} ({count} entries{note})\n"));
    }
    if library.activated.is_empty() {
        out.push_str(&format!("Activatable       none{}\n", if library.settings.activation { "" } else { " (guidance_activation is off)" }));
    } else {
        out.push_str(&format!("Activatable       {}\n", library.activated.join(", ")));
    }
    let mode = crate::selector::Mode::of(&library.settings);
    out.push_str(&format!("Selection         {}{}\n", mode.as_str(), library.settings.selection_model.as_ref().map(|m| format!(" with {m}")).unwrap_or_default()));
    for warning in &library.warnings {
        out.push_str(&format!("Warning           {warning}\n"));
    }
    Ok(out)
}
