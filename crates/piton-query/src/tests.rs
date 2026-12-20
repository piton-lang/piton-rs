use std::path::{Path, PathBuf};

use piton_compile::slice::Entity;
use piton_compile::Compilation;

use crate::diff::{self, Kind, Status};
use crate::{impact, Decl, Lookup, Model, Origin};

/// A scratch project with a config and the given sources below `spec/`.
pub(crate) fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("piton-query-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("spec")).unwrap();
    std::fs::write(
        root.join("piton.config.pi"),
        "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n",
    )
    .unwrap();
    write(&root, files);
    root
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join("spec").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

pub(crate) fn compile(root: &Path) -> Compilation {
    let (project, diagnostics) = piton_compile::config::load(root, Some(&root.join("piton.config.pi")));
    assert!(!diagnostics.has_errors(), "config: {:?}", diagnostics.iter().collect::<Vec<_>>());
    let compilation = Compilation::build_workspace(project, Default::default(), &[]);
    let errors: Vec<_> = compilation.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(errors.is_empty(), "{errors:?}");
    compilation
}

const MATERIALS: &str = "\
export anchor Material:
    appearance: Opaque and matte.
    weight: 1

export anchor GlassMaterial extends Material:
    appearance: Clear, with optical refraction
        at the edges.
    refraction: 1.5

export anchor GlassButton extends GlassMaterial:
    label: Press

export anchor Panel:
    child: {GlassButton}
    see: @{Material}
";

const INDEX: &str = "from ./materials export *\n";

#[test]
fn lookup_finds_names_keys_and_properties() {
    let root = project("lookup", &[("index.pi", INDEX), ("materials.pi", MATERIALS), ("other.pi", "export anchor Material:\n    pass\n")]);
    let compilation = compile(&root);
    let model = Model::new(&compilation);
    assert!(matches!(model.lookup("GlassMaterial"), Lookup::Found(Entity::Anchor(_))));
    assert!(matches!(model.lookup("GlassMaterial.refraction"), Lookup::Found(Entity::Property(_, ref p)) if p == "refraction"));
    match model.lookup("Material") {
        Lookup::Ambiguous(found) => assert_eq!(found.len(), 2),
        other => panic!("expected ambiguity, got {other:?}"),
    }
    assert!(matches!(model.lookup("materials#Material"), Lookup::Found(_)));
    assert!(matches!(model.lookup("spec/other.pi#Material"), Lookup::Found(_)));
    match model.lookup("GlasMaterial") {
        Lookup::NotFound(near) => assert!(near.iter().any(|key| key.ends_with("#GlassMaterial")), "{near:?}"),
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn provenance_names_the_writer_of_each_property() {
    let root = project("provenance", &[("index.pi", INDEX), ("materials.pi", MATERIALS)]);
    let compilation = compile(&root);
    let model = Model::new(&compilation);
    let Lookup::Found(Entity::Anchor(button)) = model.lookup("GlassButton") else { panic!() };
    let appearance = model.property(button, "appearance").unwrap();
    assert_eq!(appearance.origin, Origin::Inherited { from: "spec/materials.pi#GlassMaterial".into() });
    assert!(appearance.value.contains("optical refraction at the edges"), "{}", appearance.value);
    let weight = model.property(button, "weight").unwrap();
    assert_eq!(weight.origin, Origin::Inherited { from: "spec/materials.pi#Material".into() });
    let Lookup::Found(Entity::Anchor(glass)) = model.lookup("GlassMaterial") else { panic!() };
    let own = model.property(glass, "appearance").unwrap();
    assert_eq!(own.origin, Origin::Override { overrides: vec!["spec/materials.pi#Material".into()] });
    let explained = model.explain(button, None);
    assert!(explained.contains("inherited from GlassMaterial"), "{explained}");

    let Lookup::Found(Entity::Anchor(panel)) = model.lookup("Panel") else { panic!() };
    let child = model.property(panel, "child").unwrap();
    assert!(child.uses.iter().any(|(verb, key)| verb == "embeds" && key.ends_with("#GlassButton")), "{:?}", child.uses);
    let dependents = model.graph().walk(&model, Decl::Anchor(glass), 5, None, true);
    let names: Vec<&str> = dependents.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["GlassButton", "Panel"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn fingerprints_ignore_formatting_but_not_words() {
    let root = project("prints", &[("index.pi", INDEX), ("materials.pi", MATERIALS)]);
    let before = {
        let compilation = compile(&root);
        let model = Model::new(&compilation);
        model.project_snapshot()
    };
    // The same prose, wrapped differently, with a comment.
    let rewrapped = MATERIALS.replace(
        "    appearance: Clear, with optical refraction\n        at the edges.",
        "    // A comment changes nothing.\n    appearance:\n        Clear, with optical\n        refraction at the edges.",
    );
    write(&root, &[("materials.pi", &rewrapped)]);
    let same = {
        let compilation = compile(&root);
        Model::new(&compilation).project_snapshot()
    };
    let result = diff::diff(&before, &same);
    assert!(result.is_empty(), "{:#?}", result.changes);

    write(&root, &[("materials.pi", &MATERIALS.replace("optical refraction", "strong refraction"))]);
    let compilation = compile(&root);
    let model = Model::new(&compilation);
    let after = model.project_snapshot();
    let result = diff::diff(&before, &after);
    let glass = result.get("spec/materials.pi#GlassMaterial").expect("glass changed");
    assert_eq!(glass.status, Status::Modified);
    assert_eq!(glass.declared[0].name, "appearance");
    assert_eq!(glass.declared[0].aspect, "prose");
    // The child did not change its own text. Its resolved value changed
    // through inheritance.
    let button = result.get("spec/materials.pi#GlassButton").expect("button affected");
    assert_eq!(button.status, Status::Affected);
    assert_eq!(button.resolved[0].from.as_deref(), Some("spec/materials.pi#GlassMaterial"));
    // Panel embeds the button, so its resolved value changed too.
    assert_eq!(result.get("spec/materials.pi#Panel").map(|c| c.status), Some(Status::Affected));
    assert!(result.get("spec/materials.pi#Material").is_none());

    let impact = impact::analyse(&model, &before, &result, 10);
    let button = impact.affected.iter().find(|a| a.key.ends_with("#GlassButton")).unwrap();
    assert!(!button.direct && button.resolved_changed);
    assert_eq!(button.because, ["GlassButton inherits GlassMaterial"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_reference_to_a_change_does_not_change_the_referrer() {
    let root = project("refs", &[("index.pi", INDEX), ("materials.pi", MATERIALS)]);
    let before = Model::new(&compile(&root)).project_snapshot();
    write(&root, &[("materials.pi", &MATERIALS.replace("weight: 1", "weight: 2"))]);
    let compilation = compile(&root);
    let model = Model::new(&compilation);
    let result = diff::diff(&before, &model.project_snapshot());
    let impact = impact::analyse(&model, &before, &result, 10);
    let panel = impact.affected.iter().find(|a| a.key.ends_with("#Panel")).unwrap();
    // Panel embeds GlassButton, which inherits the weight. Its resolved
    // value changed through the embed.
    assert!(panel.resolved_changed);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn identical_content_under_a_new_name_is_only_a_possible_rename() {
    let root = project("rename", &[("index.pi", INDEX), ("materials.pi", MATERIALS)]);
    let before = Model::new(&compile(&root)).project_snapshot();
    write(&root, &[("materials.pi", &MATERIALS.replace("anchor Panel:", "anchor Board:"))]);
    let after = Model::new(&compile(&root)).project_snapshot();
    let result = diff::diff(&before, &after);
    let removed = result.get("spec/materials.pi#Panel").unwrap();
    assert_eq!(removed.status, Status::Removed);
    assert_eq!(removed.possible_rename.as_deref(), Some("spec/materials.pi#Board"));
    assert_eq!(result.get("spec/materials.pi#Board").unwrap().status, Status::Added);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn search_ranks_names_before_prose() {
    let root = project("search", &[("index.pi", INDEX), ("materials.pi", MATERIALS)]);
    let compilation = compile(&root);
    let model = Model::new(&compilation);
    let hits = model.search("optical refraction", 10);
    assert_eq!(hits[0].name, "GlassMaterial");
    assert!(hits[0].snippet.as_deref().unwrap_or("").contains("optical"));
    let hits = model.search("glass", 10);
    let names: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(&names[..2], ["GlassButton", "GlassMaterial"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_property_change_has_a_kind() {
    let root = project("kinds", &[("index.pi", INDEX), ("materials.pi", MATERIALS)]);
    let before = Model::new(&compile(&root)).project_snapshot();
    write(&root, &[("materials.pi", &MATERIALS.replace("    label: Press\n", "    label: Press\n    hint: Hold\n"))]);
    let after = Model::new(&compile(&root)).project_snapshot();
    let result = diff::diff(&before, &after);
    let button = result.get("spec/materials.pi#GlassButton").unwrap();
    assert_eq!(button.declared[0].name, "hint");
    assert_eq!(button.declared[0].kind, Kind::Added);
    let _ = std::fs::remove_dir_all(&root);
}
