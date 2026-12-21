//! The evidence as the author gets it: ranked, bounded, and with the place
//! of each fact.
//!
//! piton: CodebaseImport.areas

use std::collections::{BTreeMap, BTreeSet};

use piton_source::flow::{Behaviour, Certainty};

use super::judge::Candidate;
use super::inventory::{Analysis, Role};
use super::state::{Area, AreaState, DecisionKind, Place, State};

/// The most bytes of the evidence of one area.
const AREA: usize = 28_000;
/// The most bytes of the survey.
const SURVEY: usize = 24_000;
/// The longest source of one symbol.
const SYMBOL: usize = 140;

fn push(out: &mut String, limit: usize, text: &str) -> bool {
    if out.len() + text.len() > limit {
        return false;
    }
    out.push_str(text);
    true
}

/// The map of the whole project.
pub fn survey(analysis: &Analysis) -> String {
    let mut out = String::from("# The project\n\n");
    out.push_str(&summary(analysis));
    out.push_str("\n## Entry points\n\n");
    for (file, name, line, what) in analysis.entries().iter().take(100) {
        let name = if name.is_empty() { String::new() } else { format!(" {name}") };
        out.push_str(&format!("- {file}:{line}{name} ({what})\n"));
    }
    out.push_str("\n## Definitions by file\n\n");
    let mut cut = 0;
    // The files with more observable outcomes come first.
    let mut files: Vec<_> = analysis.files.iter().filter(|(_, f)| f.role == Role::Source).collect();
    files.sort_by_key(|(name, f)| (std::cmp::Reverse(f.behaviours.len()), name.as_str()));
    for (file, facts) in files {
        let names: Vec<String> = facts.symbols.iter().filter(|(kind, ..)| kind != "test" && kind != "impl").map(|(kind, name, line, _)| format!("{name} ({kind}, {line})")).take(40).collect();
        cut += usize::from(!push(&mut out, SURVEY * 6 / 10, &format!("- {file}: {}\n", names.join(", "))));
    }
    if cut > 0 {
        out.push_str(&format!("- {cut} more files. outline shows one, and the action `behaviours` lists the outcomes of a file.\n"));
    }
    out.push_str("\n## Outcomes that an observer can see\n\n");
    let mut groups: BTreeMap<(&str, &str), Vec<&Behaviour>> = BTreeMap::new();
    for b in analysis.behaviours().filter(|b| b.kind != "state") {
        groups.entry((&b.file, &b.within)).or_default().push(b);
    }
    let mut cut = 0;
    for ((file, within), all) in &groups {
        let texts: Vec<String> = all.iter().take(6).map(|b| format!("{} {} `{}`", b.line, b.kind, piton_source::search::clip(&b.text).chars().take(110).collect::<String>())).collect();
        cut += usize::from(!push(&mut out, SURVEY, &format!("- {file} {within}: {}\n", texts.join("; "))));
    }
    if cut > 0 {
        out.push_str(&format!("- {cut} more functions with outcomes.\n"));
    }
    let tests: Vec<String> = analysis.tests().iter().take(60).map(|(file, name, line)| format!("{file}:{line} {name}")).collect();
    if !tests.is_empty() {
        out.push_str(&format!("\n## Tests\n\n{}\n", tests.join("\n")));
    }
    out
}

/// The parts, the languages, the exclusions and the limits.
pub fn summary(analysis: &Analysis) -> String {
    let mut out = String::new();
    let parts: Vec<String> = analysis.parts.iter().take(12).map(|(_, manifest)| manifest.clone()).collect();
    out.push_str(&format!("Parts: {}\n", if parts.is_empty() { "no manifest found".into() } else { parts.join(", ") }));
    for role in [Role::Source, Role::Test, Role::Schema, Role::Configuration, Role::Document, Role::Asset] {
        let files = analysis.of(role);
        if files.is_empty() {
            continue;
        }
        let names = if matches!(role, Role::Source | Role::Test) { String::new() } else { format!(": {}{}", files.iter().take(12).map(|s| s.as_str()).collect::<Vec<_>>().join(", "), if files.len() > 12 { ", …" } else { "" }) };
        out.push_str(&format!("{} {}{names}\n", files.len(), role.label()));
    }
    let languages: Vec<String> = analysis.languages().iter().map(|(name, (count, _))| format!("{name} {count}")).collect();
    out.push_str(&format!("Languages: {}\n", languages.join(", ")));
    let left = &analysis.left_out;
    let counts: Vec<String> = [("that look like secrets", &left.secret), ("generated", &left.generated), ("too large", &left.large), ("left out by the user", &left.excluded)].iter().filter(|(_, l)| !l.is_empty()).map(|(what, l)| format!("{} {what}", l.len())).collect();
    out.push_str(&format!("Left out: {}ignored, dependency and build files\n", if counts.is_empty() { String::new() } else { format!("{}; ", counts.join(", ")) }));
    for limit in analysis.limits() {
        out.push_str(&format!("Limit: {limit}\n"));
    }
    out
}

