//! The grammars that a user adds. This file is one process, because the
//! directory of the grammars belongs to the process.
//!
//! piton: SourceGrammars

use piton_source::grammars::{self, CATALOGUE};
use piton_source::index::{literals, outline_of, Lang, Symbol};

/// One sample of each language of the catalogue. Each has the function
/// `cancel`, a call of `save` in it, the number 90 and a text.
const SAMPLES: &[(&str, &str)] = &[
    ("A.java", "import a.b;\nclass Orders {\n  int cancel(int x) {\n    if (x > 90) throw new IllegalStateException(\"too late\");\n    return store.save(x);\n  }\n}\n"),
    ("a.rb", "class Orders\n  def cancel(x)\n    raise ArgumentError, \"too late\" if x > 90\n    store.save(x)\n  end\nend\n"),
    ("a.php", "<?php\nclass Orders {\n  function cancel($x) {\n    if ($x > 90) throw new Exception(\"too late\");\n    return $this->store->save($x);\n  }\n}\n"),
    ("a.cs", "using System;\nclass Orders {\n  int Cancel(int x) => 1;\n  int cancel(int x) {\n    if (x > 90) throw new Exception(\"too late\");\n    return store.save(x);\n  }\n}\n"),
    ("a.c", "#include \"a.h\"\nstatic int *cancel(int x) {\n  if (x > 90) { fail(\"too late\"); }\n  return save(x);\n}\n"),
    ("a.cpp", "#include \"a.h\"\nclass Orders {\n  int cancel(int x) {\n    if (x > 90) throw std::runtime_error(\"too late\");\n    return store.save(x);\n  }\n};\n"),
    ("a.kt", "import a.b\n\nclass Orders(val store: Store) {\n  fun cancel(x: Int): Int {\n    if (x > 90) throw IllegalStateException(\"too late\")\n    return store.save(x)\n  }\n}\n"),
    ("a.swift", "import Foundation\n\nclass Orders {\n  func cancel(_ x: Int) -> Int {\n    if x > 90 { fatalError(\"too late\") }\n    return store.save(x)\n  }\n}\n"),
    ("a.scala", "import a.b\nclass Orders(store: Store) {\n  def cancel(x: Int): Int = {\n    if (x > 90) throw new Exception(\"too late\")\n    store.save(x)\n  }\n}\n"),
    ("a.sh", "cancel() {\n  if [ \"$1\" -gt 90 ]; then echo \"too late\"; fi\n  save \"$1\"\n}\n"),
    ("a.lua", "local function cancel(x)\n  if x > 90 then error(\"too late\") end\n  return store.save(x)\nend\n"),
];

#[test]
fn a_grammar_is_absent_until_its_exact_module_is_there() {
    let root = std::env::temp_dir().join(format!("piton-grammars-{}", std::process::id()));
    // The other test of this file sets its own directory and is ignored here.
    std::env::set_var("PITON_GRAMMARS", &root);
    assert!(!outline_of("A.java", SAMPLES[0].1).syntax_aware);
    let offers = grammars::offers(["java", "ts", "svelte", "odd"].into_iter());
    assert_eq!(offers.iter().map(|e| e.title).collect::<Vec<_>>(), ["Java"]);
    let refused = grammars::install(offers[0], b"other bytes").unwrap_err();
    assert!(refused.contains("checksum"), "{refused}");
    assert!(!root.join("java").exists(), "a refused module leaves nothing");
    // A module that changed on the disk does not load, and Piton offers it.
    std::fs::create_dir_all(root.join("java")).unwrap();
    std::fs::write(root.join("java/grammar.wasm"), b"other bytes").unwrap();
    assert!(grammars::load("java").is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "needs the modules of the catalogue in PITON_GRAMMARS"]
fn each_grammar_of_the_catalogue_reads_its_language() {
    assert_eq!(SAMPLES.len(), CATALOGUE.len());
    for (file, text) in SAMPLES {
        let outline = outline_of(file, text);
        assert!(outline.syntax_aware && matches!(outline.language, Lang::Added(_)), "{file} has no parser");
        let cancel: Vec<&Symbol> = outline.symbols.iter().filter(|s| s.name == "cancel").collect();
        assert_eq!(cancel.len(), 1, "{file}: {:?}", outline.symbols);
        assert!(cancel[0].end_line > cancel[0].line + 1, "{file}: the whole function: {cancel:?}");
        let save = outline.calls.iter().find(|(_, name)| name == "save").unwrap_or_else(|| panic!("{file}: {:?}", outline.calls));
        assert_eq!(outline.enclosing(save.0).map(|s| s.name.as_str()), Some("cancel"), "{file}");
        let found = literals(file, text);
        assert!(found.iter().any(|(k, t, _)| *k == "text" && t == "too late"), "{file}: {found:?}");
        assert!(found.iter().any(|(k, t, _)| *k == "number" && t == "90"), "{file}: {found:?}");
        assert!(!found.iter().any(|(_, t, _)| t.contains("a.h")), "{file}: {found:?}");
    }
}
