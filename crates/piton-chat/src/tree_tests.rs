//! The knowledge tree: its bounds at any size, its sources, its freshness,
//! and its delivery to each role.
//!
//! piton: KnowledgeTree

#![cfg(test)]

use std::path::Path;

use serde_json::json;

use crate::expertise_tests::asking;
use crate::guidance::Library;
use crate::knowledge_tests::rust_project;
use crate::permissions::Answer;
use crate::provider::mock::Mock;
use crate::renewal_tests::write;
use crate::tests::{request_text, run};
use crate::tools::ToolContext;
use crate::tree::{self, Found, Source, BRANCH, MAP};

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A project with something in each source.
fn project(name: &str) -> std::path::PathBuf {
    let root = rust_project(name);
    put(&root, "spec/app.pi", "export anchor Orders:\n    description: Orders of the shop and how they change.\n    refund: A refund returns the whole amount within five days.\n");
    put(&root, "src/billing/refund.rs", "//! Returns money to a customer.\n\n// piton: Orders.refund\npub struct Refund;\n\npub fn issue_refund() {}\n");
    put(&root, "src/billing/mod.rs", "//! Everything about invoices and money.\n\npub mod refund;\n");
    put(&root, "docs/deploy.md", "# Deployment\n\nHow a release reaches the servers.\n\n## Rollback\n\nUse the old tag.\n");
    put(&root, ".agents/skills/release-notes/SKILL.md", "---\nname: release-notes\ndescription: Writes the notes of a release.\n---\n\nList each change.\n");
    root
}

fn context(root: &Path) -> std::sync::Arc<ToolContext> {
    asking(root, "auto", vec![]).0.ctx.clone()
}

// piton: KnowledgeTree.limits
/// The views keep their bounds with 500, 5,000 and 50,000 entries. The
/// search finds one entry, and each entry is reachable from the map.
#[test]
fn the_tree_scales() {
    const SUBJECTS: [&str; 10] = ["tides", "glaciers", "looms", "violins", "kilns", "orchards", "harbours", "comets", "bridges", "bees"];
    let mut seed = Library::bundled().unwrap();
    seed.activate();
    let model = seed.entries.iter().find(|e| e.name == "OwnershipChoices").unwrap().clone();
    let mut sizes = Vec::new();
    for count in [500, 5_000, 50_000] {
        let mut library = seed.clone();
        library.entries.retain(|e| e.level == "discipline" || e.name == "KnowledgeAreas");
        for n in 0..count {
            let subject = SUBJECTS[n % 10];
            let mut entry = model.clone();
            entry.name = format!("Entry{n}");
            entry.summary = format!("How {subject} behave in case number{n} of group{}.", n / 10 % 100);
            entry.text = format!("Work with {subject} and measure them.");
            entry.discipline = ["RustEngineering", "Geometry", "VisualDesign", "DataStorage"].get(n % 4).map(|d| d.to_string());
            library.entries.push(entry);
        }
        let started = std::time::Instant::now();
        let tree = tree::of_library(&library);
        let built = started.elapsed();
        assert!(tree.len() >= count);
        let map = tree.map();
        assert!(map.lines().count() <= MAP, "{count}: {} lines", map.lines().count());
        // A walk that opens each branch reaches each entry.
        let (mut waiting, mut seen, mut widest) = (vec!["knowledge".to_string()], std::collections::BTreeSet::new(), 0);
        let mut branches = std::collections::BTreeSet::new();
        while let Some(id) = waiting.pop() {
            if !branches.insert(id.clone()) {
                continue;
            }
            let text = tree.contents(&id).unwrap();
            widest = widest.max(text.lines().count() - 1);
            for line in text.lines().skip(1).map(str::trim_start) {
                match line.split_once(' ').unwrap() {
                    ("+", rest) => waiting.push(rest.split(" (").next().unwrap().into()),
                    (_, rest) => {
                        seen.insert(rest.split(": ").next().unwrap().to_string());
                    }
                }
            }
        }
        assert!(widest <= BRANCH, "{count}: {widest}");
        assert!(seen.len() >= count, "{count}: {} reachable", seen.len());
        let started = std::time::Instant::now();
        let wanted = count / 2 + 7;
        let question = format!("What do we know about {} in case number{wanted}?", SUBJECTS[wanted % 10]);
        let hits = tree.search(&question, 24, 24);
        let searched = started.elapsed();
        assert_eq!(hits[0].id, format!("Entry{wanted}"));
        eprintln!("SCALE {count}: build {built:?}, search {searched:?}, map {} lines {} bytes, widest branch {widest}", map.lines().count(), map.len());
        sizes.push(map.len());
    }
    assert!(sizes[2] < sizes[0] * 2, "the map does not grow with the library: {sizes:?}");
}