/// The responsibility of an area and what the user decided: the text that
/// selects the knowledge for it.
pub fn subject(state: &State, area: &Area, analysis: &Analysis) -> String {
    let mut out = if area.covered.is_empty() {
        format!("Specify this area of an existing application: {}.\n{}\n", area.title, area.responsibility)
    } else {
        // piton: CodeComparison.check
        format!("Compare this area of the application with the declarations that describe it: {}.\n{}\nDeclarations: {}\n", area.title, area.responsibility, area.covered.iter().map(|k| crate::ledger::short(k)).collect::<Vec<_>>().join(", "))
    };
    if !area.technologies.is_empty() {
        out.push_str(&format!("Technologies and concepts: {}\n", area.technologies.join(", ")));
    }
    out.push_str(&format!("Source: {}\n", area.places.iter().map(Place::text).collect::<Vec<_>>().join(", ")));
    let outcomes: BTreeSet<String> = outcomes(area, analysis).iter().map(|b| format!("{}: {}", b.within, b.text.chars().take(90).collect::<String>())).take(8).collect();
    if !outcomes.is_empty() {
        out.push_str(&format!("Outcomes: {}\n", outcomes.into_iter().collect::<Vec<_>>().join("; ")));
    }
    for decision in state.decisions.iter().filter(|d| d.area.as_ref().is_none_or(|a| *a == area.id)) {
        let kind = match decision.kind {
            DecisionKind::Preserve => "keep this behaviour",
            DecisionKind::Free => "leave this free; give no value for it",
            DecisionKind::Change => "wanted change",
        };
        out.push_str(&format!("Decision of the user ({kind}): {}\n", decision.text));
    }
    out
}

fn inside(place: &Place, file: &str, within: &str) -> bool {
    (super::state::matches_pattern(&place.path, file)) && place.symbol.as_ref().is_none_or(|s| same_symbol(s, within))
}

/// True when two names mean one symbol: `cancel`, `Store::cancel` and
/// `Store.cancel`.
pub fn same_symbol(wanted: &str, name: &str) -> bool {
    let norm = |s: &str| s.replace("::", ".");
    let (wanted, name) = (norm(wanted), norm(name));
    wanted == name || name.starts_with(&format!("{wanted}.")) || name.rsplit('.').next() == Some(&wanted) || wanted.rsplit('.').next() == Some(&name)
}

fn outcomes<'a>(area: &Area, analysis: &'a Analysis) -> Vec<&'a Behaviour> {
    analysis.behaviours().filter(|b| area.places.iter().any(|p| inside(p, &b.file, &b.within))).collect()
}

/// The source of a place with its line numbers.
fn source(analysis: &Analysis, place: &Place) -> Option<String> {
    let text = analysis.text(&place.path)?;
    let facts = analysis.files.get(&place.path)?;
    let count = text.lines().count();
    let (first, last) = match &place.symbol {
        Some(symbol) => facts.symbols.iter().filter(|(_, name, ..)| same_symbol(symbol, name)).map(|(.., a, b)| (*a, *b)).next()?,
        None => (1, count),
    };
    // The comments above a definition belong to it.
    let lines: Vec<&str> = text.lines().collect();
    let mut start = first;
    while start > 1 && ["//", "#", "*", "/*"].iter().any(|m| lines[start - 2].trim_start().starts_with(m)) {
        start -= 1;
    }
    let end = last.min(start + SYMBOL);
    let more = if end < last { format!("… {} more lines; read {} from line {}\n", last - end, place.path, end + 1) } else { String::new() };
    Some(format!("### {} (lines {start}-{end})\n{}\n{more}", place.text(), piton_source::index::numbered(&text, start, end).trim_end()))
}

