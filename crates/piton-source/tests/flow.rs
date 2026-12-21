//! Slices of a real project with several modules.

use std::path::{Path, PathBuf};

use piton_source::flow::{Certainty, Project};
use piton_source::scip::Semantic;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../piton-chat-core/fixtures/takeaway")
}

fn files() -> Vec<String> {
    ["commands", "events", "lib", "main", "order", "policy", "receipts", "store"].iter().map(|f| format!("src/{f}.rs")).chain(["tests/flow.rs".to_string()]).collect()
}

fn line(file: &str, text: &str) -> usize {
    std::fs::read_to_string(fixture().join(file)).unwrap().lines().position(|l| l.contains(text)).unwrap() + 1
}

#[test]
fn a_backward_slice_finds_the_guard_in_another_file() {
    let project = Project::read(&fixture(), &files(), None);
    let slice = project.backward("src/commands.rs", line("src/commands.rs", "\"cancelled\", id")).unwrap();
    let text = slice.render();
    assert!(slice.steps.iter().any(|s| s.file == "src/policy.rs" && s.text.contains("GRACE_SECONDS")), "{text}");
    assert!(slice.steps.iter().any(|s| s.text.contains("const GRACE_SECONDS: u64 = 90")), "{text}");
    assert!(slice.steps.iter().any(|s| s.file == "src/commands.rs" && s.text.contains("may_cancel") && s.why.contains("earlier exit")), "{text}");
    // The place where the value that the guard reads gets its value.
    assert!(slice.holds("order.accepted_at = at"), "{text}");
    // The printer has a method with the same name and no part in this.
    assert!(!slice.steps.iter().any(|s| s.file == "src/receipts.rs"), "{text}");
    assert!(!slice.holds("letters and digits") && !slice.holds("refund_amount"), "unrelated rules stay out: {text}");
}

#[test]
fn a_forward_slice_finds_what_an_observer_sees() {
    let project = Project::read(&fixture(), &files(), None);
    let slice = project.forward("src/policy.rs", line("src/policy.rs", "const GRACE_SECONDS")).unwrap();
    let text = slice.render();
    assert!(slice.steps.iter().any(|s| s.file == "src/commands.rs" && s.outcome.as_deref() == Some("error") && s.text.contains("too late to cancel")), "{text}");
    assert!(!slice.steps.iter().any(|s| s.file == "src/receipts.rs"), "{text}");
    // An input goes through the store into the file.
    let slice = project.forward("src/commands.rs", line("src/commands.rs", "fn cancel(")).unwrap();
    assert!(slice.steps.iter().any(|s| s.within == "Store::load" || s.file == "src/policy.rs"), "{}", slice.render());
}

#[test]
fn an_edge_says_how_sure_it_is() {
    let root = small(
        "edges",
        "pub trait Sink { fn put(&self, n: u32); }\npub struct A;\npub struct B;\nimpl Sink for A { fn put(&self, n: u32) { println!(\"{n}\"); } }\nimpl Sink for B { fn put(&self, _n: u32) {} }\npub fn give(sink: &dyn Sink, then: impl Fn(u32)) {\n    sink.put(1);\n    then(2);\n    made!(3);\n}\n",
    );
    let project = Project::read(&root, &["src/lib.rs".into()], None);
    let calls = project.calls(project.find("give")[0]);
    assert_eq!(calls[0].1.certainty, Certainty::Ambiguous, "{calls:?}");
    assert_eq!(calls[0].1.targets.len(), 2);
    assert_eq!(calls[1].1.certainty, Certainty::Unresolved);
    let slice = project.forward("src/lib.rs", 7).unwrap();
    assert!(slice.boundaries.iter().any(|b| b.contains("several targets")), "{slice:?}");
    assert!(slice.method.contains("no compiler index"));
}

/// A crate with one file.
fn small(name: &str, text: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("piton-flow-{name}-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    std::fs::write(root.join("src/lib.rs"), text).unwrap();
    root
}

#[test]
fn a_semantic_index_resolves_what_the_source_does_not_state() {
    // The type comes from a macro, so the source alone does not give it.
    let root = small("semantic", "pub struct A;\nimpl A { pub fn put(&self) {} }\npub struct B;\nimpl B { pub fn put(&self) {} }\npub fn give() {\n    let s = made!();\n    s.put();\n}\n");
    let give = |p: &Project| p.calls(p.find("give")[0])[0].1.clone();
    let bare = Project::read(&root, &["src/lib.rs".into()], None);
    assert_eq!((give(&bare).certainty, give(&bare).targets.len()), (Certainty::Ambiguous, 2));
    fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
        [&[number << 3 | 2, bytes.len() as u8][..], bytes].concat()
    }
    let place = |line: u8, column: u8, role: u8| field(2, &[field(1, &[line, column, column + 3]), field(2, b"x B#put()."), vec![24, role]].concat());
    let index = Semantic::parse(&field(2, &[field(1, b"src/lib.rs"), place(3, 16, 1), place(6, 6, 0)].concat())).unwrap();
    let full = Project::read(&root, &["src/lib.rs".into()], Some(index));
    let edge = give(&full);
    assert_eq!(edge.certainty, Certainty::Resolved);
    assert_eq!(full.functions[edge.targets[0]].line, 4);
}
