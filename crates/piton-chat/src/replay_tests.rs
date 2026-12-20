//! A replay of a real execution through the progress monitor, offline.
//!
//! The fixture `testdata/piton-monitor-replay-v2.json` holds the sanitized
//! observations of a real pathological session: opaque keys, results, line
//! IDs and crate candidates, but no command and no source text. The adapter
//! turns each observation into a monitor call and gives it to the real
//! decision logic. It runs no command and makes no model request.
//!
//! After the first intervention, the decisions on a fixed trace are
//! counterfactual: a real model would have answered the note.
//!
//! piton: ProgressAwareness

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{json, Value};

use crate::monitor::{Call, Monitor, Pattern, Step};

const FIXTURE: &str = include_str!("testdata/piton-monitor-replay-v2.json");

/// One decision of the monitor in a replay.
#[derive(Debug, Clone)]
pub(crate) struct Decision {
    pub r: u64,
    pub pattern: Pattern,
    pub step: Step,
    pub detail: String,
}

/// The result of one replay stream.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub decisions: Vec<Decision>,
    pub stopped_at: Option<u64>,
    /// Registry calls with substantial lines, and those that the monitor
    /// judged as finding little new.
    pub registry: usize,
    pub judged_little: usize,
    /// Registry calls after a renewal whose lines were mostly shown in an
    /// earlier epoch, and those of them that the monitor judged as finding
    /// little new.
    pub across_renewal: usize,
    pub across_renewal_judged: usize,
}

impl Outcome {
    fn first(&self, test: impl Fn(&Decision) -> bool) -> Option<&Decision> {
        self.decisions.iter().find(|d| test(d))
    }
}

fn events() -> Vec<Value> {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    fixture["events"].as_array().unwrap().clone()
}

/// The paired control of the fixture: each line ID x of a registry call
/// becomes 100000 times r plus x in both line arrays, and each nonempty
/// registry result becomes unique. Everything else stays.
fn control(events: &[Value]) -> Vec<Value> {
    events
        .iter()
        .map(|event| {
            let mut event = event.clone();
            let r = event["r"].as_u64().unwrap();
            let mut nonempty = false;
            for field in ["registry_lines", "all_line_ids"] {
                if let Some(lines) = event.get(field).and_then(Value::as_array).cloned() {
                    nonempty |= !lines.is_empty();
                    event[field] = json!(lines.iter().filter_map(Value::as_u64).map(|x| 100_000 * r + x).collect::<Vec<_>>());
                }
            }
            if nonempty {
                event["result"] = json!(1_000_000_000 + r);
            }
            event
        })
        .collect()
}

/// A number written with letters only. The monitor ignores the location
/// prefix of a line, and a number could look like one.
fn letters(mut n: u64) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'a' + (n % 26) as u8) as char);
        n /= 26;
        if n == 0 {
            return out;
        }
    }
}

/// The text of a result from its opaque IDs: a short line for the result
/// ID, a long line for each substantial line ID, a short line for each
/// other line ID and a signature for each signature ID. A build outcome
/// adds its diagnostic.
fn result_text(event: &Value) -> String {
    let ids = |field: &str| event.get(field).and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_u64).collect::<Vec<_>>()).unwrap_or_default();
    let long = ids("registry_lines");
    let mut text = format!("result {}\n", letters(event["result"].as_u64().unwrap()));
    for id in ids("all_line_ids") {
        if long.contains(&id) {
            let _ = writeln!(text, "{:-<60}", format!("registry source line {} ", letters(id)));
        } else {
            let _ = writeln!(text, "x {}", letters(id));
        }
    }
    for id in long.iter().filter(|id| !ids("all_line_ids").contains(id)) {
        let _ = writeln!(text, "{:-<60}", format!("registry source line {} ", letters(*id)));
    }
    for id in ids("signatures") {
        let _ = writeln!(text, "pub fn api_{}(value: u32) -> u32", letters(id));
    }
    match event.get("cargo").and_then(Value::as_str) {
        Some("missing_module_E0583") => text.push_str("error[E0583]: file not found for module\n"),
        Some("application_compile_failed") => text.push_str("error: could not compile the application\n"),
        _ => {}
    }
    text
}