/// The evidence of an area, and the files that it shows.
pub fn area(state: &State, area: &Area, analysis: &Analysis) -> (String, BTreeSet<String>) {
    let mut out = String::new();
    let mut shown: BTreeSet<String> = BTreeSet::new();
    let mut cut: Vec<String> = Vec::new();
    out.push_str("## Source\n\n");
    let mut places: Vec<Place> = Vec::new();
    for place in &area.places {
        if analysis.files.contains_key(&place.path) {
            places.push(place.clone());
        } else {
            // A directory or a glob gives its files.
            let found: Vec<Place> = analysis.files.iter().filter(|(f, facts)| facts.role == Role::Source && super::state::matches_pattern(&place.path, f)).map(|(f, _)| Place { path: f.clone(), symbol: None }).collect();
            if found.is_empty() {
                cut.push(format!("{} (no such file in the analysis)", place.text()));
            }
            places.extend(found);
        }
    }
    for place in &places {
        match source(analysis, place) {
            Some(text) if push(&mut out, AREA * 6 / 10, &text) => {
                shown.insert(place.path.clone());
            }
            Some(_) => cut.push(format!("{} (no room)", place.text())),
            None => cut.push(format!("{} (no such symbol)", place.text())),
        }
    }
    if !cut.is_empty() {
        out.push_str(&format!("\nNot shown: {}\n", cut.join(", ")));
    }

    // The slices bring the guards and the values from other files.
    let project = analysis.project();
    let behaviours = outcomes(area, analysis);
    let mut ranked: Vec<&&Behaviour> = behaviours.iter().filter(|b| b.file.ends_with(".rs")).collect();
    let rank = |b: &Behaviour| match b.kind.as_str() {
        "error" => 0,
        "effect" => 1,
        _ => 2,
    };
    ranked.sort_by_key(|b| (rank(b), b.file.clone(), b.line));
    let mut sliced: BTreeSet<String> = BTreeSet::new();
    let mut slices = String::new();
    for b in ranked {
        // One slice of each function covers most of its conditions.
        if sliced.len() >= 8 || !sliced.insert(format!("{} {}", b.within, b.kind)) {
            continue;
        }
        let Ok(slice) = project.backward(&b.file, b.line) else { continue };
        let elsewhere: BTreeSet<String> = slice.steps.iter().filter(|s| !places.iter().any(|p| inside(p, &s.file, &s.within))).map(|s| s.file.clone()).collect();
        if push(&mut slices, AREA * 25 / 100, &format!("### What controls {} `{}` at {}:{}\n{}\n", b.kind, b.text.chars().take(80).collect::<String>(), b.file, b.line, slice.render())) {
            shown.extend(elsewhere);
        }
    }
    if !slices.is_empty() {
        out.push_str(&format!("\n## Conditions and values\n\n{slices}"));
    }

    // The callers and the tests give the meaning of a function.
    let mut callers = String::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    for (index, f) in project.functions.iter().enumerate() {
        if f.is_test || !places.iter().any(|p| inside(p, &f.file, &f.label())) {
            continue;
        }
        names.insert(f.name.clone());
        for (caller, _, _, certainty) in project.callers(index).iter().take(6) {
            let c = &project.functions[*caller];
            let sure = if *certainty == Certainty::Resolved { "" } else { " (uncertain)" };
            push(&mut callers, 3_000, &format!("- {}:{} {} calls {}{sure}\n", c.file, c.line, c.label(), f.label()));
        }
    }
    // An index gives the callers in the other languages.
    for place in &places {
        let Some(facts) = analysis.files.get(&place.path).filter(|_| !place.path.ends_with(".rs")) else { continue };
        for (_, name, line, _) in facts.symbols.iter().filter(|(_, name, ..)| place.symbol.as_ref().is_some_and(|s| same_symbol(s, name))) {
            let users: BTreeSet<String> = analysis.users(&place.path, *line, name).into_iter().flatten().filter_map(|(file, at)| {
                let within = analysis.files.get(&file)?.symbols.iter().filter(|(.., a, b)| (*a..=*b).contains(&at)).min_by_key(|(.., a, b)| b - a).map(|(_, n, ..)| format!(" {n}")).unwrap_or_default();
                Some(format!("- {file}:{at}{within} uses {name}\n"))
            }).collect();
            for user in users.iter().take(6) {
                push(&mut callers, 3_000, user);
            }
        }
    }
    for place in &places {
        names.extend(place.symbol.iter().map(|s| s.rsplit([':', '.']).next().unwrap_or(s).to_string()));
    }
    if !callers.is_empty() {
        out.push_str(&format!("\n## Callers\n\n{callers}"));
    }
    let mut tests = String::new();
    for (file, name, line) in analysis.tests() {
        let Some(text) = source(analysis, &Place { path: file.clone(), symbol: Some(name.into()) }) else { continue };
        let words = area.title.split_whitespace().chain(names.iter().map(String::as_str));
        let relates = words.filter(|w| w.len() > 3).any(|w| text.to_lowercase().contains(&w.to_lowercase()));
        if relates && !push(&mut tests, AREA * 15 / 100, &text) {
            tests.push_str(&format!("- {file}:{line} {name} (not shown)\n"));
        }
    }
    if !tests.is_empty() {
        out.push_str(&format!("\n## Tests that mention it\n\n{tests}"));
    }

    let documents: Vec<String> = analysis.of(Role::Document).into_iter().chain(analysis.of(Role::Schema)).take(12).cloned().collect();
    if !documents.is_empty() {
        out.push_str(&format!("\nDocuments and schemas, for read: {}\n", documents.join(", ")));
    }
    let neighbours: Vec<String> = state.areas.iter().filter(|a| a.id != area.id).map(|a| format!("{} ({}{})", a.title, a.state.label(), if a.adopted.is_empty() { String::new() } else { format!(": {}", a.adopted.keys().map(|k| crate::ledger::short(k)).collect::<Vec<_>>().join(", ")) })).collect();
    if !neighbours.is_empty() {
        out.push_str(&format!("Other areas: {}\n", neighbours.join("; ")));
    }
    if !area.adopted.is_empty() {
        out.push_str(&format!("This area already has: {}. Extend and correct these; do not write them twice.\n", area.adopted.keys().map(|k| crate::ledger::short(k)).collect::<Vec<_>>().join(", ")));
    }
    for q in state.questions.iter().filter(|q| q.area.as_deref() == Some(&area.id)) {
        out.push_str(&format!("Question {}: {}{}\n", q.id, q.text, q.answer.as_ref().map(|a| format!(" Answer of the user: {a}")).unwrap_or_else(|| " (open)".into())));
    }
    (out, shown)
}

