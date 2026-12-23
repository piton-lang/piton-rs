use std::path::{Path, PathBuf};
use std::process::Command;

use piton_query::diff::Status;
use piton_query::Model;
use serde_json::json;

use crate::baseline::{Baseline, Health, Scope};
use crate::revision::{self, Source};
use crate::tools::Tools;
use crate::Workspace;

const MATERIALS: &str = "\
export anchor Material:
    appearance: Opaque and matte.
    implementation: src/material.rs

export anchor GlassMaterial extends Material:
    appearance: Clear, with refraction.
    refraction: 1.5
    implementation:
        - src/glass.rs#GlassMaterial
        - src/missing.rs
    verification: tests/glass.rs

export anchor GlassButton extends GlassMaterial:
    label: Press

export anchor Panel:
    child: {GlassButton}
";

fn project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("piton-dev-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("spec")).unwrap();
    // The real path: a temporary directory can be behind a link, as on macOS.
    let root = piton_core::paths::canonicalize(&root).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("tests")).unwrap();
    std::fs::write(root.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./materials export *\n").unwrap();
    std::fs::write(root.join("spec/materials.pi"), MATERIALS).unwrap();
    std::fs::write(root.join("src/material.rs"), "pub struct Material;\n").unwrap();
    std::fs::write(root.join("src/glass.rs"), "pub struct GlassMaterial {\n    pub n: f32,\n}\n").unwrap();
    std::fs::write(root.join("tests/glass.rs"), "#[test]\nfn refracts() {}\n").unwrap();
    root
}

fn edit(root: &Path, from: &str, to: &str) {
    let path = root.join("spec/materials.pi");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from));
    std::fs::write(&path, text.replace(from, to)).unwrap();
}

#[test]
fn associations_follow_inheritance_and_report_problems() {
    let root = project("assoc");
    let workspace = Workspace::open(&root);
    let compilation = workspace.compile();
    let model = Model::new(&compilation);
    let index = piton_source::index::Index::new(&workspace.root);
    let Some(piton_query::Decl::Anchor(button)) = model.decl_by_key("spec/materials.pi#GlassButton") else {
        panic!("no GlassButton")
    };
    let found = crate::associations::of_anchor(&model, button, &workspace.root, Some(&index));
    let targets: Vec<&str> = found.iter().map(|a| a.target.as_str()).collect();
    assert_eq!(targets, ["src/glass.rs#GlassMaterial", "src/missing.rs", "tests/glass.rs"]);
    assert!(found.iter().all(|a| a.inherited));
    assert_eq!(found[0].symbol_found, Some(true));
    assert_eq!(found[0].symbol_lines, Some((1, 3)));

    // The reverse lookup finds the writer and each inheritor.
    let users: Vec<String> = crate::associations::of_file(&model, &workspace.root, "src/glass.rs")
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(users, ["spec/materials.pi#GlassMaterial", "spec/materials.pi#GlassButton"]);

    let problems = crate::associations::problems(&model, &workspace.root, Some(&index));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].message.contains("src/missing.rs"));
    assert_eq!(problems[0].key, "spec/materials.pi#GlassMaterial");
}