// piton: KnowledgeTree.nodes
/// Each bundled branch has a written sentence, and each listed entry of the
/// library has a place below the map.
#[test]
fn each_bundled_branch_says_what_it_holds() {
    let mut library = Library::bundled().unwrap();
    library.activate();
    let tree = tree::of_library(&library);
    if let Ok(path) = std::env::var("PITON_LIST") {
        std::fs::write(path, tree.map()).unwrap();
    }
    assert_eq!(tree.undescribed(), Vec::<&str>::new());
    for entry in library.entries.iter().filter(|e| e.listed()) {
        assert!(entry.summary.split_whitespace().count() >= if entry.origin == crate::reference::ORIGIN { 2 } else { 4 }, "{}: {:?}", entry.name, entry.summary);
        assert!(matches!(tree.get(&entry.name), Some(Found::Item(_))), "{}", entry.name);
    }
    for discipline in library.entries.iter().filter(|e| e.level == "discipline") {
        assert!(discipline.within.as_ref().is_none_or(|w| library.get(w).is_some()), "{}", discipline.name);
    }
    // Without activation, the entries stay visible.
    library.settings.activation = false;
    library.activate();
    assert!(tree::of_library(&library).items().any(|i| i.excluded), "entries of an inactive package stay visible");
}

// piton: KnowledgeTree.sources
// piton: KnowledgeTree.delivery
/// Each source is in the tree, the search finds its items, and each item
/// comes in the form of its source.
#[test]
fn each_source_has_items() {
    let ctx = context(&project("tree-sources"));
    let tree = tree::now(&ctx);
    for (id, source, inside) in [
        ("project/Orders", Source::Specification, "five days"),
        ("src/billing/refund.rs", Source::Code, "issue_refund"),
        ("docs/deploy.md", Source::Document, "Use the old tag"),
        ("skill/release-notes", Source::Skill, "List each change"),
    ] {
        let Some(Found::Item(item)) = tree.get(id) else { panic!("{id} is missing:\n{}", tree.map()) };
        assert_eq!(item.source, source, "{id}");
        let reading = crate::deliver::read(&ctx, item, 2_000).unwrap();
        assert!(reading.text.contains(inside), "{id}: {}", reading.text);
    }
    let Some(Found::Item(code)) = tree.get("src/billing/refund.rs") else { panic!() };
    assert!(code.sentence.contains("Returns money") && code.sentence.contains("Implements Orders"), "{}", code.sentence);
    assert!(tree.contents("src/billing").unwrap().contains("Everything about invoices"));
    let top: Vec<String> = tree.search("how does a refund work", 10, 10).iter().map(|m| m.id.to_string()).collect();
    assert!(top.contains(&"project/Orders".into()) && top.contains(&"src/billing/refund.rs".into()), "{top:?}");
}

// piton: KnowledgeTree.freshness
/// A change reads only the changed file, and no change gives the same tree.
#[test]
fn only_a_change_is_read_again() {
    let root = project("tree-fresh");
    let ctx = context(&root);
    let first = tree::now(&ctx);
    let again = tree::now(&ctx);
    assert!(std::sync::Arc::ptr_eq(&first, &again) && ctx.tree.files_read() == 0);
    put(&root, "src/billing/refund.rs", "//! Returns money to a customer.\npub fn partial_refund_now() {}\n");
    let next = tree::now(&ctx);
    assert_eq!(ctx.tree.files_read(), 1);
    assert!(matches!(next.get("src/billing/refund.rs"), Some(Found::Item(i)) if i.sentence.contains("partial_refund_now")));
    std::fs::remove_file(root.join("docs/deploy.md")).unwrap();
    put(&root, "spec/app.pi", "export anchor Invoices:\n    description: The invoices of the shop.\n");
    let next = tree::now(&ctx);
    assert!(next.get("docs/deploy.md").is_none() && next.get("project/Orders").is_none() && next.get("project/Invoices").is_some());
}