/// What the import covered, what it left out, and what is open.
pub struct Coverage {
    pub entries: (usize, usize),
    pub behaviours: (usize, usize),
    pub open: Vec<String>,
}

// piton: CodebaseImport.progress
pub fn coverage(state: &State, analysis: &Analysis) -> Coverage {
    let cited: Vec<&Place> = state.areas.iter().flat_map(|a| a.adopted.values()).flat_map(|a| a.places.iter()).collect();
    let holds = |file: &str, within: &str| cited.iter().any(|p| inside(p, file, within));
    let entries = analysis.entries();
    let covered = entries.iter().filter(|(file, name, ..)| holds(file, name) || (name.is_empty() || name == "actions") && cited.iter().any(|p| super::state::matches_pattern(&p.path, file))).count();
    let mut functions: BTreeMap<(String, String), BTreeSet<&str>> = BTreeMap::new();
    for b in analysis.behaviours() {
        functions.entry((b.file.clone(), b.within.clone())).or_default().insert(&b.kind);
    }
    let open: Vec<String> = functions.iter().filter(|((file, within), _)| !holds(file, within)).map(|((file, within), kinds)| format!("{file} {within} ({})", kinds.iter().copied().collect::<Vec<_>>().join(", "))).collect();
    Coverage { entries: (covered, entries.len()), behaviours: (functions.len() - open.len(), functions.len()), open }
}