#[test]
fn baseline_tracks_partial_and_stale_acknowledgement() {
    let root = project("baseline");
    let workspace = Workspace::open(&root);
    let snapshot = |w: &Workspace| Model::new(&w.compile()).project_snapshot();

    let mut baseline = Baseline::new(Scope::default());
    let report = baseline.report(&snapshot(&workspace), &Health::default());
    assert_eq!(report.outstanding.len(), 4);
    assert!(report.outstanding.iter().all(|o| o.status == Status::Added));

    // Acknowledge all.
    let current = snapshot(&workspace);
    let all: Vec<(String, Option<String>)> = current.declarations.keys().map(|k| (k.clone(), None)).collect();
    baseline.acknowledge(&current, &all, None, &Health::default()).unwrap();
    baseline.save(&root).unwrap();
    let mut baseline = Baseline::load(&root).unwrap().unwrap();
    assert!(baseline.report(&snapshot(&workspace), &Health::default()).outstanding.is_empty());

    // A change to a base: the base is modified, the descendants and the
    // embedding panel are affected.
    edit(&root, "refraction: 1.5", "refraction: 1.7");
    let current = snapshot(&workspace);
    let report = baseline.report(&current, &Health::default());
    let states: Vec<(String, Status)> = report.outstanding.iter().map(|o| (o.key.clone(), o.status)).collect();
    assert_eq!(
        states,
        [
            ("spec/materials.pi#GlassButton".to_string(), Status::Affected),
            ("spec/materials.pi#GlassMaterial".to_string(), Status::Modified),
            ("spec/materials.pi#Panel".to_string(), Status::Affected),
        ]
    );
    let glass = report.outstanding.iter().find(|o| o.key.ends_with("#GlassMaterial")).unwrap().fingerprint.clone();

    // A stale fingerprint is refused, and nothing changes.
    let stale = vec![
        ("spec/materials.pi#GlassMaterial".to_string(), Some(glass.clone())),
        ("spec/materials.pi#Panel".to_string(), Some("0000000000000000".to_string())),
    ];
    let error = baseline.acknowledge(&current, &stale, None, &Health::default()).unwrap_err();
    assert!(error.contains("changed after you looked"), "{error}");
    assert_eq!(baseline.report(&current, &Health::default()).outstanding.len(), 3);

    // A partial acknowledgement leaves the rest outstanding.
    baseline
        .acknowledge(&current, &[("spec/materials.pi#GlassMaterial".to_string(), Some(glass))], Some("abc".into()), &Health::default())
        .unwrap();
    let left: Vec<String> = baseline.report(&current, &Health::default()).outstanding.into_iter().map(|o| o.key).collect();
    assert_eq!(left, ["spec/materials.pi#GlassButton", "spec/materials.pi#Panel"]);

    // A removal stays outstanding until someone acknowledges it.
    edit(&root, "export anchor Panel:\n    child: {GlassButton}\n", "");
    let current = snapshot(&workspace);
    let report = baseline.report(&current, &Health::default());
    assert!(report.outstanding.iter().any(|o| o.key.ends_with("#Panel") && o.status == Status::Removed));
    let done = baseline.acknowledge(&current, &[("spec/materials.pi#Panel".to_string(), None)], None, &Health::default()).unwrap();
    assert_eq!(done, ["spec/materials.pi#Panel (removal)"]);
    assert!(!baseline.declarations.contains_key("spec/materials.pi#Panel"));
}

// piton: Diff.start
/// The default comparison needs no repository and no commit.
#[test]
fn the_default_diff_works_without_git() {
    let root = project("no-git");
    let tools = Tools::new(&root);
    let all = |text: String| assert!(text.contains("GlassButton") && text.contains("an empty specification"), "{text}");
    all(tools.call("piton_diff", &json!({})).unwrap());
    let init = Command::new("git").arg("-C").arg(&root).args(["init", "-q"]).output().unwrap();
    assert!(init.status.success());
    all(tools.call("piton_diff", &json!({"from": "HEAD"})).unwrap());
    assert!(tools.call("piton_diff", &json!({"from": "no-such-branch"})).is_err());
}

#[test]
fn diff_against_git_revision_without_checkout() {
    let root = project("git");
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "one"]);
    edit(&root, "label: Press", "label: Push");
    let workspace = Workspace::open(&root);
    let old = revision::snapshot(&workspace, &Source::Git("HEAD".into())).unwrap();
    let new = revision::snapshot(&workspace, &Source::Working).unwrap();
    let diff = piton_query::diff::diff(&old, &new);
    let keys: Vec<(&str, Status)> = diff.changes.iter().map(|c| (c.key.as_str(), c.status)).collect();
    assert_eq!(keys, [("spec/materials.pi#GlassButton", Status::Modified), ("spec/materials.pi#Panel", Status::Affected)]);
    // The working tree did not change.
    assert!(std::fs::read_to_string(root.join("spec/materials.pi")).unwrap().contains("label: Push"));
    let (head, dirty) = revision::head(&workspace).unwrap();
    assert_eq!(head.len(), 12);
    assert!(dirty);
    assert!(revision::snapshot(&workspace, &Source::Git("no-such-branch".into())).is_err());
}

