//! The comparison of the code with the specification.
//!
//! piton: CodeComparison
//!
//! A comparison is a run of the import with `compare` in its state. The
//! survey names the declarations that cover each area. An area without them
//! is imported, and an area with them is checked. This module gives the
//! texts of the comparison: the list of declarations for the survey, and the
//! report at the end.

use std::collections::BTreeMap;
use std::path::Path;

use piton_query::snapshot::SpecSnapshot;

use super::evidence;
use super::inventory::Analysis;
use super::state::{AreaState, DecisionKind, Question, State};
use crate::ledger::{short, Ledger, Outcome};

/// The most declarations that the report names in one list.
const NAMES: usize = 30;

/// The declarations of the specification by file, for the survey.
// piton: CodeComparison.survey
pub fn declarations(snapshot: &SpecSnapshot) -> String {
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for key in snapshot.declarations.keys() {
        let file = key.rsplit_once('#').map(|(file, _)| file).unwrap_or("");
        files.entry(file).or_default().push(short(key));
    }
    if files.is_empty() {
        return "The specification has no declarations yet, so each area is uncovered.\n".into();
    }
    let mut out = format!("The specification has {} declarations. piton_context gives the text of each one.\n", snapshot.declarations.len());
    for (file, names) in files {
        out.push_str(&format!("{file}: {}\n", names.join(", ")));
    }
    out
}

/// The keys of the declarations that a question names.
fn keys(question: &Question, current: &SpecSnapshot) -> Vec<String> {
    question.declarations.iter().filter_map(|name| current.declarations.keys().find(|k| *k == name || short(k) == short(name)).cloned()).collect()
}

/// How a pending difference ended, if it did: each of its declarations has
/// an implementation that the ledger recorded after the difference.
// piton: CodeComparison.handoff
pub fn ended(question: &Question, ledger: &Ledger, current: &SpecSnapshot) -> Option<String> {
    if !question.pending() || question.at.is_empty() {
        return None;
    }
    let keys = keys(question, current);
    if keys.is_empty() {
        return None;
    }
    let mut reasons = Vec::new();
    for key in &keys {
        let last = ledger.last(key)?;
        // The times have a resolution of one second. An implementation in
        // the same second as the difference counts as after it.
        if last.outcome != Outcome::Implemented || last.at.as_str() < question.at.as_str() {
            return None;
        }
        reasons.push(last.reason.clone());
    }
    reasons.dedup();
    Some(format!("the code was changed: {}", reasons.join("; ")))
}

/// Ends each pending difference that an implementation fixed. Gives the
/// ids.
pub fn settle(state: &mut State, ledger: &Ledger, current: &SpecSnapshot) -> Vec<String> {
    let mut out = Vec::new();
    for question in &mut state.questions {
        if let Some(how) = ended(question, ledger, current) {
            question.fixed = how;
            out.push(question.id.clone());
        }
    }
    out
}

/// The differences for an implementer: each with its declarations as
/// `(key, text)`. It reads the state and changes nothing.
// piton: CodeComparison.handoff
pub fn pending(root: &Path, ledger: &Ledger, current: &SpecSnapshot) -> Vec<(Vec<String>, String)> {
    let Ok(Some(state)) = State::load(root) else { return Vec::new() };
    // A difference without a known declaration gives an implementer no
    // place to start, so it does not go.
    state
        .questions
        .iter()
        .filter(|q| q.pending() && ended(q, ledger, current).is_none())
        .map(|q| (keys(q, current), q.text.clone()))
        .filter(|(keys, _)| !keys.is_empty())
        .collect()
}

/// The names in a list, with a count of the rest.
fn names<'a>(keys: impl Iterator<Item = &'a String>) -> String {
    let all: Vec<&str> = keys.map(|k| short(k)).collect();
    let mut out = all.iter().take(NAMES).copied().collect::<Vec<_>>().join(", ");
    if all.len() > NAMES {
        out.push_str(&format!(" and {} more", all.len() - NAMES));
    }
    out
}