/// The progress for the author, the dialog and the user.
pub fn status(state: &State, analysis: Option<&Analysis>) -> String {
    let scope = if state.whole { "the whole project".to_string() } else { state.subject.clone() };
    let how = match state.status {
        super::state::Status::Running => "runs",
        super::state::Status::Paused => "is paused",
        super::state::Status::Done => "is complete",
    };
    let mut out = format!("The import of {scope} {how}: {}.\n", state.line());
    for area in &state.areas {
        let active = if state.active.as_deref() == Some(&area.id) && state.status == super::state::Status::Running { " [active]" } else { "" };
        let names = if area.adopted.is_empty() { String::new() } else { format!(": {}", area.adopted.keys().map(|k| crate::ledger::short(k)).collect::<Vec<_>>().join(", ")) };
        let note = if area.note.is_empty() { String::new() } else { format!(". {}", area.note) };
        out.push_str(&format!("- {} ({}){active}, {}{names}{note}\n", area.title, area.id, area.shown()));
    }
    for q in state.open_questions() {
        let options = if q.options.is_empty() { String::new() } else { format!(" Options: {}.", q.options.join("; ")) };
        out.push_str(&format!("Open question {} ({}): {}{options}{}\n", q.id, q.label(), q.text, if q.evidence.is_empty() { String::new() } else { format!(" ({})", q.evidence) }));
    }
    if !state.loose.is_empty() {
        out.push_str(&format!("The import wrote these and no adoption has them: {}. The import is not complete until each one is adopted or has a reason.\n", state.loose.iter().map(|k| crate::ledger::short(k)).collect::<Vec<_>>().join(", ")));
    }
    for (key, why) in &state.accepted {
        out.push_str(&format!("Not adopted, with a reason: {} ({why})\n", crate::ledger::short(key)));
    }
    for d in state.decisions.iter().filter(|d| d.kind == DecisionKind::Change) {
        out.push_str(&format!("Wanted change, not in the code: {}\n", d.text));
    }
    for area in state.areas.iter().filter(|a| a.state == AreaState::Adopted && !a.omitted.is_empty()) {
        out.push_str(&format!("Left out of {} on purpose: {}\n", area.title, area.omitted));
    }
    if let Some(analysis) = analysis {
        let c = coverage(state, analysis);
        out.push_str(&format!("Adopted declarations cite {} of {} entry points and {} of {} functions with an observable outcome.\n", c.entries.0, c.entries.1, c.behaviours.0, c.behaviours.1));
        if !c.open.is_empty() {
            out.push_str(&format!("Not cited yet: {}{}\n", c.open.iter().take(25).cloned().collect::<Vec<_>>().join("; "), if c.open.len() > 25 { format!("; and {} more", c.open.len() - 25) } else { String::new() }));
        }
        out.push_str("An adoption rests on the code. The import ran no test, so nothing counts as independently tested.\n");
    }
    out
}

/// True for a text that a script shows to a person: it starts as a sentence
/// and has more than one word.
fn sentence(text: &str) -> bool {
    text.chars().next().is_some_and(char::is_uppercase) && text.split_whitespace().count() > 1
}