// piton: KnowledgeTree.sources
/// A file that the settings deny is not in the tree.
#[test]
fn a_denied_file_is_not_in_the_tree() {
    let root = project("tree-denied");
    put(&root, "src/private/keys.rs", "pub fn hidden_key() {}\n");
    let mut ctx = crate::setup::tool_context(&root, &asking(&root, "auto", vec![]).0.config);
    ctx.deny_read.push("src/private/**".into());
    let tree = tree::now(&ctx);
    assert!(tree.get("src/private/keys.rs").is_none() && tree.get("src/billing/refund.rs").is_some());
}

// piton: KnowledgeTree.roles
/// The author gets what the message needs, and the implementer and the
/// reviewer get what the handoff needs, from one selection.
#[tokio::test]
async fn each_role_gets_the_items_of_its_work() {
    let root = project("tree-roles");
    let changed = "export anchor Orders:\n    description: Orders of the shop and how they change.\n    refund: A refund returns the whole amount within three days.\n";
    let steps = vec![
        Mock::text(r#"{"primary": [{"id": "project/Orders", "reason": "the rule"}, {"id": "src/billing/refund.rs", "reason": "the code"}]}"#),
        Mock::tool("a0", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("r0", "read", json!({"path": "spec/app.pi"})),
        Mock::tool("a1", "edit", write("spec/app.pi", changed)),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/main.rs", "// piton: Orders\nfn main() {}\n")),
        Mock::done("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "Fine.", "findings": []})),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = asking(&root, "auto", steps);
    mock.handoffs.lock().unwrap().push_back(r#"{"primary": [{"id": "docs/deploy.md", "reason": "x"}, {"id": "src/billing/mod.rs", "reason": "x"}]}"#.into());
    run(&mut agent, "A refund must take three days.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    eprintln!("RESULTS {:#?}", crate::tests::results(&agent));
    let text = |role: &str| request_text(requests.iter().skip(1).find(|r| crate::knowledge_tests::role_of(r) == role).unwrap_or_else(|| panic!("no {role}")));
    let author = text("author");
    assert!(author.contains("## project/Orders (whole)") && author.contains("five days") && author.contains("issue_refund"), "{author}");
    for role in ["implementer", "reviewer"] {
        let sent = text(role);
        assert!(sent.contains("## docs/deploy.md (whole)") && sent.contains("## src/billing/mod.rs (whole)"), "{role}: {sent}");
    }
}

// piton: InstructionLibrary.tools
/// The two tools find and read any name of the tree.
#[tokio::test]
async fn the_tools_read_the_whole_tree() {
    let root = project("tree-tools");
    let steps = vec![
        Mock::text(r#"{"primary": []}"#),
        Mock::tool("g1", "guidance_search", json!({"query": "refund money"})),
        Mock::tool("g2", "guidance_query", json!({"name": "project/Orders"})),
        Mock::tool("g3", "guidance_query", json!({"name": "src/billing"})),
        Mock::tool("g4", "guidance_query", json!({"name": "EngineeringPractice"})),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = asking(&root, "auto", steps);
    run(&mut agent, "How do refunds work?", Answer::Once).await;
    let sent = request_text(mock.requests.lock().unwrap().last().unwrap());
    for wanted in ["- project/Orders: ", "five days", "- src/billing/refund.rs: ", "+ Verification ("] {
        assert!(sent.contains(wanted), "{wanted}: {sent}");
    }
}

// piton: KnowledgeTree.delivery
/// A short file comes whole and counts as read, and a long one comes as
/// its outline and does not.
#[test]
fn a_short_file_comes_whole() {
    let root = project("tree-whole");
    let long: String = (0..400).map(|n| format!("/// Does step {n} of the long work.\npub fn step_{n}() {{\n    println!(\"step {n}\");\n}}\n\n")).collect();
    put(&root, "src/long.rs", &long);
    let ctx = context(&root);
    let tree = tree::now(&ctx);
    let choice = |id: &str| crate::selector::Choice { id: id.into(), name: id.into(), reason: String::new() };
    let found = crate::selector::Discovery { project: vec![choice("src/billing/refund.rs"), choice("src/long.rs")], ..Default::default() };
    let text = crate::deliver::block(&ctx, &tree, &found, &Default::default()).unwrap();
    assert!(text.contains("## src/billing/refund.rs (whole)") && text.contains("## src/long.rs (outline"), "{text}");
    assert!(text.len() < 14_000, "{}", text.len());
    let seen = ctx.seen.lock().unwrap();
    assert!(seen.keys().any(|p| p.ends_with("refund.rs")) && !seen.keys().any(|p| p.ends_with("long.rs")));
}