/// The result of a comparison, for the user.
// piton: CodeComparison.report
pub fn report(state: &State, analysis: Option<&Analysis>) -> String {
    let checked: Vec<_> = state.areas.iter().filter(|a| !a.covered.is_empty()).collect();
    let imported: Vec<_> = state.areas.iter().filter(|a| a.covered.is_empty() && !matches!(a.state, AreaState::Later | AreaState::Excluded)).collect();
    let done = |list: &[&super::state::Area]| list.iter().filter(|a| a.state == AreaState::Adopted).count();
    let mut out = format!("The comparison of the code with the specification: {}.\n", state.line());
    out.push_str(&format!("Checked {} of {} covered areas, and imported {} of {} uncovered areas.\n", done(&checked), checked.len(), done(&imported), imported.len()));
    let agree: Vec<&String> = checked.iter().flat_map(|a| a.adopted.keys()).collect();
    if !agree.is_empty() {
        out.push_str(&format!("The code agrees with {} declarations: {}.\n", agree.len(), names(agree.into_iter())));
    }
    let added: Vec<&String> = imported.iter().flat_map(|a| a.adopted.keys()).collect();
    if !added.is_empty() {
        out.push_str(&format!("New declarations for code that the specification did not cover: {}.\n", names(added.into_iter())));
    }
    let differences: Vec<&Question> = state.questions.iter().filter(|q| q.pending()).collect();
    if differences.is_empty() {
        out.push_str("No difference with the code is open.\n");
    }
    for q in &differences {
        let about = if q.declarations.is_empty() { String::new() } else { format!(" ({})", q.declarations.iter().map(|d| short(d)).collect::<Vec<_>>().join(", ")) };
        let decided = if q.fix { ", you decided that the specification is right" } else { "" };
        out.push_str(&format!("Difference {}{about}{decided}: {}\n", q.id, q.text));
    }
    let fixed = state.questions.iter().filter(|q| q.difference && !q.fixed.is_empty()).count();
    if fixed > 0 {
        out.push_str(&format!("{fixed} earlier differences are fixed in the code.\n"));
    }
    if !differences.is_empty() {
        out.push_str("Implementation, Build gives the differences to a coding agent.\n");
    }
    let named: Vec<&str> = differences.iter().flat_map(|q| q.declarations.iter().map(|d| short(d))).collect();
    let wanted: Vec<&String> = state.decisions.iter().filter(|d| d.kind == DecisionKind::Change).flat_map(|d| d.declarations.iter()).filter(|d| !named.contains(&short(d)) && state.wanted_changes().contains(d.as_str())).collect();
    if !wanted.is_empty() {
        out.push_str(&format!("The code must still change for: {}. The next implementation does it.\n", names(wanted.into_iter())));
    }
    for area in state.areas.iter().filter(|a| a.state == AreaState::Failed) {
        out.push_str(&format!("Not compared: {} ({})\n", area.title, area.note));
    }
    let doubts = state.open_questions().into_iter().filter(|q| !q.difference).count();
    if doubts > 0 {
        out.push_str(&format!("{doubts} questions about uncovered code are open.\n"));
    }
    if let Some(analysis) = analysis {
        let c = evidence::coverage(state, analysis);
        out.push_str(&format!("Adopted declarations cite {} of {} entry points and {} of {} functions with an observable outcome.\n", c.entries.0, c.entries.1, c.behaviours.0, c.behaviours.1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::state::{Adoption, Area, Decision, Question};

    #[test]
    fn the_report_names_what_agrees_what_differs_and_what_must_change() {
        let mut state = State { compare: true, ..State::default() };
        state.areas.push(Area { id: "a".into(), title: "Cancellation".into(), state: AreaState::Adopted, covered: vec!["Cancellation".into()], adopted: [("spec/C.pi#Cancellation".to_string(), Adoption::default())].into(), ..Area::default() });
        state.areas.push(Area { id: "b".into(), title: "Receipts".into(), state: AreaState::Adopted, adopted: [("spec/R.pi#Receipt".to_string(), Adoption::default())].into(), ..Area::default() });
        state.areas.push(Area { id: "c".into(), title: "Refunds".into(), state: AreaState::Check, covered: vec!["Refund".into()], ..Area::default() });
        state.questions.push(Question { id: "q1".into(), text: "The specification says 250 cents, and the code takes 200.".into(), declarations: vec!["Refund".into()], difference: true, ..Question::default() });
        state.decisions.push(Decision { text: "The timeout is right.".into(), kind: DecisionKind::Change, area: None, declarations: vec!["spec/T.pi#Timeout".into()] });
        let text = report(&state, None);
        for part in ["2 of 3 areas compared (1 checked, 1 imported)", "Checked 1 of 2 covered areas, and imported 1 of 1 uncovered areas", "agrees with 1 declarations: Cancellation", "did not cover: Receipt", "Difference q1 (Refund): The specification says 250", "must still change for: Timeout", "1 difference with the code"] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}