#[test]
fn tools_answer_queries_and_mcp_separates_writes() {
    let root = project("tools");
    let tools = Tools::new(&root);
    let text = tools.call("piton_query", &json!({"target": "GlassButton"})).unwrap();
    assert!(text.contains("inherited from GlassMaterial"), "{text}");
    assert!(text.contains("src/glass.rs#GlassMaterial"), "{text}");
    let text = tools.call("piton_query", &json!({"target": "Glass"})).unwrap_err();
    assert!(text.contains("did you mean") || text.contains("no declaration"), "{text}");
    let text = tools.call("piton_relations", &json!({"target": "Material", "depth": 3})).unwrap();
    assert!(text.contains("GlassButton"), "{text}");
    let text = tools.call("piton_context", &json!({"targets": ["GlassButton"], "known": []})).unwrap();
    assert!(text.contains("## GlassButton"), "{text}");
    let text = tools.call("piton_context", &json!({"targets": ["GlassButton"], "known": ["spec/materials.pi#GlassButton"]})).unwrap();
    assert!(text.contains("Already provided"), "{text}");
    let text = tools.call("piton_outstanding", &json!({})).unwrap();
    assert!(text.contains("no implementation baseline"), "{text}");
    let text = tools.call("piton_relations", &json!({"target": "Material", "relations": ["inherits", "bogus"]})).unwrap_err();
    assert!(text.contains("`bogus`") && text.contains("composes"), "{text}");
    let text = tools.call("piton_context", &json!({"targets": ["GlassButton"], "detail": "bogus"})).unwrap_err();
    assert!(text.contains("`bogus`") && text.contains("overview"), "{text}");
    let text = tools.call("piton_search", &json!({"query": "glass", "limit": 0})).unwrap_err();
    assert!(text.contains("limit"), "{text}");

    let server = crate::mcp::Server::new(&root, false, "9.8.7");
    let initialize = |version: &str| {
        server
            .handle(&json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": version}}))
            .unwrap()
    };
    let answer = initialize("2025-03-26");
    assert_eq!(answer["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(answer["result"]["serverInfo"]["version"], "9.8.7");
    assert_eq!(initialize("1999-01-01")["result"]["protocolVersion"], "2025-06-18");
    let list = server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"piton_query"));
    assert!(!names.contains(&"piton_acknowledge"));
    let refused = server
        .handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "piton_acknowledge", "arguments": {}}}))
        .unwrap();
    assert!(refused.get("error").is_some());
    assert!(server.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    let mut out = Vec::new();
    server
        .serve(&b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"piton_search\",\"arguments\":{\"query\":\"glass\"}}}\n"[..], &mut out)
        .unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert!(answer["result"]["content"][0]["text"].as_str().unwrap().contains("GlassMaterial"));
}

// piton: Baseline.status
/// A shared value changed. A declaration that inherits it is affected. One
/// that overrides it keeps its meaning, so it is no work. An unrelated one
/// is unchanged. The status and the handoff agree.
#[test]
fn a_masked_override_is_not_outstanding() {
    let root = project("masked");
    let spec = "export anchor Palette:\n    accent: \"#C2412D\"\n\nexport abstract anchor Panel:\n    highlight: {Palette.accent}\n\nexport anchor Timeline extends Panel:\n    description: The timeline.\n\nexport anchor Alert extends Panel:\n    description: The alert.\n    highlight: \"#FF0000\"\n\nexport anchor History:\n    description: The undo history.\n";
    std::fs::write(root.join("spec/materials.pi"), spec).unwrap();
    let tools = Tools::new(&root);
    let (old, health) = tools.health();
    let mut baseline = Baseline::new(Scope::default());
    let all: Vec<(String, Option<String>)> = old.declarations.keys().map(|k| (k.clone(), None)).collect();
    baseline.acknowledge(&old, &all, None, &health).unwrap();
    edit(&root, "#C2412D", "#2D6CC2");
    let (current, health) = Tools::new(&root).health();
    let open: Vec<String> = baseline.report(&current, &health).outstanding.into_iter().map(|o| o.key.rsplit('#').next().unwrap().to_string()).collect();
    assert_eq!(open, ["Palette", "Panel", "Timeline"]);
}

// piton: Baseline
/// A damaged state is never an absent one, and no call replaces it.
#[test]
fn a_damaged_baseline_is_not_a_missing_one() {
    let root = project("damaged");
    assert!(Baseline::load(&root).unwrap().is_none(), "no file is no baseline");
    std::fs::create_dir_all(root.join(".piton")).unwrap();
    let path = Baseline::path(&root);
    for (text, says) in [("", "is damaged"), ("{\"version\":1,\"declarations\":{", "is damaged"), ("{\"version\":1}", "is damaged"), ("{\"version\":99,\"declarations\":{}}", "version")] {
        std::fs::write(&path, text).unwrap();
        let error = Baseline::load(&root).unwrap_err();
        assert!(error.contains(".piton/baseline.json") && error.contains(says), "{text}: {error}");
        let tools = Tools::new(&root);
        for (tool, input) in [("piton_status", json!({})), ("piton_acknowledge", json!({"targets": ["Panel"]}))] {
            let answer = tools.call(tool, &input);
            assert!(answer.is_err() || format!("{answer:?}").contains("baseline.json"), "{tool}: {answer:?}");
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "the file stays");
    }
    // A directory in its place cannot be read.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(&path).unwrap();
    assert!(Baseline::load(&root).unwrap_err().contains("cannot be read"));
}

