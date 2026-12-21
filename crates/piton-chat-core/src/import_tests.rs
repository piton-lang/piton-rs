//! The import of an existing project by both routes. The scripted provider
//! plays the author, so these tests show the orchestration and not the
//! quality of a specification.
// piton: CodebaseImport

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{Agent, AgentEvent, Fixed, TurnEnd};
use crate::import::state::{AreaState, DecisionKind, State, Status};
use crate::ledger::Ledger;
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::tests::{request_text, run, spec_agent, tool_names};
use piton_source::process::Cancel;

const CANCELLATION: &str = "export anchor Cancellation:\n    description:\n        A customer can cancel an order that the kitchen did not accept. An accepted\n        order can be cancelled until 90 seconds after its acceptance, also at\n        second 90.\n    late: An order that is too late to cancel fails with `order ID is too late to cancel`.\n    effect: The status becomes cancelled, then the event `cancelled` goes out with the customer.\n";
const REFUND: &str = "from ./Cancellation import Cancellation\n\nexport anchor Refund:\n    description:\n        An order after a @{Cancellation} can be refunded one time. Any other order\n        fails with `order ID is not cancelled`.\n    amount: The total. It is 250 cents less, and never below zero, when the kitchen had accepted the order.\n";

/// A fresh copy of the fixture without a specification.
pub(crate) fn takeaway(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("piton-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/takeaway");
    copy(&from, &root);
    // A file that nobody committed is evidence, and a secret is not.
    std::fs::write(root.join("NOTES.txt"), "Ask Ida about the printer.\n").unwrap();
    std::fs::write(root.join(".env"), "COURIER_TOKEN=abc\n").unwrap();
    root.canonicalize().unwrap()
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            if entry.file_name() != "target" {
                copy(&entry.path(), &target);
            }
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Each file of the application with its content.
fn application(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if name == "spec" || name == ".piton" || name == "piton.config.pi" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.insert(name, std::fs::read(path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn open(root: &Path, steps: Vec<Step>) -> (Agent, Arc<Mock>) {
    crate::workflow::start_project(root);
    spec_agent(&root.to_path_buf(), steps)
}

fn update(id: &str, input: Value) -> Step {
    Mock::tool(id, "import_update", input)
}

fn areas(id: &str) -> Step {
    update(
        id,
        json!({"action": "areas", "areas": [
            {"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order, and what a cancellation changes and publishes.", "technologies": ["state machine", "audit event"], "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"]},
            {"id": "refunds", "title": "Refunds", "responsibility": "Computes what a customer gets back.", "places": ["src/commands.rs#refund", "src/policy.rs#refund_amount"], "after": ["cancellation"]},
        ]}),
    )
}

fn write(id: &str, name: &str, text: &str) -> Step {
    let index = if name == "Refund" { "from ./Cancellation export Cancellation\nfrom ./Refund export Refund\n" } else { "from ./Cancellation export Cancellation\n" };
    Mock::tools(&[
        (&format!("{id}r"), "read", json!({"path": "spec/index.pi"})),
        (&format!("{id}w"), "edit", json!({"changes": [{"op": "write", "path": format!("spec/{name}.pi"), "content": text}, {"op": "write", "path": "spec/index.pi", "content": index}]})),
    ])
}

fn adopt(id: &str, area: &str, name: &str, symbols: &[(&str, &str)], omitted: Option<&str>) -> Step {
    let evidence: Vec<Value> = symbols.iter().map(|(path, symbol)| json!({"path": path, "symbol": symbol})).collect();
    let mut input = json!({"area": area, "groups": [{"declarations": [name], "explanation": "the handler asks the policy", "evidence": evidence}]});
    if let Some(omitted) = omitted {
        input["omitted"] = json!(omitted);
    }
    Mock::tool(id, "import_adopt", input)
}

const CANCEL: &[(&str, &str)] = &[("src/commands.rs", "cancel"), ("src/policy.rs", "may_cancel")];
const BACK: &[(&str, &str)] = &[("src/commands.rs", "refund"), ("src/policy.rs", "refund_amount")];

fn cancellation(id: &str) -> Vec<Step> {
    vec![write(id, "Cancellation", CANCELLATION), adopt(&format!("{id}a"), "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")), Mock::text("Cancellation is in the specification.")]
}

fn refunds(id: &str) -> Vec<Step> {
    vec![write(id, "Refund", REFUND), adopt(&format!("{id}a"), "refunds", "Refund", BACK, Some("nothing that an observer sees")), Mock::text("Refunds are in.")]
}

async fn drive(agent: &mut Agent, cancel: &Cancel) -> (TurnEnd, Vec<AgentEvent>) {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let end = agent.run_import(false, cancel, &sender, &Fixed(Answer::Once)).await;
    drop(sender);
    let mut events = Vec::new();
    while let Some(event) = receiver.recv().await {
        events.push(event);
    }
    (end, events)
}

fn outstanding(root: &Path) -> Vec<String> {
    let tools = piton_dev::tools::Tools::new(root);
    let current = tools.snapshot();
    Ledger::load(root).unwrap().unwrap().obligations(&current).into_iter().map(|o| crate::ledger::short(&o.key).to_string()).collect()
}

fn last(root: &Path, name: &str) -> String {
    let ledger = Ledger::load(root).unwrap().unwrap();
    let key = piton_dev::tools::Tools::new(root).snapshot().declarations.keys().find(|k| crate::ledger::short(k) == name).unwrap().clone();
    ledger.last(&key).map(|a| format!("{} ({})", a.outcome.label(), a.reason)).unwrap_or_default()
}

fn state(root: &Path) -> State {
    State::load(root).unwrap().unwrap()
}

/// The results of the calls with an id.
fn result(mock: &Mock, id: &str) -> String {
    let requests = mock.requests.lock().unwrap();
    let found = requests.iter().rev().flat_map(|r| r.messages.iter()).flat_map(|m| m.content.iter()).find_map(|b| match b {
        crate::provider::Block::ToolResult { id: own, content, .. } if own == id => Some(content.clone()),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no result of {id}"))
}

#[tokio::test]
async fn the_conversation_imports_one_subject_and_never_implements() {
    let root = takeaway("chat");
    let before = application(&root);
    let mut steps = vec![
        update("s", json!({"action": "start", "subject": "the order cancellation logic"})),
        update("a", json!({"action": "areas", "areas": [
            {"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"]},
            {"id": "refunds", "title": "Refunds", "responsibility": "Computes what a customer gets back.", "places": ["src/commands.rs#refund"], "later": true}]})),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        write("w", "Cancellation", CANCELLATION),
        Mock::tool("h", "begin_implementation", json!({"outstanding": ["all"]})),
        Mock::tool("f", "repair_implementation", json!({"declarations": ["Cancellation"], "defect": "x"})),
        adopt("a1", "cancellation", "Cancellation", CANCEL, None),
        adopt("a2", "cancellation", "Cancellation", CANCEL, Some("the mark `--at`, which the interface of the program holds")),
        Mock::text("Cancellation is in the specification. Refunds are left."),
    ];
    steps.push(Mock::text("unused"));
    let (mut agent, mock) = open(&root, steps);
    let (end, _) = run(&mut agent, "Bring the order cancellation logic into Piton.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);

    // The evidence has the guard of another file and the value that it reads.
    let evidence = result(&mock, "b");
    assert!(evidence.contains("GRACE_SECONDS: u64 = 90") && evidence.contains("too late to cancel"), "{evidence}");
    assert!(evidence.contains("accepted_at = at"), "the place that sets the state: {evidence}");
    assert!(!evidence.contains("Drops a print job"), "a symbol with the same name stays out: {evidence}");
    let survey = result(&mock, "s");
    assert!(survey.contains("src/main.rs:5 main") && survey.contains("1 that look like secrets") && !survey.contains("COURIER_TOKEN"), "{survey}");

    for id in ["h", "f"] {
        assert!(result(&mock, id).contains("Handoff refused: this turn imports existing software"), "{}", result(&mock, id));
    }
    assert!(agent.workflow.outcomes.is_empty());
    let adopted = result(&mock, "a1");
    assert!(adopted.contains("Adopted in Order cancellation"), "the texts and values of the code are all there: {adopted}");
    assert_eq!(application(&root), before, "the application is as it was");
    assert!(outstanding(&root).is_empty(), "{:?}", outstanding(&root));
    let ended = last(&root, "Cancellation");
    assert!(ended.starts_with("adopted") && ended.contains("no test confirmed it"), "{ended}");
    let now = state(&root);
    assert_eq!((now.status, now.count(AreaState::Adopted), now.count(AreaState::Later)), (Status::Done, 1, 1));
    assert!(now.obligations.is_none());

    // The specification stands without the state of the import.
    std::fs::remove_dir_all(root.join(".piton/import")).unwrap();
    assert!(piton_dev::tools::Tools::new(&root).all_errors().is_empty());

    // An ordinary change implements exactly its own scope.
    let changed = CANCELLATION.replace("90", "120");
    let code = std::fs::read_to_string(root.join("src/policy.rs")).unwrap().replace("= 90", "= 120");
    let steps = vec![
        Mock::tool("r", "read", json!({"path": "spec/Cancellation.pi"})),
        Mock::tool("e", "edit", json!({"changes": [{"op": "write", "path": "spec/Cancellation.pi", "content": changed}]})),
        Mock::tool("g", "begin_implementation", json!({})),
        Mock::tool("p", "read", json!({"path": "src/policy.rs"})),
        Mock::tool("c", "edit", json!({"changes": [{"op": "write", "path": "src/policy.rs", "content": code}]})),
        Mock::done("The limit is 120 seconds."),
        Mock::text("Done."),
    ];
    let (mut agent, _) = open(&root, steps);
    let (end, _) = run(&mut agent, "Let customers cancel for 120 seconds.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let (handoff, _) = &agent.workflow.outcomes[0];
    assert_eq!(handoff.changed.iter().map(|(k, s)| (crate::ledger::short(k), s.as_str())).collect::<Vec<_>>(), [("Cancellation", "modified")]);
    assert!(std::fs::read_to_string(root.join("src/policy.rs")).unwrap().contains("= 120"));
}

#[tokio::test]
async fn an_adoption_names_what_the_specification_does_not_say() {
    let root = takeaway("missing");
    let vague = "export anchor Cancellation:\n    description: A customer can cancel an order for a short time, as the current validation logic decides.\n";
    let steps = vec![
        update("s", json!({"action": "start", "subject": "cancellation"})),
        areas("a"),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        write("w", "Cancellation", vague),
        adopt("m", "cancellation", "Cancellation", CANCEL, None),
        adopt("c", "cancellation", "Cancellation", CANCEL, Some("the limit")),
        Mock::text("It is not adopted."),
        Mock::text("It is still not adopted."),
    ];
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "Import cancellation.", Answer::Once).await;
    let missing = result(&mock, "m");
    assert!(missing.contains("too late to cancel") && missing.contains("Nothing was adopted"), "{missing}");
    assert!(result(&mock, "c").contains("explains it by the code"), "{}", result(&mock, "c"));
    // Nothing adopted it. It is unconfirmed, and no phantom work.
    assert!(outstanding(&root).is_empty());
    let current = piton_dev::tools::Tools::new(&root).snapshot();
    assert_eq!(Ledger::load(&root).unwrap().unwrap().unconfirmed(&current).len(), 1);
    assert_eq!(state(&root).area("cancellation").unwrap().state, AreaState::Specified);
}

#[tokio::test]
async fn the_menu_stops_resumes_and_keeps_a_correction() {
    let root = takeaway("menu");
    let before = application(&root);
    let cancel = Cancel::new();
    let mut steps = vec![areas("a"), Mock::text("Two areas.")];
    steps.extend(cancellation("w"));
    steps.push(Step::Before(Box::new(|| {}), Box::new(Step::Hang("Refunds".into()))));
    let (mut agent, mock) = open(&root, steps);
    let stop = cancel.clone();
    let watched = mock.clone();
    // The user stops the import while the author works on the second area.
    tokio::spawn(async move {
        while watched.requests.lock().unwrap().len() < 6 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        stop.cancel();
    });
    let (end, events) = drive(&mut agent, &cancel).await;
    assert_eq!(end, TurnEnd::Cancelled);
    assert!(events.iter().any(|e| matches!(e, AgentEvent::Notice(t) if t.contains("Import: Refunds (1 of 2 areas adopted)"))));
    assert!(!tool_names(&mock.requests.lock().unwrap()[0]).iter().any(|t| t == "begin_implementation"), "a run of the menu offers no handoff");
    let now = state(&root);
    assert_eq!((now.status, now.area("cancellation").unwrap().state, now.area("refunds").unwrap().state), (Status::Paused, AreaState::Adopted, AreaState::Analysed));
    drop(agent);

    // Another session. The user corrects one inference in the chat.
    let freed = CANCELLATION.replace("until 90 seconds after its acceptance, also at\n        second 90.", "for a short time after its acceptance.");
    let steps = vec![
        Mock::tool("q", "import_evidence", json!({"action": "status"})),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        update("d", json!({"action": "decide", "area": "cancellation", "kind": "free", "text": "The duration is a workaround; leave it unspecified."})),
        Mock::tool("r", "read", json!({"path": "spec/Cancellation.pi"})),
        Mock::tool("e", "edit", json!({"changes": [{"op": "write", "path": "spec/Cancellation.pi", "content": freed}]})),
        adopt("ad", "cancellation", "Cancellation", CANCEL, Some("the 90 seconds, which the user leaves free")),
        Mock::text("The duration is free now. Refunds are left."),
    ];
    let (mut agent, mock) = open(&root, steps);
    let (end, _) = run(&mut agent, "That timeout is a workaround. Leave the duration unspecified.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(request_text(&mock.requests.lock().unwrap()[0]).contains("Import of existing software is paused: 1 of 2 areas adopted"));
    assert!(result(&mock, "q").contains("Refunds (refunds), analysed"), "{}", result(&mock, "q"));
    assert!(outstanding(&root).is_empty());
    drop(agent);

    // The menu goes on with the rest only.
    let mut steps = refunds("x");
    steps.extend([update("f", json!({"action": "finish"})), Mock::text("The specification is complete.")]);
    let (mut agent, mock) = open(&root, steps);
    let (end, _) = drive(&mut agent, &Cancel::new()).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 5, "no survey and no second look at the adopted area");
    assert!(!request_text(&requests[0]).contains("Specify this area of an existing application: Order cancellation"));
    let now = state(&root);
    assert_eq!((now.status, now.count(AreaState::Adopted), now.areas.len()), (Status::Done, 2, 2));
    assert_eq!((now.decisions.len(), now.decisions[0].kind), (1, DecisionKind::Free));
    let names: Vec<String> = piton_dev::tools::Tools::new(&root).snapshot().declarations.keys().map(|k| crate::ledger::short(k).to_string()).collect();
    assert_eq!(names, ["Cancellation", "Refund"], "no declaration is there twice");
    assert!(outstanding(&root).is_empty());
    assert_eq!(application(&root), before);
    let coverage = crate::import::evidence::status(&now, Some(&agent.ctx.import.analysis(&root)));
    assert!(coverage.contains("Not cited yet: src/commands.rs accept") && coverage.contains("nothing counts as independently tested"), "{coverage}");

    // A change of one source file makes only its areas stale.
    let policy = std::fs::read_to_string(root.join("src/receipts.rs")).unwrap();
    std::fs::write(root.join("src/receipts.rs"), format!("{policy}\n// later\n")).unwrap();
    assert!(agent.ctx.import.refresh(&root).unwrap().is_empty(), "no area rests on the printer");
    let events = std::fs::read_to_string(root.join("src/policy.rs")).unwrap();
    std::fs::write(root.join("src/policy.rs"), format!("{events}\n// later\n")).unwrap();
    assert_eq!(agent.ctx.import.refresh(&root).unwrap().len(), 2);
    assert_eq!(state(&root).status, Status::Paused);
    let analysis = agent.ctx.import.analysis(&root);
    assert_eq!(analysis.reused, analysis.files.len() - 1, "only the file that changed is read again");
}

/// The user edits the source after the author read it.
#[tokio::test]
async fn stale_evidence_is_not_adopted() {
    let root = takeaway("stale");
    let file = root.join("src/policy.rs");
    let changed = std::fs::read_to_string(&file).unwrap().replace("= 90", "= 30");
    let target = file.clone();
    let steps = vec![
        update("s", json!({"action": "start", "subject": "cancellation"})),
        areas("a"),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        Step::Before(Box::new(move || std::fs::write(target, changed).unwrap()), Box::new(write("w", "Cancellation", CANCELLATION))),
        adopt("n", "cancellation", "Cancellation", CANCEL, Some("nothing")),
        update("b2", json!({"action": "begin", "area": "cancellation"})),
        Mock::text("The source changed."),
        Mock::text("I stop here."),
    ];
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "Import cancellation.", Answer::Once).await;
    assert!(result(&mock, "n").contains("src/policy.rs changed after you saw the evidence"), "{}", result(&mock, "n"));
    assert!(result(&mock, "b2").contains("GRACE_SECONDS: u64 = 30"));
    assert!(std::fs::read_to_string(&file).unwrap().contains("= 30"), "the edit of the user stays");
}

/// An author that gives no result for one area does not stop the others.
#[tokio::test]
async fn a_failed_area_keeps_its_reason() {
    let root = takeaway("failed");
    let mut steps = vec![areas("a"), Mock::text("Two areas.")];
    // Two turns, each with one reminder.
    steps.extend((0..4).map(|_| Mock::text("I cannot find it.")));
    steps.extend([write("w", "Cancellation", CANCELLATION), write("v", "Refund", REFUND), adopt("r", "refunds", "Refund", BACK, Some("nothing")), Mock::text("Refunds are in.")]);
    steps.extend([update("n", json!({"action": "finish"})), update("f", json!({"action": "finish", "text": "its area failed"})), Mock::text("Done.")]);
    let (mut agent, mock) = open(&root, steps);
    let (end, _) = drive(&mut agent, &Cancel::new()).await;
    assert_eq!(end, TurnEnd::Done, "{:?}", mock.requests.lock().unwrap().len());
    let now = state(&root);
    assert_eq!((now.area("cancellation").unwrap().state, now.area("refunds").unwrap().state), (AreaState::Failed, AreaState::Adopted));
    assert!(now.area("cancellation").unwrap().note.contains("without an adoption"));
    assert!(result(&mock, "n").contains("Cancellation"), "an earlier turn left it: {}", result(&mock, "n"));
    assert_eq!(now.accepted.values().collect::<Vec<_>>(), ["its area failed"]);
    assert!(outstanding(&root).is_empty(), "what nobody adopted is unconfirmed");
}

/// Each area gets knowledge for its own subject by both routes, and a
/// change of the shared guidance reaches both.
#[tokio::test]
async fn both_routes_select_the_knowledge_of_each_area() {
    for menu in [true, false] {
        let root = takeaway(&format!("guidance-{menu}"));
        crate::workflow::start_project(&root);
        std::fs::create_dir_all(root.join("spec/guidance")).unwrap();
        std::fs::write(root.join("spec/guidance/ledgers.pi"), "use @piton/guidance\n\nexport discipline RefundLedgers:\n    summary: Refund ledgers and how money goes back to a customer.\n    entries: [FeeOrder]\n\nexport guidance FeeOrder:\n    discipline: RefundLedgers\n    summary: The order of a fee and a refund in a refund ledger.\n    roles: [author]\n    knowledge: State whether the fee comes before or after the discount.\n").unwrap();
        let list = update("a", json!({"action": "areas", "areas": [
            {"id": "refunds", "title": "Refunds", "responsibility": "Computes what a customer gets back, with refund ledgers.", "technologies": ["refund ledgers"], "places": ["src/commands.rs#refund"]},
            {"id": "printer", "title": "Receipt printer", "responsibility": "Counts the jobs that wait.", "places": ["src/receipts.rs"], "after": ["refunds"]}]}));
        let steps = if menu {
            vec![list, Mock::text("ok"), update("x", json!({"action": "fail", "area": "refunds", "text": "a test"})), Mock::text("ok"), update("y", json!({"action": "fail", "area": "printer", "text": "a test"})), Mock::text("ok"), Mock::text("ok")]
        } else {
            vec![update("s", json!({"action": "start"})), list, update("b", json!({"action": "begin", "area": "refunds"})), update("x", json!({"action": "fail", "text": "a test"})), update("c", json!({"action": "begin", "area": "printer"})), update("y", json!({"action": "fail", "text": "a test"})), Mock::text("ok")]
        };
        let (mut agent, mock) = open(&root, steps);
        let end = if menu { drive(&mut agent, &Cancel::new()).await.0 } else { run(&mut agent, "Bring this project into Piton.", Answer::Once).await.0 };
        assert_eq!(end, TurnEnd::Done, "menu {menu}");
        let requests = mock.requests.lock().unwrap().clone();
        let first = |title: &str| requests.iter().position(|r| request_text(r).contains(&format!("Specify this area of an existing application: {title}"))).unwrap_or_else(|| panic!("menu {menu}: no area {title}"));
        let (refunds, printer) = (first("Refunds"), first("Receipt printer"));
        let has = |n: usize| request_text(&requests[n]).contains("State whether the fee comes before or after the discount");
        assert!(has(refunds), "menu {menu}: the knowledge of the area reached the request");
        assert!(!(0..refunds).any(has), "menu {menu}: not before the area");
        assert!(printer > refunds);
        // The author is the production author in each request.
        assert!(requests.iter().all(|r| r.system == requests[0].system && r.system.contains("Your role: the specification author")), "menu {menu}");
    }
}

/// A turn that a crash ended leaves no phantom work for the next session.
#[tokio::test]
async fn a_crash_leaves_no_phantom_work() {
    let root = takeaway("crash");
    let (mut agent, _) = open(&root, vec![Mock::text("hello")]);
    run(&mut agent, "Hello.", Answer::Once).await;
    drop(agent);
    let mut left = State::new(&root, false, "cancellation");
    left.obligations = Some(Default::default());
    left.save(&root).unwrap();
    std::fs::write(root.join("spec/Cancellation.pi"), CANCELLATION).unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./Cancellation export Cancellation\n").unwrap();
    assert_eq!(outstanding(&root), ["Cancellation"]);
    let (mut agent, _) = open(&root, vec![Mock::text("hello")]);
    run(&mut agent, "Hello again.", Answer::Once).await;
    assert!(outstanding(&root).is_empty());
    // The state of another project is never used.
    let other = takeaway("other");
    copy(&root.join(".piton/import"), &other.join(".piton/import"));
    assert!(State::load(&other).unwrap_err().contains("another project"));
}

// piton: ImportAdoption.adoption
#[tokio::test]
async fn a_declaration_without_adoption_is_named_before_the_end() {
    let root = takeaway("loose");
    let steps = vec![
        update("s", json!({"action": "start"})),
        update("a", json!({"action": "areas", "areas": [{"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"]}]})),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        write("w", "Cancellation", CANCELLATION),
        adopt("a1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        write("w2", "Refund", REFUND),
        update("f", json!({"action": "finish"})),
        Mock::text("Done."),
        // The harness asks one more time at the end of the turn.
        adopt("a2", "cancellation", "Refund", BACK, Some("nothing that an observer sees")),
        update("g", json!({"action": "finish"})),
        Mock::text("Now it is done."),
    ];
    let (mut agent, mock) = open(&root, steps);
    let (end, _) = run(&mut agent, "Import this project.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(result(&mock, "f").contains("nothing adopted these declarations of the import: Refund"), "{}", result(&mock, "f"));
    assert!(last(&root, "Refund").starts_with("adopted"), "{}", last(&root, "Refund"));
    assert!(outstanding(&root).is_empty());
    assert_eq!(state(&root).status, Status::Done);
    let _ = std::fs::remove_dir_all(&root);
}

// piton: ImportAdoption.fidelity
#[tokio::test]
async fn an_import_adds_no_link_to_the_source() {
    let root = takeaway("links");
    let linked = format!("{CANCELLATION}    implementation: src/policy.rs\n");
    let steps = vec![
        update("s", json!({"action": "start", "subject": "cancellation"})),
        update("a", json!({"action": "areas", "areas": [{"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"]}]})),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        write("w", "Cancellation", &linked),
        adopt("a1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        write("w2", "Cancellation", CANCELLATION),
        adopt("a2", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = open(&root, steps);
    let (end, _) = run(&mut agent, "Bring cancellation into Piton.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(result(&mock, "a1").contains("Remove Cancellation.implementation"), "{}", result(&mock, "a1"));
    assert!(last(&root, "Cancellation").starts_with("adopted"), "{}", result(&mock, "a2"));
    let _ = std::fs::remove_dir_all(&root);
}

// piton: ImportAdoption.adoption
/// A change of the links keeps an adoption. A change of the text in a later
/// turn takes it away, and no import ends with that in silence.
#[tokio::test]
async fn a_lost_adoption_is_found_in_a_later_turn() {
    let root = takeaway("lost");
    let one = json!({"action": "areas", "areas": [{"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"]}]});
    let linked = format!("{CANCELLATION}    implementation: src/policy.rs\n");
    let changed = CANCELLATION.replace("A customer can cancel", "Each customer can cancel");
    let file = root.join("spec/Cancellation.pi");
    let steps = vec![
        update("s", json!({"action": "start"})),
        update("a", one),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        write("w", "Cancellation", CANCELLATION),
        adopt("a1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        write("l", "Cancellation", &linked),
        Mock::text("Adopted."),
        // The next turn changes the text, and its author ignores the reminder.
        update("s2", json!({"action": "start"})),
        Step::Before(Box::new(move || std::fs::write(file, changed).unwrap()), Box::new(Mock::text("Changed."))),
        Mock::text("I stop here."),
        // A third turn cannot end the import.
        update("s3", json!({"action": "start"})),
        update("f", json!({"action": "finish"})),
        adopt("a2", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        update("g", json!({"action": "finish"})),
        Mock::text("Complete."),
    ];
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "Import this project.", Answer::Once).await;
    let now = state(&root);
    assert!(now.loose.is_empty() && now.areas[0].adopted.len() == 1, "{:?}", now.loose);
    assert!(last(&root, "Cancellation").starts_with("adopted"));
    run(&mut agent, "Go on.", Answer::Once).await;
    let now = state(&root);
    assert_eq!((now.loose.len(), now.reviewed), (1, false));
    assert!(now.line().contains("1 declaration without an adoption"), "{}", now.line());
    // A state of an earlier version does not know them. The ledger does.
    let mut old = now.clone();
    (old.loose, old.reviewed, old.status) = (Default::default(), true, Status::Done);
    agent.ctx.import.set(&root, old).unwrap();
    run(&mut agent, "Finish the import.", Answer::Once).await;
    assert!(result(&mock, "f").contains("nothing adopted these declarations of the import: Cancellation"), "{}", result(&mock, "f"));
    let now = state(&root);
    assert_eq!((now.status, now.loose.len(), now.areas[0].adopted.len()), (Status::Done, 0, 1), "{}", result(&mock, "a2"));
    let _ = std::fs::remove_dir_all(&root);
}

// piton: ImportQuestions.specification
#[tokio::test]
async fn an_open_question_is_in_the_specification() {
    let root = takeaway("undecided");
    let open_item = format!("{CANCELLATION}    undecided:\n        - Whether the kitchen hears of a cancellation. Until the decision, it does not.\n");
    let ask = |id: &str, weight: &str, text: &str, about: &[&str]| update(id, json!({"action": "question", "weight": weight, "text": text, "declarations": about}));
    let steps = vec![
        update("s", json!({"action": "start", "subject": "cancellation"})),
        areas("a"),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        ask("q0", "choice", "Which order?", &[]),
        ask("q1", "risk", "Must the kitchen hear of it?", &["Cancellation"]),
        write("w", "Cancellation", CANCELLATION),
        adopt("a1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        write("w2", "Cancellation", &open_item),
        adopt("a2", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        Mock::text("One risk is open."),
        // The answer takes the item out.
        update("d", json!({"action": "decide", "area": "cancellation", "question": "q2", "kind": "preserve", "text": "The kitchen hears nothing."})),
        Mock::tool("r", "read", json!({"path": "spec/Cancellation.pi"})),
        Mock::tool("e", "edit", json!({"changes": [{"op": "write", "path": "spec/Cancellation.pi", "content": format!("{open_item}    note: x\n")}]})),
        adopt("a3", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        write("w3", "Cancellation", CANCELLATION),
        adopt("a4", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        Mock::text("Decided."),
    ];
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "Import cancellation.", Answer::Once).await;
    assert!(result(&mock, "q0").contains("It names no declaration") && result(&mock, "q1").contains("list `undecided`"), "{}", result(&mock, "q1"));
    assert!(result(&mock, "a1").contains("q2 leaves a behaviour of Cancellation open"), "{}", result(&mock, "a1"));
    assert!(result(&mock, "a2").contains("Adopted in"), "{}", result(&mock, "a2"));
    let now = state(&root);
    assert_eq!(now.open_questions().iter().map(|q| q.id.as_str()).collect::<Vec<_>>(), ["q2", "q1"], "the risk is first");
    assert!(now.line().contains("2 open questions (1 risk)"), "{}", now.line());
    run(&mut agent, "The kitchen must hear nothing.", Answer::Once).await;
    assert!(result(&mock, "d").contains("out of `undecided` in Cancellation"), "{}", result(&mock, "d"));
    assert!(result(&mock, "a3").contains("the user answered q2"), "{}", result(&mock, "a3"));
    assert!(result(&mock, "a4").contains("Adopted in"), "{}", result(&mock, "a4"));
    let _ = std::fs::remove_dir_all(&root);
}

// piton: ImportAdoption.adoption
#[tokio::test]
async fn a_correction_stays_in_its_own_area() {
    let root = takeaway("home");
    let mut steps = vec![update("s", json!({"action": "start"})), areas("a"), update("b", json!({"action": "begin", "area": "cancellation"}))];
    steps.extend([write("w", "Cancellation", CANCELLATION), adopt("a1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees"))]);
    steps.extend([
        update("c", json!({"action": "begin", "area": "refunds"})),
        write("w2", "Cancellation", &CANCELLATION.replace("A customer can", "Each customer can")),
        adopt("a2", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        write("w3", "Refund", REFUND),
        Mock::tool("a3", "import_adopt", json!({"area": "refunds", "omitted": "nothing", "groups": [
            {"declarations": ["Refund"], "explanation": "x", "evidence": [{"path": "src/commands.rs", "symbol": "refund"}]},
            {"declarations": ["Cancellation"], "explanation": "x", "evidence": [{"path": "src/commands.rs", "symbol": "cancel"}]}]})),
        update("f", json!({"action": "finish"})),
        Mock::text("Complete."),
    ]);
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "Import this project.", Answer::Once).await;
    let now = state(&root);
    let of = |id: &str| now.area(id).unwrap().adopted.keys().map(|k| crate::ledger::short(k).to_string()).collect::<Vec<_>>();
    assert_eq!((of("cancellation"), of("refunds")), (vec!["Cancellation".to_string()], vec!["Refund".to_string()]), "{}", result(&mock, "a3"));
    assert_eq!(now.status, Status::Done);
    let _ = std::fs::remove_dir_all(&root);
}

/// The comparison checks covered code against the specification, imports
/// the code that nothing covers, and changes no code.
// piton: CodeComparison
#[tokio::test]
async fn a_comparison_checks_covered_code_and_imports_the_rest() {
    let root = takeaway("compare");
    // An earlier import gave Cancellation, and a test run confirmed it.
    let steps = vec![
        update("s", json!({"action": "start", "subject": "the order cancellation logic"})),
        update("a", json!({"action": "areas", "areas": [{"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"]}]})),
        update("b", json!({"action": "begin", "area": "cancellation"})),
        write("w", "Cancellation", CANCELLATION),
        adopt("a1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        Mock::text("Cancellation is in."),
    ];
    let (mut agent, _) = open(&root, steps);
    run(&mut agent, "Bring the order cancellation logic into Piton.", Answer::Once).await;
    drop(agent);
    let current = piton_dev::tools::Tools::new(&root).snapshot();
    let mut ledger = Ledger::load(&root).unwrap().unwrap();
    let key = current.declarations.keys().find(|k| crate::ledger::short(k) == "Cancellation").unwrap().clone();
    ledger.attempt(&[key], crate::ledger::Outcome::Implemented, "the tests passed");
    ledger.save().unwrap();
    // The user wrote Refund by hand, with another fee than the code.
    let refund = REFUND.replace("250 cents", "300 cents");
    std::fs::write(root.join("spec/Refund.pi"), &refund).unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./Cancellation export Cancellation\nfrom ./Refund export Refund\n").unwrap();
    // The policy changed since the import, so Cancellation is checked again.
    let policy = std::fs::read_to_string(root.join("src/policy.rs")).unwrap();
    std::fs::write(root.join("src/policy.rs"), format!("{policy}\n// later\n")).unwrap();
    let before = application(&root);

    const RECEIPT: &str = "export anchor Receipts:\n    description: The kitchen printer keeps receipts that wait, and it can drop one.\n";
    let steps = vec![
        update("v", json!({"action": "areas", "areas": [
            {"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"], "covers": ["Cancellation"]},
            {"id": "refunds", "title": "Refunds", "responsibility": "Computes what a customer gets back.", "places": ["src/commands.rs#refund", "src/policy.rs#refund_amount"], "covers": ["Refund"]},
            {"id": "receipts", "title": "Receipts", "responsibility": "Keeps the receipts that wait for the printer.", "places": ["src/receipts.rs#Printer"]},
            {"id": "ghost", "title": "Ghost", "responsibility": "x", "places": ["src/receipts.rs"], "covers": ["NoSuchDeclaration"]}]})),
        update("v2", json!({"action": "areas", "areas": [
            {"id": "cancellation", "title": "Order cancellation", "responsibility": "Decides until when a customer can cancel an order.", "places": ["src/commands.rs#cancel", "src/policy.rs#may_cancel"], "covers": ["Cancellation"]},
            {"id": "refunds", "title": "Refunds", "responsibility": "Computes what a customer gets back.", "places": ["src/commands.rs#refund", "src/policy.rs#refund_amount"], "covers": ["Refund"]},
            {"id": "receipts", "title": "Receipts", "responsibility": "Keeps the receipts that wait for the printer.", "places": ["src/receipts.rs#Printer"]}]})),
        Mock::text("Two areas are covered and one is not."),
        adopt("c1", "cancellation", "Cancellation", CANCEL, Some("nothing that an observer sees")),
        Mock::text("Cancellation agrees."),
        // piton: CodeComparison.check
        update("q0", json!({"action": "question", "weight": "defect", "text": "The fee differs.", "evidence": "src/policy.rs refund_amount"})),
        update("q00", json!({"action": "question", "weight": "defect", "text": "The fee differs.", "declarations": ["NoSuchDeclaration"], "evidence": "src/policy.rs refund_amount"})),
        update("q", json!({"action": "question", "weight": "defect", "text": "The specification keeps 300 cents after an acceptance, and the code keeps 250.", "declarations": ["Refund"], "evidence": "src/policy.rs refund_amount"})),
        adopt("r1", "refunds", "Refund", BACK, Some("nothing that an observer sees")),
        Mock::text("Refund differs."),
        Mock::tools(&[
            ("p1", "read", json!({"path": "spec/index.pi"})),
            ("p2", "edit", json!({"changes": [{"op": "write", "path": "spec/Receipts.pi", "content": RECEIPT}, {"op": "write", "path": "spec/index.pi", "content": "from ./Cancellation export Cancellation\nfrom ./Refund export Refund\nfrom ./Receipts export Receipts\n"}]})),
        ]),
        adopt("p3", "receipts", "Receipts", &[("src/receipts.rs", "Printer")], Some("the count text, which only the kitchen sees")),
        Mock::text("Receipts are in."),
    ];
    let (mut agent, mock) = open(&root, steps);
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let end = agent.run_import(true, &Cancel::new(), &sender, &Fixed(Answer::Once)).await;
    drop(sender);
    let mut events = Vec::new();
    while let Some(event) = receiver.recv().await {
        events.push(event);
    }
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    let survey = request_text(&requests[0]);
    assert!(survey.contains("covers") || survey.contains("already describe"), "the survey asks for the cover: {survey}");
    assert!(survey.contains("spec/Refund.pi: Refund"), "the survey lists the declarations: {survey}");
    assert!(result(&mock, "v").contains("covers `NoSuchDeclaration`, and there is no such declaration"), "{}", result(&mock, "v"));
    assert!(request_text(&requests[3]).contains("Compare this area of the application with the declarations that describe it: Order cancellation"));
    assert!(result(&mock, "c1").contains("Compared Order cancellation: the code agrees with Cancellation"), "{}", result(&mock, "c1"));
    assert!(result(&mock, "q0").contains("Give them in `declarations`"), "{}", result(&mock, "q0"));
    assert!(result(&mock, "q00").contains("no declaration of the specification: NoSuchDeclaration"), "{}", result(&mock, "q00"));
    assert!(result(&mock, "q").contains("Leave the declaration as it is"), "{}", result(&mock, "q"));
    assert!(result(&mock, "r1").contains("No declaration agrees with the code yet"), "{}", result(&mock, "r1"));
    assert!(result(&mock, "p3").contains("Adopted in Receipts"), "{}", result(&mock, "p3"));

    let now = state(&root);
    assert!(now.compare && now.surveyed && now.status == Status::Done);
    assert_eq!(now.areas.iter().map(|a| (a.id.as_str(), a.shown())).collect::<Vec<_>>(), [("cancellation", "checked"), ("refunds", "checked"), ("receipts", "adopted")]);
    assert!(now.questions.iter().any(|q| q.difference && q.answer.is_none()));
    // The specification is the authority, and the comparison changes no code.
    assert_eq!(std::fs::read_to_string(root.join("spec/Refund.pi")).unwrap(), refund);
    assert_eq!(application(&root), before);
    assert_eq!(last(&root, "Cancellation"), "implemented (the tests passed)", "the record of the tests stays");
    assert_eq!(outstanding(&root), ["Refund"], "the code must still change for Refund");
    let report = events.iter().find_map(|e| match e {
        AgentEvent::Notice(t) if t.starts_with("The comparison of the code") => Some(t.clone()),
        _ => None,
    });
    let report = report.unwrap_or_else(|| panic!("no report: {events:?}"));
    for part in ["Checked 2 of 2 covered areas, and imported 1 of 1 uncovered areas", "agrees with 1 declarations: Cancellation", "did not cover: Receipts", "Difference q1 (Refund)", "Build gives the differences to a coding agent"] {
        assert!(report.contains(part), "{part}: {report}");
    }
    drop(agent);

    // piton: CodeComparison.handoff
    // The build tells a coding agent what the code does wrong.
    let built = crate::handover::prepare(&root).unwrap();
    assert!(built.prompt.contains("found that the code does not do what these declarations say") && built.prompt.contains("- `Refund` in spec/Refund.pi: The specification keeps 300 cents"), "{}", built.prompt);
    assert_eq!(built.about, "The whole specification and 1 difference from the code");
    // piton: BuildHandoff.destinations
    let only = built.clone().switch();
    assert!(only.only && only.about == "Only the 1 difference from the code", "{}", only.about);
    assert!(only.prompt.contains("for these differences alone") && only.prompt.contains("- `Refund` in spec/Refund.pi: The specification keeps 300 cents"), "{}", only.prompt);
    assert_eq!(only.build.as_ref().unwrap().keys.iter().map(|k| crate::ledger::short(k)).collect::<Vec<_>>(), ["Refund"], "its record takes only the differences");
    let back = only.switch();
    assert!(!back.only && back.prompt == built.prompt && back.other.is_some());

    // The user decides that the specification is right. The author hears of
    // the difference and of the way to a coding agent.
    // The decision names no declarations: the question names them.
    let steps = vec![
        update("d", json!({"action": "decide", "question": "q1", "kind": "change", "text": "The specification is right: 300 cents."})),
        adopt("r2", "refunds", "Refund", BACK, Some("nothing that an observer sees")),
        Mock::text("Recorded."),
        Mock::text("Noted."),
    ];
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "The spec is right about the fee.", Answer::Once).await;
    assert!(result(&mock, "d").contains("The specification is right. Leave the declarations as they are"), "{}", result(&mock, "d"));
    assert!(result(&mock, "r2").contains("No declaration agrees with the code yet"), "{}", result(&mock, "r2"));
    let q = state(&root).questions[0].clone();
    assert!(q.fix && q.pending());
    assert!(state(&root).decisions.iter().any(|d| d.declarations == ["Refund"]), "the decision takes the declarations of the question");
    assert_eq!(outstanding(&root), ["Refund"], "the adoption leaves Refund outstanding");
    run(&mut agent, "What is left?", Answer::Once).await;
    let asked = request_text(mock.requests.lock().unwrap().last().unwrap());
    assert!(asked.contains("Differences of the code from the specification") && asked.contains("Build in the Implementation menu"), "{asked}");
    assert!(crate::handover::prepare(&root).unwrap().prompt.contains("`Refund` in spec/Refund.pi"));

    // An implementation fixes the code: the difference ends, also when the
    // build is in the same second as the difference.
    let current = piton_dev::tools::Tools::new(&root).snapshot();
    let mut ledger = Ledger::load(&root).unwrap().unwrap();
    let key = current.declarations.keys().find(|k| crate::ledger::short(k) == "Refund").unwrap().clone();
    ledger.attempt(&[key.clone()], crate::ledger::Outcome::Implemented, "the user recorded the build by claude");
    ledger.save().unwrap();
    let mut now = state(&root);
    now.questions[0].at = ledger.last(&key).unwrap().at.clone();
    now.save(&root).unwrap();
    agent.ctx.import.set(&root, now).unwrap();
    assert!(!crate::handover::prepare(&root).unwrap().prompt.contains("found that the code does not do"), "the prompt drops it at once");
    assert_eq!(agent.ctx.import.settle_differences(&root), ["q1"]);
    let q = state(&root).questions[0].clone();
    assert!(!q.pending() && q.fixed.contains("the code was changed: the user recorded the build by claude"), "{q:?}");
    let report = crate::import::compare::report(&state(&root), None);
    assert!(report.contains("1 earlier differences are fixed") && report.contains("No difference with the code is open"), "{report}");
    assert!(state(&root).wanted_changes().is_empty(), "a fixed difference wants no change");
    assert!(state(&root).differs(&key).is_none(), "a fixed difference does not keep the declaration from an adoption");
    let _ = std::fs::remove_dir_all(&root);
}

/// The user asks for a comparison in the conversation.
// piton: CodeComparison.routes
#[tokio::test]
async fn the_conversation_starts_a_comparison() {
    let root = takeaway("compare-chat");
    crate::workflow::start_project(&root);
    std::fs::write(root.join("spec/Cancellation.pi"), CANCELLATION).unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./Cancellation export Cancellation\n").unwrap();
    let steps = vec![update("s", json!({"action": "start", "compare": true})), Mock::text("The survey comes next.")];
    let (mut agent, mock) = open(&root, steps);
    run(&mut agent, "Compare the code with the spec.", Answer::Once).await;
    let started = result(&mock, "s");
    assert!(started.contains("the user wants to know where they differ") && started.contains("spec/Cancellation.pi: Cancellation"), "{started}");
    let now = state(&root);
    assert!(now.compare && !now.surveyed && now.existing.iter().any(|k| k.ends_with("#Cancellation")));
    let _ = std::fs::remove_dir_all(&root);
}