/// The texts and the numbers of the cited code that no declaration holds.
/// `later` has the files that another open area still covers.
// piton: ImportAdoption.fidelity
pub fn missing_literals(analysis: &Analysis, places: &BTreeSet<Place>, later: &BTreeSet<String>, specification: &str) -> Vec<Candidate> {
    let flat = |s: &str| s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let specification = flat(specification);
    let numbers: BTreeSet<String> = regex::Regex::new(r"\d[\d_,]*(?:\.\d+)?").map(|r| r.find_iter(&specification).map(|m| m.as_str().replace(['_', ','], "").trim_end_matches('.').to_string()).collect()).unwrap_or_default();
    let pieces = regex::Regex::new(r"\{[^{}]*\}|\\[nrt]").ok();
    let mut out: BTreeMap<String, Candidate> = BTreeMap::new();
    for place in places {
        let Some(text) = analysis.text(&place.path) else { continue };
        let lines: Vec<&str> = text.lines().collect();
        let Some(facts) = analysis.files.get(&place.path).filter(|f| f.role == Role::Source) else { continue };
        let ranges: Vec<(usize, usize)> = facts.symbols.iter().filter(|(kind, name, ..)| kind != "test" && kind != "impl" && kind != "module" && kind != "component" && place.symbol.as_ref().is_some_and(|s| same_symbol(s, name))).map(|(.., a, b)| (*a, *b)).collect();
        // A component is cited as a whole, or by its own name. Of its scripts
        // only the sentences count then.
        let whole = !later.contains(&place.path) && facts.symbols.iter().any(|(kind, name, ..)| kind == "component" && place.symbol.as_ref().is_none_or(|s| s == name));
        for (kind, literal, line) in piton_source::index::literals(&place.path, &text) {
            let read = whole && (kind == "shown" || kind == "text" && sentence(&literal));
            if !read && !ranges.iter().any(|(a, b)| (*a..=*b).contains(&line)) {
                continue;
            }
            let absent = if kind == "number" {
                let value = literal.replace('_', "");
                !matches!(value.as_str(), "0" | "1" | "2" | "0.0" | "1.0") && !numbers.contains(&value)
            } else {
                let parts: Vec<String> = match &pieces {
                    Some(r) => r.split(&literal).map(flat).collect(),
                    None => vec![flat(&literal)],
                };
                // A backtick also marks code in prose, so it is easy to lose.
                // The specification shows it, or names it in words near the text.
                let named = |p: &str| {
                    let words = p.trim_matches(|c: char| !c.is_alphanumeric());
                    specification.match_indices(words).any(|(at, _)| specification[at..].chars().take(words.chars().count() + 160).collect::<String>().contains("backtick"))
                };
                let quoted = parts.iter().any(|p| p.contains('`') && p.chars().any(char::is_alphanumeric) && !specification.contains(p.as_str()) && !named(p));
                quoted || parts.iter().map(|p| p.trim_matches(|c: char| !c.is_alphanumeric())).any(|p| p.chars().filter(|c| c.is_alphanumeric()).count() >= 3 && !specification.contains(p))
            };
            if absent {
                let shown = format!("{}:{line} {}", place.path, if kind == "number" { literal.clone() } else { format!("\"{literal}\"") });
                let code = piton_source::search::clip(lines.get(line - 1).map_or("", |l| l.trim()));
                out.insert(shown.clone(), Candidate { shown, number: kind == "number", text: literal, code });
            }
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_backtick_is_missing() {
        let root = crate::import_tests::takeaway("backtick");
        let analysis = Analysis::read(&root, None, &[]);
        let places = BTreeSet::from([Place { path: "src/commands.rs".into(), symbol: Some("seconds".into()) }]);
        let missing = |text: &str| missing_literals(&analysis, &places, &BTreeSet::new(), text).iter().any(|m| m.shown.contains("bad time"));
        assert!(missing("fails with `bad time VALUE`"));
        assert!(!missing("fails with ``bad time `VALUE` ``"));
        assert!(!missing("fails with bad time and the value in backticks"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_texts_of_a_component_are_compared() {
        let root = crate::import_tests::takeaway("component");
        let component = "<script lang=\"ts\">\n  const style = 'flex items-center';\n  function save() { throw new Error('Could not save the order.'); }\n</script>\n<button class=\"big red\" on:click={save}>Send order</button>\n";
        std::fs::write(root.join("src/Order.svelte"), component).unwrap();
        let analysis = Analysis::read(&root, None, &[]);
        assert_eq!(analysis.languages().get("svelte"), Some(&(1, 1)));
        assert!(analysis.behaviours().any(|b| b.file == "src/Order.svelte" && b.within == "save"));
        for symbol in [None, Some("Order".to_string())] {
            let places = BTreeSet::from([Place { path: "src/Order.svelte".into(), symbol }]);
            let missing = |later: &BTreeSet<String>, text: &str| missing_literals(&analysis, &places, later, text).into_iter().map(|c| c.shown).collect::<Vec<_>>();
            let all = missing(&BTreeSet::new(), "nothing");
            assert_eq!(all, ["src/Order.svelte:3 \"Could not save the order.\"", "src/Order.svelte:5 \"Send order\""]);
            assert!(missing(&BTreeSet::new(), "`Send order` fails with `Could not save the order.`").is_empty());
            // Another open area has the rest of the component.
            assert!(missing(&BTreeSet::from(["src/Order.svelte".into()]), "nothing").is_empty());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