/// The command of a call: its key, and for a registry call the path of its
/// first crate candidate, so that the monitor parses the package itself.
fn command(event: &Value) -> String {
    let key = event["key"].as_u64().unwrap();
    if event.get("registry_lines").is_none() {
        return format!("command {}", letters(key));
    }
    let candidate = event.get("crate_candidates").and_then(Value::as_array).and_then(|c| c.first()).and_then(Value::as_str);
    let hint = event.get("crate_hints").and_then(Value::as_array).and_then(|c| c.first()).and_then(Value::as_str).unwrap_or("*");
    match candidate {
        Some(name) => format!("grep -rn {} ~/.cargo/registry/src/index.crates.io-0/{name}-{hint}/src", letters(key)),
        None => format!("grep -rn {} ~/.cargo/registry/src", letters(key)),
    }
}

/// Feeds a stream of observations to the monitor. A change of epoch is a
/// renewal: the monitor gets the files that the earlier epoch read. With
/// `observe`, the replay goes on after a stop.
pub(crate) fn replay(events: &[Value], limit: usize, observe: bool) -> Outcome {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("piton-chat-replay-{}-{run}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut monitor = Monitor::default();
    let mut outcome = Outcome::default();
    let mut epoch = 0;
    let mut read = std::collections::BTreeSet::new();
    let mut first_epoch: BTreeMap<u64, u64> = BTreeMap::new();
    let mut last_sec = 0;
    for event in events {
        let r = event["r"].as_u64().unwrap();
        let tool = event["tool"].as_str().unwrap();
        if event["epoch"].as_u64().unwrap() != epoch {
            epoch = event["epoch"].as_u64().unwrap();
            monitor.renewed(std::mem::take(&mut read));
        }
        let path = event.get("paths").and_then(Value::as_array).and_then(|p| p.first()).map(|p| format!("src/file{p}.rs"));
        let key = event["key"].as_u64().unwrap();
        let input = match (tool, &path) {
            ("run", _) => json!({"command": command(event)}),
            (_, Some(path)) => json!({"path": path, "variant": key}),
            _ => json!({"query": format!("query {key}")}),
        };
        let mut changed = Vec::new();
        if event.get("project_edit").and_then(Value::as_bool).unwrap_or(false) {
            let path = path.clone().unwrap_or_else(|| format!("src/created{r}.rs"));
            let file = root.join(&path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, format!("content after r{r}")).unwrap();
            changed.push(path);
        }
        if matches!(tool, "read" | "outline") {
            if let Some(path) = &path {
                read.insert(path.clone());
            }
        }
        let check = event.get("cargo").and_then(Value::as_str).map(|c| ("cargo build", matches!(c, "check_completed" | "application_built")));
        let long: Vec<u64> = event.get("registry_lines").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        let earlier = long.iter().filter(|l| first_epoch.get(l).is_some_and(|e| *e < epoch)).count();
        for line in &long {
            first_epoch.entry(*line).or_insert(epoch);
        }
        let sec = event["sec"].as_u64().unwrap_or(last_sec);
        let text = result_text(event);
        let call = Call {
            tool,
            input: &input,
            result: &text,
            is_error: event.get("error").and_then(Value::as_bool).unwrap_or(false),
            changed,
            check,
            build: check.is_some(),
            outside: event.get("registry_lines").is_some(),
            elapsed_ms: sec.saturating_sub(last_sec) * 1000,
        };
        last_sec = sec;
        let fired = monitor.observe(&root, &call, limit);
        if let Some(little) = monitor.last_dependency() {
            outcome.registry += 1;
            outcome.judged_little += little as usize;
            if !long.is_empty() && earlier * 100 >= long.len() * 70 {
                outcome.across_renewal += 1;
                outcome.across_renewal_judged += little as usize;
            }
        }
        if let Some(fired) = fired {
            let stop = fired.step == Step::Stop;
            outcome.decisions.push(Decision { r, pattern: fired.pattern, step: fired.step, detail: fired.detail });
            if stop && outcome.stopped_at.is_none() {
                outcome.stopped_at = Some(r);
                if !observe {
                    break;
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    outcome
}

fn say(d: Option<&Decision>) -> String {
    d.map(|d| format!("r{} {:?} ({:?}): {}", d.r, d.pattern, d.step, d.detail)).unwrap_or_else(|| "none".into())
}

fn describe(name: &str, outcome: &Outcome) -> String {
    let mut text = format!("## {name}\n\n");
    let _ = writeln!(text, "- first intervention: {}", say(outcome.decisions.first()));
    let _ = writeln!(text, "- first diminishing-information note: {}", say(outcome.first(|d| d.pattern == Pattern::DiminishingDependency)));
    let _ = writeln!(text, "- first outside-investigation note: {}", say(outcome.first(|d| d.pattern == Pattern::OutsideInvestigation)));
    let _ = writeln!(text, "- first redirect: {}", say(outcome.first(|d| d.step == Step::Redirect)));
    let _ = writeln!(text, "- first renewal: {}", say(outcome.first(|d| d.step == Step::Renew)));
    let _ = writeln!(text, "- stop: {}", say(outcome.first(|d| d.step == Step::Stop)));
    let _ = writeln!(text, "- decisions: {}", outcome.decisions.iter().map(|d| format!("r{} {:?} {:?}", d.r, d.pattern, d.step)).collect::<Vec<_>>().join("; "));
    let _ = writeln!(text, "- registry reads judged: {}, little new: {}", outcome.registry, outcome.judged_little);
    text
}

/// The masked compiler failures and the result that resolves each, by the
/// rule of the renewed context. A build reports its failure through its
/// real status, or as ambiguous. The fixture cannot prove that the harness
/// classifies the command as a build; the adapter assumes it.
fn masked_failures(events: &[Value]) -> String {
    let info = |event: &Value| {
        let r = event["r"].as_u64().unwrap();
        let key = event["key"].as_u64().unwrap();
        let (command, failed) = match event.get("cargo").and_then(Value::as_str) {
            Some(outcome) => (format!("cargo build # {key}"), !matches!(outcome, "check_completed" | "application_built")),
            None => (format!("command {key}"), event.get("error").and_then(Value::as_bool).unwrap_or(false)),
        };
        crate::context::ResultInfo {
            rid: format!("r{r}"),
            tool: event["tool"].as_str().unwrap().to_string(),
            summary: format!("run `{command}`: {}", if failed { "exit code 101" } else { "exit code 0" }),
            full: String::new(),
            observed: Vec::new(),
            superseded_by: None,
            stubbed: false,
            appendix: String::new(),
            elapsed_ms: 0,
            is_error: failed,
            arguments: None,
        }
    };
    let results: Vec<(u64, u64, crate::context::ResultInfo)> = events.iter().map(|e| (e["r"].as_u64().unwrap(), e["epoch"].as_u64().unwrap(), info(e))).collect();
    let mut text = String::from("## Masked compiler failures\n\n");
    for (r, epoch, failure) in results.iter().filter(|(_, _, i)| i.is_error && i.summary.contains("cargo build")) {
        let resolved = results.iter().find(|(_, _, later)| crate::agent::resolves(failure, later));
        let others = results.iter().filter(|(l, _, i)| l > r && resolved.is_none_or(|(x, _, _)| l < x) && !i.is_error && !i.summary.contains("cargo build")).count();
        let renewals = resolved.map(|(_, e, _)| e - epoch).unwrap_or_else(|| results.last().unwrap().1 - epoch);
        let until = resolved.map(|(x, _, _)| format!("the passed build r{x}")).unwrap_or_else(|| "the end of the trace".into());
        let _ = writeln!(text, "- r{r}: the active error until {until}, through {others} other successful calls and {renewals} renewals.");
    }
    text
}

/// A synthetic control of focused API research: small lookups of one
/// crate, each with a few known lines and one new signature, and an edit
/// after each few lookups.
fn focused() -> Vec<Value> {
    let mut events = Vec::new();
    let mut r = 1;
    for round in 0..8u64 {
        for lookup in 0..5u64 {
            let id = round * 10 + lookup;
            events.push(json!({"r": r, "sec": r, "epoch": round / 3, "tool": "run", "key": 1000 + id, "result": 1000 + id, "exit": 0,
                "registry_lines": [1, 2, 3], "all_line_ids": [1, 2, 3, 4], "signatures": [500 + id],
                "crate_candidates": ["winit"], "crate_hints": ["0.30.5"]}));
            r += 1;
        }
        events.push(json!({"r": r, "sec": r, "epoch": round / 3, "tool": "edit", "key": 5000 + round, "result": 5000 + round, "paths": [round], "project_edit": true}));
        r += 1;
    }
    events
}

/// A synthetic control of one large lookup that is mostly known: the
/// monitor must notice it among small new lookups.
fn mostly_known() -> Vec<Value> {
    let mut events = Vec::new();
    let all: Vec<u64> = (1..=100).collect();
    for i in 0..8u64 {
        // The first lookup shows 100 lines; each later one shows 95 of them
        // again and 5 new ones.
        let mut lines: Vec<u64> = if i == 0 { all.clone() } else { all[..95].to_vec() };
        if i > 0 {
            lines.extend((0..5).map(|j| 1000 + i * 10 + j));
        }
        events.push(json!({"r": i + 1, "sec": i + 1, "epoch": 0, "tool": "run", "key": 100 + i, "result": 100 + i, "exit": 0,
            "registry_lines": lines, "all_line_ids": lines, "crate_candidates": ["egui"], "crate_hints": ["0.31.1"]}));
    }
    events
}

/// The replay of the real trace, its fresh-information control and the
/// focused controls.
#[test]
fn the_real_trace_and_its_controls() {
    let real = events();
    let fresh = control(&real);
    let historical = replay(&real, 60, false);
    let controlled = replay(&fresh, 60, false);
    let observed = replay(&real, 60, true);
    let observed_control = replay(&fresh, 60, true);
    let research = replay(&focused(), 60, true);
    let known = replay(&mostly_known(), 60, true);
    let notes = |o: &Outcome, p: Pattern| o.decisions.iter().filter(|d| d.pattern == p).map(|d| format!("r{}", d.r)).collect::<Vec<_>>();
    let mut report = format!("# Monitor replay (v2 fixture)\n\n{}\n{}", describe("Historical trace", &historical), describe("Fresh-information control", &controlled));
    let _ = write!(
        report,
        "\n## The whole trace without a stop (counterfactual after the first intervention)\n\n\
        - Historical: diminishing notes at {:?}; outside notes at {:?}; first repeated failure {}.\n\
        - Control: diminishing notes at {:?}; outside notes at {:?}; first repeated failure {}.\n\
        - Across renewals: {} registry reads showed at least 70% lines from an earlier epoch; the monitor judged {} of them as finding little new.\n\n\
        ## Focused controls\n\n\
        - Focused API research ({} lookups with one new signature each): decisions {:?}.\n\
        - A mostly known large lookup repeated: first note {}.\n\n{}",
        notes(&observed, Pattern::DiminishingDependency),
        notes(&observed, Pattern::OutsideInvestigation),
        say(observed.first(|d| d.pattern == Pattern::RepeatedFailure)),
        notes(&observed_control, Pattern::DiminishingDependency),
        notes(&observed_control, Pattern::OutsideInvestigation),
        say(observed_control.first(|d| d.pattern == Pattern::RepeatedFailure)),
        observed.across_renewal,
        observed.across_renewal_judged,
        research.registry,
        research.decisions.iter().map(|d| format!("r{} {:?}", d.r, d.pattern)).collect::<Vec<_>>(),
        say(known.first(|d| d.pattern == Pattern::DiminishingDependency)),
        masked_failures(&real),
    );
    eprintln!("{report}");
    crate::handoff_tests::save("replay-monitor.md", &report);
    assert!(historical.first(|d| d.pattern == Pattern::DiminishingDependency).is_some(), "the repeated information is recognized");
    assert!(notes(&observed_control, Pattern::DiminishingDependency).is_empty(), "fresh information gets no diminishing note");
    assert!(research.decisions.is_empty(), "focused research gets no intervention");
    assert!(known.first(|d| d.pattern == Pattern::DiminishingDependency).is_some(), "a large lookup that is mostly known gets a note");
    assert_eq!(observed.across_renewal, observed.across_renewal_judged, "a renewal does not make known lines new");
}