// piton: Baseline.status
/// An unconfirmed declaration is neither outstanding nor implemented. Its
/// change makes it outstanding, and an acknowledgement makes it
/// implemented. A file of version 1 still reads, and a conflict of a merge
/// is damage.
#[test]
fn baseline_status_counts_unconfirmed_declarations() {
    let root = project("unconfirmed");
    let tools = Tools::new(&root);
    let (current, health) = tools.health();
    let mut baseline = Baseline::new(Scope::default());
    baseline.unconfirmed = baseline.tracked(&current).declarations;
    let count = baseline.unconfirmed.len();
    let report = baseline.report(&current, &health);
    assert_eq!((report.unconfirmed.len(), report.outstanding.len(), report.implemented), (count, 0, 0));
    let text = crate::tools::status_report(&report, &[], crate::doc::Format::Markdown, false);
    assert!(text.contains(&format!("0 implemented as specified, 0 outstanding, {count} unconfirmed")) && text.contains("Unconfirmed"), "{text}");
    let key = current.declarations.keys().find(|k| k.ends_with("#Panel")).unwrap().clone();
    baseline.acknowledge(&current, &[(key.clone(), None)], None, &health).unwrap();
    assert!(baseline.declarations.contains_key(&key) && !baseline.unconfirmed.contains_key(&key));
    assert_eq!(baseline.report(&current, &health).implemented, 1);
    edit(&root, "refraction: 1.5", "refraction: 1.7");
    let (changed, health) = Tools::new(&root).health();
    let report = baseline.report(&changed, &health);
    assert!(!report.outstanding.is_empty() && report.outstanding.iter().all(|o| o.status != Status::Added), "a change of an unconfirmed one is outstanding as modified");
    baseline.save(&root).unwrap();
    let saved = std::fs::read_to_string(Baseline::path(&root)).unwrap();
    assert!(saved.contains("\"version\": 2") && saved.contains("\"unconfirmed\""));
    // Version 1 has no unconfirmed declarations.
    std::fs::write(Baseline::path(&root), "{\"version\":1,\"declarations\":{}}").unwrap();
    assert!(Baseline::load(&root).unwrap().unwrap().unconfirmed.is_empty());
    std::fs::write(Baseline::path(&root), format!("<<<<<<< HEAD\n{saved}=======\n{saved}>>>>>>> other\n")).unwrap();
    let error = Baseline::load(&root).unwrap_err();
    assert!(error.contains("is damaged") && error.contains("conflict markers") && error.contains("Resolve the conflict"), "{error}");
}

// piton: Associations.landmarks
#[test]
fn landmarks_resolve_and_report_problems() {
    let root = project("landmarks");
    std::fs::write(root.join("spec/index.pi"), "from ./materials export *\nfrom ./board export *\nfrom ./other export *\n").unwrap();
    std::fs::write(root.join("spec/board.pi"), "export anchor Board:\n    features:\n        cells: Each cell holds a stone.\n").unwrap();
    std::fs::write(root.join("spec/other.pi"), "export anchor Board:\n    size: 9\n").unwrap();
    std::fs::write(
        root.join("src/board.rs"),
        "// piton: Board.features.cells\n// piton: Board.size\n// piton: Board\n// piton: spec/board.pi#Board\n// piton: GlassMaterial.refraction\n// piton: GlassMaterial.refractoin\n// piton: Glass\n// piton: Board.features.rows\nconst FIXTURE: &str = \"// piton: Refund\";\n",
    )
    .unwrap();
    // A nested project and the source root are not the code of this one.
    std::fs::create_dir_all(root.join("examples/other/src")).unwrap();
    std::fs::write(root.join("examples/other/piton.config.pi"), "use @piton/config\n").unwrap();
    std::fs::write(root.join("examples/other/src/a.rs"), "// piton: Unknown\n").unwrap();
    std::fs::write(root.join("spec/tool.ts"), "// piton: Unknown\n").unwrap();

    let workspace = Workspace::open(&root);
    let compilation = workspace.compile();
    let model = Model::new(&compilation);
    let found = crate::landmarks::find(&root, &compilation.project.source_root);
    assert_eq!(found.len(), 8, "{found:?}");
    assert!(found.iter().all(|landmark| landmark.file == "src/board.rs"));

    let problems = crate::landmarks::problems(&model, &found);
    let lines: Vec<(usize, &str)> = problems.iter().map(|p| (p.line, p.message.as_str())).collect();
    assert_eq!(
        lines,
        [
            (3, "landmark `Board` names more than one declaration; write a key"),
            (6, "landmark `GlassMaterial.refractoin` names no property"),
            (7, "landmark `Glass` names no declaration"),
            (8, "landmark `Board.features.rows` names no property"),
        ]
    );
    assert_eq!(problems[0].near, ["spec/board.pi#Board", "spec/other.pi#Board"]);
    assert_eq!(problems[1].near[0], "GlassMaterial.refraction");
    assert_eq!(problems[3].near, ["Board.features.cells"]);

    let directories = crate::landmarks::directories(&found, &problems);
    assert_eq!(directories.len(), 1);
    assert_eq!((directories[0].directory.as_str(), directories[0].landmarks, directories[0].problems), ("src", 8, 4));
}
