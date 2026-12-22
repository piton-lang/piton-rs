//! The language semantics. The tests compare them with the examples in the
//! specification.

use std::path::PathBuf;

use piton_compile::{Compilation, Project};
use piton_core::{AnchorView, Value};
use piton_emit::{json, markdown};

struct Sandbox {
    dir: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!(
            "piton-lang-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Sandbox { dir }
    }

    fn file(&self, relative: &str, contents: &str) -> &Sandbox {
        let path = self.dir.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, contents).expect("write");
        self
    }

    fn compile(&self, entry: &str) -> Compilation {
        let path = self.dir.join(entry);
        let mut project = Project::for_file(&path);
        project.source_root = self.dir.clone();
        project.root = self.dir.clone();
        Compilation::build(project)
    }
}

/// Compiles a single file and returns the named anchor as JSON. The
/// specification uses this form for its examples.
fn compile_to_json(source: &str, anchor: &str) -> String {
    let sandbox = Sandbox::new(anchor);
    sandbox.file("main.pi", source);
    let compilation = sandbox.compile("main.pi");
    let errors: Vec<String> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let id = compilation.find_anchor(anchor).expect("anchor");
    json::value(&Value::Anchor(id), &compilation)
}

fn property(source: &str, anchor: &str, name: &str) -> Value {
    let sandbox = Sandbox::new(&format!("{anchor}-{name}"));
    sandbox.file("main.pi", source);
    let compilation = sandbox.compile("main.pi");
    let errors: Vec<String> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| format!("{} at {}: {}", d.code, d.span.start, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let id = compilation.find_anchor(anchor).expect("anchor");
    compilation
        .properties(id)
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("no property `{name}`"))
}

fn text_of(value: &Value) -> String {
    match value {
        Value::Str(text) => text.to_string(),
        other => panic!("expected a string, got {other:?}"),
    }
}

fn list_of(value: &Value) -> Vec<String> {
    match value {
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::Str(text) => text.to_string(),
                other => format!("{other:?}"),
            })
            .collect(),
        other => panic!("expected a list, got {other:?}"),
    }
}

// -- inheritance ----------------------------------------------------------

#[test]
fn multiple_bases_resolve_left_to_right() {
    let json = compile_to_json(
        r#"anchor FirstBaseAnchor:
    firstBaseAnchorProperty: Hello from the First Base Anchor
    description: Description from FirstBaseAnchor

anchor SecondBaseAnchor:
    secondBaseAnchorProperty: Hello from the Second Base Anchor
    description: Description from SecondBaseAnchor

export anchor ChildAnchor extends FirstBaseAnchor, SecondBaseAnchor:
    childAnchorProperty: Hello from Child Anchor
"#,
        "ChildAnchor",
    );
    assert_eq!(
        json,
        r#"{
  "firstBaseAnchorProperty": "Hello from the First Base Anchor",
  "secondBaseAnchorProperty": "Hello from the Second Base Anchor",
  "description": "Description from SecondBaseAnchor",
  "childAnchorProperty": "Hello from Child Anchor"
}"#
    );
}

#[test]
fn super_reads_the_right_most_base() {
    let value = property(
        r#"anchor BaseAnchor:
    description: Description from BaseAnchor

export anchor ChildAnchor extends BaseAnchor:
    description:
        ${super.description} and Description from ChildAnchor
"#,
        "ChildAnchor",
        "description",
    );
    assert_eq!(
        text_of(&value),
        "Description from BaseAnchor and Description from ChildAnchor"
    );
}

#[test]
fn self_travels_the_chain_while_this_stays_pinned() {
    let source = r#"anchor Base:
    name: Base Anchor
    baseDescription: This is ${this.name}

anchor MidChild extends Base:
    name: MidChild Anchor
    baseDescription: Override on baseDescription ${this.name}
    childDescription: This is ${self.name}

export anchor FinalChild extends MidChild:
    name: FinalChild Anchor
"#;
    assert_eq!(
        compile_to_json(source, "FinalChild"),
        r#"{
  "name": "FinalChild Anchor",
  "baseDescription": "Override on baseDescription MidChild Anchor",
  "childDescription": "This is FinalChild Anchor"
}"#
    );
}

#[test]
fn self_alone_resolves_to_the_derived_anchor_name() {
    let source = r#"anchor Base:
    label: called ${self}

export anchor Child extends Base:
    extra: 1
"#;
    assert_eq!(text_of(&property(source, "Child", "label")), "called Child");
}

// -- super on lists -------------------------------------------------------

#[test]
fn merging_super_first_appends_the_new_items() {
    let source = r#"anchor BaseAnchor:
    items:
        - A
        - B
        - C

export anchor ChildAnchor extends BaseAnchor:
    items:
        + {super.items}
        - D
        - E
        - F
"#;
    assert_eq!(
        list_of(&property(source, "ChildAnchor", "items")),
        vec!["A", "B", "C", "D", "E", "F"]
    );
}

#[test]
fn merging_super_last_deduplicates_by_keeping_the_later_position() {
    let source = r#"anchor BaseAnchor:
    items:
        - A
        - B
        - C

export anchor ChildAnchor extends BaseAnchor:
    items:
        - A
        - B
        - C
        - D
        + {super.items}
"#;
    assert_eq!(
        list_of(&property(source, "ChildAnchor", "items")),
        vec!["D", "A", "B", "C"]
    );
}

#[test]
fn the_duplicating_merge_keeps_every_item() {
    let source = r#"anchor BaseAnchor:
    items:
        - A
        - B
        - C

export anchor ChildAnchor extends BaseAnchor:
    items:
        - A
        - B
        - C
        - D
        ++ {super.items}
"#;
    assert_eq!(
        list_of(&property(source, "ChildAnchor", "items")),
        vec!["A", "B", "C", "D", "A", "B", "C"]
    );
}

// -- user keywords --------------------------------------------------------

#[test]
fn a_user_keyword_is_the_last_base() {
    let source = r#"anchor MyAnchor as my-anchor:
    description: This is a description of my anchor

anchor OtherBase:
    description: Other Base

export my-anchor ChildAnchor extends OtherBase:
    extra: 1
"#;
    // The anchor of the keyword is always last in the inheritance chain. Thus
    // it wins each collision with the bases in `extends`.
    assert_eq!(
        text_of(&property(source, "ChildAnchor", "description")),
        "This is a description of my anchor"
    );
}

#[test]
fn a_keyword_declaration_equals_the_extends_form() {
    let keyword = compile_to_json(
        r#"anchor MyAnchor as my-anchor:
    description: This is a description of my anchor

export my-anchor ChildAnchor:
    description:
        + {super.description}
        My additional description
"#,
        "ChildAnchor",
    );
    let extends = compile_to_json(
        r#"anchor MyAnchor:
    description: This is a description of my anchor

export anchor ChildAnchor extends MyAnchor:
    description:
        + {super.description}
        My additional description
"#,
        "ChildAnchor",
    );
    assert_eq!(keyword, extends);
}

// -- expressions ----------------------------------------------------------

#[test]
fn arithmetic_evaluates_inside_braces_only() {
    let source = r#"export anchor A:
    evaluated: {1 + 2}
    literal: 1 + 2
    precedence: {1 + 2 * 3}
    parenthesized: {(1 + 2) * 3}
    subtraction: {3.14 - 3.14}
"#;
    assert_eq!(property(source, "A", "evaluated"), Value::Number(3.0));
    assert_eq!(text_of(&property(source, "A", "literal")), "1 + 2");
    assert_eq!(property(source, "A", "precedence"), Value::Number(7.0));
    assert_eq!(property(source, "A", "parenthesized"), Value::Number(9.0));
    assert_eq!(property(source, "A", "subtraction"), Value::Number(0.0));
}

#[test]
fn variables_resolve_forward_and_across_collections() {
    let source = r#"myList: [1, 2, 3]

myDictionary:
    list: {myList}

newList: {myDictionary.list + [4, 5, 6]}

export anchor A:
    result: {newList}
"#;
    let value = property(source, "A", "result");
    let Value::List(items) = value else {
        panic!("expected a list")
    };
    let numbers: Vec<f64> = items
        .iter()
        .map(|item| match item {
            Value::Number(n) => *n,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(numbers, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

#[test]
fn mixed_type_addition_concatenates_as_text() {
    let source = "export anchor A:\n    joined: {2 + \"Hello\"}\n";
    assert_eq!(text_of(&property(source, "A", "joined")), "2Hello");
}

#[test]
fn the_numeric_cast_converts_whole_strings_only() {
    let source = "export anchor A:\n    n: #{\"42\"}\n    m: #{1 + 1}\n";
    assert_eq!(property(source, "A", "n"), Value::Number(42.0));
    assert_eq!(property(source, "A", "m"), Value::Number(2.0));
}

#[test]
fn a_numeric_cast_of_prose_is_an_error() {
    let sandbox = Sandbox::new("numeric-error");
    sandbox.file("main.pi", "export anchor A:\n    n: #{\"42 things\"}\n");
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "not-a-number"));
}

#[test]
fn the_ternary_evaluates_only_the_selected_branch() {
    // Bare words in an expression are symbols. Thus the branches have quotes.
    let source = r#"export anchor A:
    taken: {true ? "yes" : "no"}
    other: {false ? "yes" : "no"}
    chained: {false ? "one" : true ? "two" : "three"}
"#;
    assert_eq!(text_of(&property(source, "A", "taken")), "yes");
    assert_eq!(text_of(&property(source, "A", "other")), "no");
    assert_eq!(text_of(&property(source, "A", "chained")), "two");
}

#[test]
fn logical_and_comparison_operators_produce_booleans() {
    let source = r#"export anchor A:
    and: {true && false}
    or: {true || false}
    not: {!true}
    equal: {1 == 1}
    greater: {2 > 1}
    lessOrEqual: {2 <= 1}
"#;
    assert_eq!(property(source, "A", "and"), Value::Bool(false));
    assert_eq!(property(source, "A", "or"), Value::Bool(true));
    assert_eq!(property(source, "A", "not"), Value::Bool(false));
    assert_eq!(property(source, "A", "equal"), Value::Bool(true));
    assert_eq!(property(source, "A", "greater"), Value::Bool(true));
    assert_eq!(property(source, "A", "lessOrEqual"), Value::Bool(false));
}

// -- types and coercion ---------------------------------------------------

#[test]
fn constraints_are_tried_left_to_right() {
    let source = r#"export anchor A:
    numberFirst:: number:: string: 42
    stringFirst:: string:: number: 42
    quotedFallsThrough:: boolean:: number:: string: "false"
    unquotedBoolean:: boolean:: string: false
"#;
    assert_eq!(property(source, "A", "numberFirst"), Value::Number(42.0));
    assert_eq!(text_of(&property(source, "A", "stringFirst")), "42");
    // The quotes are part of the value. Thus it is not a boolean or a number.
    assert_eq!(
        text_of(&property(source, "A", "quotedFallsThrough")),
        "\"false\""
    );
    assert_eq!(property(source, "A", "unquotedBoolean"), Value::Bool(false));
}

#[test]
fn a_value_no_constraint_accepts_is_an_error() {
    let sandbox = Sandbox::new("coercion-error");
    sandbox.file("main.pi", "export anchor A:\n    v:: number: Hello\n");
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "type-mismatch"));
}

#[test]
fn special_constraints_classify_by_shape() {
    let source = r#"export anchor A:
    a:: complex: [1, 2, 3]
    c:: simple: 1
    d:: simple: Hello, World
    e:: simple: false
    g:: any: 1
"#;
    assert!(property(source, "A", "a").is_complex());
    assert!(property(source, "A", "c").is_simple());
    assert!(property(source, "A", "d").is_simple());
    assert_eq!(property(source, "A", "e"), Value::Bool(false));
    assert_eq!(property(source, "A", "g"), Value::Number(1.0));
}

#[test]
fn a_list_constraint_checks_every_element() {
    let sandbox = Sandbox::new("list-constraint");
    sandbox.file(
        "main.pi",
        "export anchor A:\n    ok:: string[]: [foo, bar]\n    bad:: number[]: [1, two]\n",
    );
    let compilation = sandbox.compile("main.pi");
    let codes: Vec<&str> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(
        codes,
        vec!["type-mismatch"],
        "only the bad list should fail"
    );
}

#[test]
fn inference_follows_the_documented_table() {
    let source = r#"export anchor A:
    boolean: true
    prose: true story
    number: 42
    numberish: 42 things
    nothing: null
    big: 1_200_000.00
    decimal: 0.14
"#;
    assert_eq!(property(source, "A", "boolean"), Value::Bool(true));
    assert_eq!(text_of(&property(source, "A", "prose")), "true story");
    assert_eq!(property(source, "A", "number"), Value::Number(42.0));
    assert_eq!(text_of(&property(source, "A", "numberish")), "42 things");
    assert_eq!(property(source, "A", "nothing"), Value::Null);
    assert_eq!(property(source, "A", "big"), Value::Number(1_200_000.0));
    assert_eq!(property(source, "A", "decimal"), Value::Number(0.14));
}

// -- abstracts ------------------------------------------------------------

#[test]
fn a_concrete_anchor_must_implement_every_abstract_slot() {
    let sandbox = Sandbox::new("abstract");
    sandbox.file(
        "main.pi",
        "abstract anchor Shape:\n    description:: string\n\nexport anchor Missing extends Shape:\n    other: 1\n",
    );
    let compilation = sandbox.compile("main.pi");
    let found = compilation
        .diagnostics
        .iter()
        .find(|d| d.code == "unimplemented-property")
        .expect("diagnostic");
    assert!(found.message.contains("does not define `description`"));
    assert!(
        !found.labels.is_empty(),
        "the declaring anchor is pointed at"
    );
}

#[test]
fn a_value_from_a_concrete_base_implements_an_abstract_slot() {
    let sandbox = Sandbox::new("abstract-base-value");
    sandbox.file(
        "main.pi",
        "abstract anchor Skill as skill:\n    useWhen:: string\n\nanchor Shared:\n    useWhen: asked\n\nexport skill Review extends Shared:\n    description: Reviews\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(
        !compilation
            .diagnostics
            .iter()
            .any(|d| d.code == "unimplemented-property"),
        "the keyword's abstract comes last, but the base already gives the value: {:?}",
        compilation.diagnostics
    );
    assert_eq!(text_of(&property("abstract anchor Skill as skill:\n    useWhen:: string\n\nanchor Shared:\n    useWhen: asked\n\nexport skill Review extends Shared:\n    description: Reviews\n", "Review", "useWhen")), "asked");
}

#[test]
fn extends_constraints_accept_anything_in_the_chain() {
    let source = r#"abstract anchor A:
    description:: string

abstract anchor B extends A:
    name:: string

anchor Direct extends A:
    description: direct

anchor Deep extends B:
    description: deep
    name: deep

export anchor C:
    listOfA:: A[]: [{Direct}]
    listOfExtendsA:: extends A[]: [{Direct}, {Deep}]
"#;
    let sandbox = Sandbox::new("extends-constraint");
    sandbox.file("main.pi", source);
    let compilation = sandbox.compile("main.pi");
    let errors: Vec<&str> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.message.as_str())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn a_bare_anchor_constraint_rejects_an_indirect_implementer() {
    let sandbox = Sandbox::new("direct-only");
    sandbox.file(
        "main.pi",
        r#"abstract anchor A:
    description:: string

abstract anchor B extends A:
    name:: string

anchor Deep extends B:
    description: deep
    name: deep

export anchor C:
    listOfA:: A[]: [{Deep}]
"#,
    );
    let compilation = sandbox.compile("main.pi");
    assert!(
        compilation
            .diagnostics
            .iter()
            .any(|d| d.code == "type-mismatch"),
        "`A[]` takes direct implementers; `extends A[]` is the wider form"
    );
}

#[test]
fn an_anchor_can_implement_two_abstracts() {
    let sandbox = Sandbox::new("two-abstracts");
    sandbox.file(
        "main.pi",
        "abstract anchor A:\n    a:: string\n\nabstract anchor B:\n    b:: string\n\nexport anchor C extends A, B:\n    a: one\n    b: two\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics.as_slice());
}

#[test]
fn two_abstracts_with_types_that_do_not_overlap_are_an_error() {
    let sandbox = Sandbox::new("conflicting-abstracts");
    sandbox.file(
        "main.pi",
        "abstract anchor A:\n    x:: string\n\nabstract anchor B:\n    x:: number\n\nexport anchor C extends A, B:\n    x: 1\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "conflicting-abstracts"));

    // Types can overlap. The right-most type wins.
    let sandbox = Sandbox::new("overlapping-abstracts");
    sandbox.file(
        "main.pi",
        "abstract anchor A:\n    x:: string\n\nabstract anchor B:\n    x:: simple\n\nexport anchor C extends A, B:\n    x: 1\n",
    );
    assert!(!sandbox.compile("main.pi").has_errors());
}

#[test]
fn a_child_cannot_redeclare_an_inherited_constraint() {
    let sandbox = Sandbox::new("redeclare");
    sandbox.file(
        "main.pi",
        "abstract anchor Card:\n    subtitle:: string:: null\n\nexport anchor A extends Card:\n    subtitle:: string: Hi\n\nexport anchor B extends Card:\n    subtitle: Hi\n",
    );
    let compilation = sandbox.compile("main.pi");
    let redeclared: Vec<_> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.code == "redeclared-constraint")
        .collect();
    assert_eq!(redeclared.len(), 1, "{:?}", compilation.diagnostics.as_slice());
}

#[test]
fn a_constraint_with_no_value_is_only_allowed_in_an_abstract_anchor() {
    let sandbox = Sandbox::new("missing-value");
    sandbox.file(
        "main.pi",
        "export anchor Page:\n    title:: string\n\nexport x:: number\n\nexport anchor Empty:\n    title:\n",
    );
    let compilation = sandbox.compile("main.pi");
    let codes: Vec<&str> = compilation.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes.iter().filter(|c| **c == "missing-value").count(), 2, "{codes:?}");
    assert!(codes.contains(&"empty-value"), "{codes:?}");
}

// -- collections and prose ------------------------------------------------

#[test]
fn a_mixed_block_becomes_an_implicit_list_with_addressable_keys() {
    let source = r#"export anchor A:
    combined:
        This is a string

        - This
        - Is
        - A
        - List

        nestedDictionary:
            deeplyNestedDictionary: This is a string

    reachedThroughTheKey: {this.combined.nestedDictionary.deeplyNestedDictionary}
"#;
    let json = compile_to_json(source, "A");
    assert!(
        json.contains(
            r#""combined": [
    "This is a string",
    [
      "This",
      "Is",
      "A",
      "List"
    ],
    {
      "nestedDictionary": {
        "deeplyNestedDictionary": "This is a string"
      }
    }
  ]"#
        ),
        "{json}"
    );
    assert_eq!(
        text_of(&property(source, "A", "reachedThroughTheKey")),
        "This is a string"
    );
}

#[test]
fn nested_lists_flatten_the_way_the_bracket_form_does() {
    let block = compile_to_json(
        "export anchor A:\n    nested:\n        - Level 1\n            - Level 2\n                - Level 3\n",
        "A",
    );
    let inline = compile_to_json(
        "export anchor A:\n    nested: [Level 1, [Level 2, [Level 3]]]\n",
        "A",
    );
    assert_eq!(block, inline);
}

#[test]
fn a_blank_line_is_an_explicit_line_break() {
    let source = r#"export anchor A:
    text:
        This broken string is not considered
        a line break.

        While this is on a new line because there was a blank line above.
"#;
    assert_eq!(
        text_of(&property(source, "A", "text")),
        "This broken string is not considered a line break.\nWhile this is on a new line because there was a blank line above."
    );
}

#[test]
fn code_blocks_are_parsed_like_any_other_text() {
    // Code blocks are not escapes. A comment in a code block is a comment. A
    // key in a code block is a key.
    let source = "export anchor A:\n    text:\n        before\n\n        ```piton\n        // a comment\n        key: a property\n        ```\n";
    let value = property(source, "A", "text");
    let Value::Mixed(mixed) = value else { panic!("expected an implicit list, got {value:?}") };
    assert_eq!(mixed.get("key"), Some(&Value::string("a property")));
}

#[test]
fn an_escape_block_inside_a_code_block_keeps_it_literal() {
    let source = "export anchor A:\n    text:\n        ```piton\n        \\\\\\\n        // not a comment\n        key: not a property\n        \\\\\\\n        ```\n";
    assert_eq!(
        text_of(&property(source, "A", "text")),
        "```piton\n// not a comment\nkey: not a property\n```"
    );
}

#[test]
fn lists_reject_member_access() {
    let sandbox = Sandbox::new("list-access");
    sandbox.file(
        "main.pi",
        "myList: [1, 2, 3]\n\nexport anchor A:\n    v: {myList.first}\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "list-access"));
}

// -- modules --------------------------------------------------------------

#[test]
fn circular_imports_are_allowed() {
    let sandbox = Sandbox::new("circular");
    sandbox
        .file(
            "a.pi",
            "from ./b import B\n\nexport anchor A:\n    talksAbout: This anchor talks about ${B}\n",
        )
        .file(
            "b.pi",
            "from ./a import A\n\nexport anchor B:\n    talksAbout: This anchor talks about ${A}\n",
        );
    let compilation = sandbox.compile("a.pi");
    let errors: Vec<&str> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.message.as_str())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let a = compilation.find_anchor("A").expect("A");
    assert_eq!(
        text_of(compilation.properties(a).get("talksAbout").expect("value")),
        "This anchor talks about B"
    );
}

#[test]
fn a_circular_value_is_an_error() {
    let sandbox = Sandbox::new("circular-value");
    sandbox.file(
        "main.pi",
        "export anchor A:\n    x: {B.y}\n\nexport anchor B:\n    y: {A.x}\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "cyclic-value"));
}

#[test]
fn a_directory_resolves_to_its_index() {
    let sandbox = Sandbox::new("module");
    sandbox
        .file("lib/MyAnchor.pi", "export anchor MyAnchor:\n    v: 1\n")
        .file("lib/index.pi", "from ./MyAnchor export *\n")
        .file(
            "main.pi",
            "from ./lib import MyAnchor\n\nexport anchor Uses:\n    got: {MyAnchor.v}\n",
        );
    let compilation = sandbox.compile("main.pi");
    let errors: Vec<&str> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.message.as_str())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let uses = compilation.find_anchor("Uses").expect("Uses");
    assert_eq!(
        compilation.properties(uses).get("got"),
        Some(&Value::Number(1.0))
    );
}

#[test]
fn an_alias_replaces_the_original_binding() {
    let sandbox = Sandbox::new("alias");
    sandbox.file("first.pi", "export pi: 3.14\n").file(
        "main.pi",
        "from ./first import pi SliceOf\n\nexport anchor A:\n    v: {SliceOf}\n",
    );
    let compilation = sandbox.compile("main.pi");
    let a = compilation.find_anchor("A").expect("A");
    assert_eq!(
        compilation.properties(a).get("v"),
        Some(&Value::Number(3.14))
    );

    // `pi` is not in scope under its original name.
    let sandbox = Sandbox::new("alias-original");
    sandbox.file("first.pi", "export pi: 3.14\n").file(
        "main.pi",
        "from ./first import pi SliceOf\n\nexport anchor A:\n    v: {pi}\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "unresolved-symbol"));
}

#[test]
fn importing_something_unexported_is_reported_with_a_suggestion() {
    let sandbox = Sandbox::new("unexported");
    sandbox
        .file(
            "first.pi",
            "export anchor MyAnchor:\n    v: 1\nmyVariable: 42\n",
        )
        .file("main.pi", "from ./first import myVariable\n");
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "unresolved-import"));

    let sandbox = Sandbox::new("typo");
    sandbox
        .file("first.pi", "export anchor MyAnchor:\n    v: 1\n")
        .file("main.pi", "from ./first import MyAnchr\n");
    let compilation = sandbox.compile("main.pi");
    let found = compilation
        .diagnostics
        .iter()
        .find(|d| d.code == "unresolved-import")
        .expect("diagnostic");
    assert_eq!(found.help.as_deref(), Some("did you mean `MyAnchor`?"));
}

fn duplicate_exports(compilation: &Compilation) -> Vec<&piton_core::Diagnostic> {
    compilation
        .diagnostics
        .iter()
        .filter(|d| d.code == "duplicate-export")
        .collect()
}

#[test]
fn two_globs_exporting_one_name_export_both_under_their_module_names() {
    let sandbox = Sandbox::new("overlapping-globs");
    sandbox
        .file("cruxible.pi", "export anchor Roles:\n    from: cruxible\nexport anchor Only:\n    v: 1\n")
        .file("strataglyph.pi", "export anchor Roles:\n    from: strataglyph\n")
        .file("main.pi", "from ./cruxible export *\nfrom ./strataglyph export *\n");
    let compilation = sandbox.compile("main.pi");
    assert!(!compilation.has_errors(), "{:#?}", compilation.diagnostics);
    assert!(duplicate_exports(&compilation).is_empty());

    // The module does not export the plain name. It exports each meaning
    // under its module name.
    let entry = compilation.resolution.entry;
    let names = compilation.resolution.exported_names(entry);
    assert_eq!(names, ["cruxible.Roles", "strataglyph.Roles", "Only"], "{names:?}");
    let surface = compilation.compiled_surface(entry);
    let keys: Vec<&String> = surface.keys().collect();
    assert_eq!(keys, ["cruxible.Roles", "strataglyph.Roles", "Only"]);
    let value = |name: &str| json::value(surface.get(name).unwrap(), &compilation);
    assert!(value("cruxible.Roles").contains("cruxible"));
    assert!(value("strataglyph.Roles").contains("strataglyph"));
    assert_eq!(compilation.entry_exports().len(), 3);
}

#[test]
fn an_import_selects_an_overlapping_export_by_its_module_name() {
    let sandbox = Sandbox::new("overlapping-import");
    sandbox
        .file("lib/cruxible.pi", "export anchor Roles:\n    from: cruxible\n")
        .file("lib/strataglyph.pi", "export anchor Roles:\n    from: strataglyph\n")
        .file("lib/index.pi", "from ./cruxible export *\nfrom ./strataglyph export *\n")
        .file(
            "main.pi",
            "from ./lib import cruxible.Roles, strataglyph.Roles GlyphRoles\n\nexport anchor A:\n    a: {Roles.from}\n    b: {GlyphRoles.from}\n",
        );
    let compilation = sandbox.compile("main.pi");
    assert!(!compilation.has_errors(), "{:#?}", compilation.diagnostics);
    let a = compilation.entry_exports()[0];
    let text = json::value(&Value::Anchor(a), &compilation);
    assert!(text.contains("\"a\": \"cruxible\""), "{text}");
    assert!(text.contains("\"b\": \"strataglyph\""), "{text}");

    // The plain name has more than one meaning. The error names each qualified name.
    let sandbox = Sandbox::new("overlapping-plain-import");
    sandbox
        .file("lib/cruxible.pi", "export anchor Roles:\n    v: 1\n")
        .file("lib/strataglyph.pi", "export anchor Roles:\n    v: 2\n")
        .file("lib/index.pi", "from ./cruxible export *\nfrom ./strataglyph export *\n")
        .file("main.pi", "from ./lib import Roles\n");
    let compilation = sandbox.compile("main.pi");
    let found = compilation
        .diagnostics
        .iter()
        .find(|d| d.code == "unresolved-import")
        .expect("diagnostic");
    let help = found.help.as_deref().unwrap_or_default();
    assert!(help.contains("`cruxible.Roles`") && help.contains("`strataglyph.Roles`"), "{help}");
}

#[test]
fn overlapping_globs_with_one_module_name_get_longer_qualifiers() {
    let sandbox = Sandbox::new("overlapping-same-qualifier");
    sandbox
        .file("pkg-a/roles.pi", "export anchor Roles:\n    v: 1\n")
        .file("pkg-b/roles.pi", "export anchor Roles:\n    v: 2\n")
        .file("main.pi", "from ./pkg-a/roles export *\nfrom ./pkg-b/roles export *\n");
    let compilation = sandbox.compile("main.pi");
    assert!(duplicate_exports(&compilation).is_empty(), "{:#?}", compilation.diagnostics);
    assert!(!compilation.has_errors(), "{:#?}", compilation.diagnostics);
    let entry = compilation.resolution.entry;
    let names = compilation.resolution.exported_names(entry);
    assert_eq!(names, ["pkg-a.roles.Roles", "pkg-b.roles.Roles"], "{names:?}");
    let surface = compilation.compiled_surface(entry);
    let value = |name: &str| json::value(surface.get(name).unwrap(), &compilation);
    assert!(value("pkg-a.roles.Roles").contains('1'));
    assert!(value("pkg-b.roles.Roles").contains('2'));

    // An import selects each one by its full qualified name.
    let sandbox = Sandbox::new("overlapping-same-qualifier-import");
    sandbox
        .file("lib/pkg-a/roles.pi", "export anchor Roles:\n    v: a\n")
        .file("lib/pkg-b/roles.pi", "export anchor Roles:\n    v: b\n")
        .file("lib/index.pi", "from ./pkg-a/roles export *\nfrom ./pkg-b/roles export *\n")
        .file(
            "main.pi",
            "from ./lib import pkg-a.roles.Roles, pkg-b.roles.Roles BRoles\n\nexport anchor A:\n    a: {Roles.v}\n    b: {BRoles.v}\n",
        );
    let compilation = sandbox.compile("main.pi");
    assert!(!compilation.has_errors(), "{:#?}", compilation.diagnostics);
    let a = compilation.entry_exports()[0];
    let text = json::value(&Value::Anchor(a), &compilation);
    assert!(text.contains("\"a\": \"a\""), "{text}");
    assert!(text.contains("\"b\": \"b\""), "{text}");
}

#[test]
fn explicit_exports_of_one_name_collide_too() {
    let sandbox = Sandbox::new("duplicate-explicit");
    sandbox
        .file("a.pi", "export anchor Roles:\n    v: 1\n")
        .file("b.pi", "export anchor Roles:\n    v: 2\n")
        .file("main.pi", "from ./a export Roles\nfrom ./b export Roles\n");
    let compilation = sandbox.compile("main.pi");
    let found = duplicate_exports(&compilation);
    assert_eq!(found.len(), 1, "{:#?}", compilation.diagnostics);
    assert!(found[0].message.contains("`./a` and `./b`"), "{}", found[0].message);

    // A declaration in the file and an explicit export collide.
    let sandbox = Sandbox::new("duplicate-local");
    sandbox
        .file("a.pi", "export anchor Roles:\n    v: 1\n")
        .file("main.pi", "from ./a export Roles\n\nexport anchor Roles:\n    v: 2\n");
    let compilation = sandbox.compile("main.pi");
    let found = duplicate_exports(&compilation);
    assert_eq!(found.len(), 1, "{:#?}", compilation.diagnostics);
    assert!(found[0].message.contains("this file and `./a`"), "{}", found[0].message);
}

#[test]
fn an_explicit_export_hides_the_same_name_from_a_glob() {
    let sandbox = Sandbox::new("explicit-hides-glob");
    sandbox
        .file("a.pi", "export anchor Roles:\n    v: 1\n")
        .file("main.pi", "from ./a export *\n\nexport anchor Roles:\n    v: 2\n");
    let compilation = sandbox.compile("main.pi");
    assert!(duplicate_exports(&compilation).is_empty(), "{:#?}", compilation.diagnostics);
    let exports = compilation.entry_exports();
    assert_eq!(exports.len(), 1);
    assert!(json::value(&Value::Anchor(exports[0]), &compilation).contains('2'));
}

#[test]
fn exporting_one_anchor_by_two_routes_is_not_a_duplicate() {
    let sandbox = Sandbox::new("duplicate-same");
    sandbox
        .file("shared.pi", "export anchor Roles:\n    v: 1\n")
        .file("a.pi", "from ./shared export *\n")
        .file("b.pi", "from ./shared export *\n")
        .file("main.pi", "from ./a export *\nfrom ./b export *\n");
    let compilation = sandbox.compile("main.pi");
    assert!(duplicate_exports(&compilation).is_empty(), "{:#?}", compilation.diagnostics);

    // An alias removes the conflict.
    let sandbox = Sandbox::new("duplicate-aliased");
    sandbox
        .file("a.pi", "export anchor Roles:\n    v: 1\n")
        .file("b.pi", "export anchor Roles:\n    v: 2\n")
        .file("main.pi", "from ./a export *\nfrom ./b export Roles BRoles\n");
    let compilation = sandbox.compile("main.pi");
    assert!(duplicate_exports(&compilation).is_empty(), "{:#?}", compilation.diagnostics);
    assert_eq!(compilation.entry_exports().len(), 2);
}

#[test]
fn use_brings_in_keywords_but_not_symbols() {
    let sandbox = Sandbox::new("use");
    sandbox
        .file(
            "keywords.pi",
            "export anchor Custom as my-custom-keyword:\n    description: base\n",
        )
        .file(
            "main.pi",
            "use ./keywords\n\nexport my-custom-keyword Wow:\n    extra: amazing\n",
        );
    let compilation = sandbox.compile("main.pi");
    let errors: Vec<&str> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.message.as_str())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");

    // The anchor of the keyword is not a symbol.
    let sandbox = Sandbox::new("use-symbol");
    sandbox
        .file(
            "keywords.pi",
            "export anchor Custom as my-custom-keyword:\n    description: base\n",
        )
        .file(
            "main.pi",
            "use ./keywords\n\nexport anchor A:\n    v: {Custom}\n",
        );
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "unresolved-symbol"));
}

#[test]
fn an_unknown_keyword_says_what_to_do() {
    let sandbox = Sandbox::new("unknown-keyword");
    sandbox.file("main.pi", "export my-keyword Thing:\n    v: 1\n");
    let compilation = sandbox.compile("main.pi");
    let found = compilation
        .diagnostics
        .iter()
        .find(|d| d.code == "unknown-keyword")
        .expect("diagnostic");
    assert!(found.help.as_deref().unwrap_or_default().contains("use"));
}

// -- escapes and references -----------------------------------------------

#[test]
fn escapes_keep_expression_syntax_literal() {
    let source = r#"export anchor A:
    description:
        So for example \\ \ {1 + 2 + 3} \ \\ would become \ { 1 + 2 + 3 } \.
"#;
    assert_eq!(
        text_of(&property(source, "A", "description")),
        r"So for example \ {1 + 2 + 3} \ would become { 1 + 2 + 3 }."
    );
}

#[test]
fn a_reference_keeps_identity_while_a_string_cast_takes_the_name() {
    let source = r#"anchor Target:
    v: 1

export anchor A:
    asReference: @{Target}
    asString: ${Target}
    asValue: {Target}
"#;
    let reference = property(source, "A", "asReference");
    assert!(matches!(reference, Value::Reference(_)));
    assert_eq!(text_of(&property(source, "A", "asString")), "Target");
    assert!(matches!(property(source, "A", "asValue"), Value::Anchor(_)));
}

#[test]
fn a_reference_renders_as_a_link_and_a_value_renders_inline() {
    let sandbox = Sandbox::new("render");
    sandbox.file(
        "main.pi",
        "anchor Target:\n    v: 1\n\nexport anchor A:\n    link: @{Target}\n    inline: {Target}\n",
    );
    let compilation = sandbox.compile("main.pi");
    let a = compilation.find_anchor("A").expect("A");
    let links = markdown::MirroredLinks {
        from_directory: &sandbox.dir,
        source_root: &sandbox.dir,
        anchors: &compilation,
    };
    let context = markdown::Context {
        anchors: &compilation,
        links: &links,
    };
    let rendered = markdown::document(a, &context);
    assert!(rendered.contains("[Target](./main.md#target)"), "{rendered}");
    assert!(rendered.contains("## Inline\n\n### V\n\n1"), "{rendered}");
}

#[test]
fn quotes_are_just_characters() {
    // Quotes have no special sense, also around a full paragraph.
    let source = r#"export anchor A:
    text:
        In one place we say "The Save Button is Blue" and elsewhere we say
        "The Save Button is Red".

        Example

        "The Save Button is Blue"

        may produce a claim.
"#;
    assert_eq!(
        text_of(&property(source, "A", "text")),
        "In one place we say \"The Save Button is Blue\" and elsewhere we say \"The Save Button is Red\".\nExample\n\"The Save Button is Blue\"\nmay produce a claim."
    );
}

#[test]
fn a_quoted_value_never_coerces_even_when_it_looks_like_another_type() {
    let source = r#"export anchor A:
    looksBoolean:: boolean:: string: "false"
    looksNumeric:: number:: string: "42"
    plainBoolean:: boolean:: string: false
"#;
    assert_eq!(text_of(&property(source, "A", "looksBoolean")), "\"false\"");
    assert_eq!(text_of(&property(source, "A", "looksNumeric")), "\"42\"");
    assert_eq!(property(source, "A", "plainBoolean"), Value::Bool(false));
}

#[test]
fn an_unconstrained_quoted_value_stays_a_string() {
    let source = "export anchor A:\n    n: \"42\"\n    b: \"true\"\n";
    assert_eq!(text_of(&property(source, "A", "n")), "\"42\"");
    assert_eq!(text_of(&property(source, "A", "b")), "\"true\"");
}

#[test]
fn a_multi_line_escape_block_is_literal() {
    // The compiler reads no text in the block. A property, a comment and an
    // interpolation stay exactly as the source writes them.
    let source = "export anchor A:\n    body:\n        \\\\\\\n        key: not a property\n        // not a comment\n        {1 + 2}\n        \\\\\\\n";
    assert_eq!(
        text_of(&property(source, "A", "body")),
        "key: not a property\n// not a comment\n{1 + 2}"
    );
}

#[test]
fn an_escape_block_joins_the_prose_around_it() {
    let source = "export anchor A:\n    body:\n        Before.\n\n        \\\\\\\n        literal: text\n        \\\\\\\n\n        After.\n";
    assert_eq!(
        text_of(&property(source, "A", "body")),
        "Before.\nliteral: text\nAfter."
    );
}

#[test]
fn an_escape_block_inside_a_fence_leaves_only_the_fence() {
    let source = "export anchor A:\n    body:\n        ```piton\n        \\\\\\\n        anchor B:\n            v: ${super.x}\n        \\\\\\\n        ```\n";
    assert_eq!(
        text_of(&property(source, "A", "body")),
        "```piton\nanchor B:\n    v: ${super.x}\n```",
        "the delimiters are consumed and nothing inside is evaluated"
    );
}

#[test]
fn an_escape_block_suppresses_interpolation_without_a_fence() {
    let sandbox = Sandbox::new("escape-no-interp");
    sandbox.file(
        "main.pi",
        "export anchor A:\n    body:\n        \\\\\\\n        ${NotDefined}\n        \\\\\\\n",
    );
    let compilation = sandbox.compile("main.pi");
    assert!(
        !compilation.diagnostics.iter().any(|d| d.is_error()),
        "a literal block resolves no symbols: {:#?}",
        compilation.diagnostics.as_slice()
    );
}

// ---------------------------------------------------------------------------
// Compilation: all exports of the entry
// ---------------------------------------------------------------------------

/// The output of the entry, as JSON.
fn entry_surface(sandbox: &Sandbox, entry: &str) -> String {
    let compilation = sandbox.compile(entry);
    let errors: Vec<String> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let surface = compilation.compiled_surface(compilation.resolution.entry);
    json::declarations(&surface, &compilation)
}

#[test]
fn an_anchor_re_exported_by_the_entry_is_compiled() {
    let sandbox = Sandbox::new("re-export");
    sandbox
        .file("Lonely.pi", "export anchor Lonely:\n    value: 1\n")
        .file(
            "main.pi",
            "from ./Lonely export Lonely\n\nexport anchor Root:\n    value: 2\n",
        );
    let rendered = entry_surface(&sandbox, "main.pi");
    assert!(
        rendered.contains("\"Lonely\""),
        "an export is enough on its own, used or not: {rendered}"
    );
    assert!(rendered.contains("\"Root\""), "{rendered}");
}

#[test]
fn an_index_that_only_forwards_still_compiles_to_something() {
    let sandbox = Sandbox::new("forwarding-index");
    sandbox
        .file("One.pi", "export anchor One:\n    value: 1\n")
        .file("Two.pi", "export anchor Two:\n    value: 2\n")
        .file("main.pi", "from ./One export *\nfrom ./Two export *\n");
    let rendered = entry_surface(&sandbox, "main.pi");
    assert!(rendered.contains("\"One\""), "{rendered}");
    assert!(rendered.contains("\"Two\""), "{rendered}");
}

#[test]
fn a_renamed_export_is_compiled_under_the_name_it_leaves_by() {
    let sandbox = Sandbox::new("renamed-export");
    sandbox
        .file("Thing.pi", "export anchor Thing:\n    value: 1\n")
        .file("main.pi", "from ./Thing export Thing Renamed\n");
    let rendered = entry_surface(&sandbox, "main.pi");
    assert!(rendered.contains("\"Renamed\""), "{rendered}");
    assert!(!rendered.contains("\"Thing\""), "{rendered}");
}

#[test]
fn a_name_the_entry_imports_without_exporting_is_not_a_result_of_its_own() {
    let sandbox = Sandbox::new("import-only");
    sandbox
        .file("Thing.pi", "export anchor Thing:\n    value: 1\n")
        .file(
            "main.pi",
            "from ./Thing import Thing\n\nexport anchor Root:\n    thing: @{Thing}\n",
        );
    let rendered = entry_surface(&sandbox, "main.pi");
    assert!(rendered.contains("\"Root\""), "{rendered}");
    assert!(
        !rendered.contains("\n  \"Thing\""),
        "importing a name borrows it; it does not republish it: {rendered}"
    );
}

#[test]
fn an_abstract_anchor_the_entry_exports_has_no_value_to_compile() {
    let sandbox = Sandbox::new("abstract-export");
    sandbox.file(
        "main.pi",
        "export abstract anchor Shape:\n    value:: number\n\nexport anchor Thing extends Shape:\n    value: 1\n",
    );
    let rendered = entry_surface(&sandbox, "main.pi");
    assert!(rendered.contains("\"Thing\""), "{rendered}");
    assert!(!rendered.contains("\"Shape\""), "{rendered}");
}

// -- rules that the specification makes clear ----------------------------

fn error_codes(source: &str) -> Vec<String> {
    let sandbox = Sandbox::new("codes");
    sandbox.file("main.pi", source);
    let compilation = sandbox.compile("main.pi");
    compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.code.clone())
        .collect()
}

#[test]
fn plus_lines_in_a_string_block_join_with_nothing_and_double_plus_with_a_break() {
    let source = r#"anchor Base:
    d: Base text.

export anchor Plus extends Base:
    d:
        Child text.
        + {super.d}

export anchor DoublePlus extends Base:
    d:
        Child text.
        ++ {super.d}
"#;
    assert_eq!(text_of(&property(source, "Plus", "d")), "Child text.Base text.");
    assert_eq!(text_of(&property(source, "DoublePlus", "d")), "Child text.\nBase text.");
}

#[test]
fn plus_lines_combine_everything_above_them() {
    let source = r#"anchor BaseAnchor:
    items:
        - A
        - B
        - C

export anchor First extends BaseAnchor:
    items:
        + {super.items}
        - D

export anchor Merged extends BaseAnchor:
    items:
        - A
        - D
        + {super.items}
"#;
    assert_eq!(list_of(&property(source, "First", "items")), vec!["A", "B", "C", "D"]);
    assert_eq!(list_of(&property(source, "Merged", "items")), vec!["D", "A", "B", "C"]);
}

#[test]
fn super_finds_a_property_on_an_earlier_base() {
    let source = r#"anchor Left:
    d: from-left

anchor Right:
    other: x

export anchor Child extends Left, Right:
    d: ${super.d} plus child
"#;
    assert_eq!(text_of(&property(source, "Child", "d")), "from-left plus child");
}

#[test]
fn super_keeps_self_on_the_derived_anchor() {
    let source = r#"anchor Base:
    name: Base
    greeting: Hello ${self.name}

export anchor Child extends Base:
    name: Child
    greeting: ${super.greeting}!
"#;
    assert_eq!(text_of(&property(source, "Child", "greeting")), "Hello Child!");
}

#[test]
fn a_reference_can_point_at_a_property() {
    let source = r#"anchor Button:
    color: blue

export anchor A:
    link: @{Button.color}
    same: {@{Button} == @{Button}}
    different: {@{Button} == @{Button.color}}
"#;
    match property(source, "A", "link") {
        Value::Reference(target) => assert_eq!(target.path, vec!["color".to_string()]),
        other => panic!("expected a reference, got {other:?}"),
    }
    assert_eq!(property(source, "A", "same"), Value::Bool(true));
    assert_eq!(property(source, "A", "different"), Value::Bool(false));
}

#[test]
fn a_reference_to_something_that_is_not_an_anchor_is_an_error() {
    let codes = error_codes("x: 1\nexport anchor A:\n    link: @{x}\n");
    assert!(codes.contains(&"invalid-reference".to_string()), "{codes:?}");
}

#[test]
fn a_reference_renders_as_a_path_in_json() {
    let sandbox = Sandbox::new("json-ref");
    sandbox.file("main.pi", "export anchor Button:\n    color: blue\n\nexport link: @{Button.color}\n");
    let compilation = sandbox.compile("main.pi");
    let surface = compilation.compiled_surface(compilation.resolution.entry);
    let rendered = piton_emit::render(
        piton_emit::Adapter::Json,
        &surface,
        &compilation,
        piton_emit::MarkdownContext {
            from_directory: &sandbox.dir,
            source_root: &sandbox.dir,
        },
    );
    assert!(rendered.contains("\"link\": \"./main.json:Button.color\""), "{rendered}");
}

#[test]
fn an_anchor_in_the_middle_of_text_makes_an_implicit_list() {
    let source = "anchor Foo:\n    a: 1\n\nexport anchor A:\n    see: See {Foo} for details\n";
    match property(source, "A", "see") {
        Value::Mixed(mixed) => {
            let items = Value::Mixed(mixed).as_list_items();
            assert_eq!(items.len(), 3);
            assert_eq!(items[0], Value::string("See"));
            assert!(matches!(items[1], Value::Anchor(_)));
            assert_eq!(items[2], Value::string("for details"));
        }
        other => panic!("expected an implicit list, got {other:?}"),
    }
}

#[test]
fn a_string_plus_a_list_is_an_implicit_list_and_the_name_needs_a_string_expression() {
    let source = "tags: [a, b]\n\nexport anchor A:\n    joined: {\"Tags: \" + tags}\n    name: ${tags}\n    flag: {\"Enabled: \" + true}\n";
    assert!(matches!(property(source, "A", "joined"), Value::Mixed(_)));
    assert_eq!(text_of(&property(source, "A", "name")), "tags");
    assert_eq!(text_of(&property(source, "A", "flag")), "Enabled: true");
}

#[test]
fn a_named_property_list_stringifies_to_its_dotted_name() {
    let source = "export anchor A:\n    items: [x, y]\n    name: ${this.items}\n";
    assert_eq!(text_of(&property(source, "A", "name")), "A.items");
}

#[test]
fn a_list_item_is_never_a_key() {
    let source = "export anchor A:\n    h:\n        - Settings:\n            a: 1\n            b: 2\n";
    match property(source, "A", "h") {
        Value::List(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0], Value::string("Settings:"));
            assert!(matches!(&items[1], Value::Dict(map) if map.len() == 2));
        }
        other => panic!("expected a list, got {other:?}"),
    }
}

#[test]
fn a_literal_coerced_to_a_string_keeps_its_text() {
    let source = "export anchor A:\n    written:: string: 1.0\n    evaluated:: string: {1.0}\n";
    assert_eq!(text_of(&property(source, "A", "written")), "1.0");
    assert_eq!(text_of(&property(source, "A", "evaluated")), "1");
}

#[test]
fn booleans_and_null_never_coerce_to_strings() {
    assert!(error_codes("export flag:: string: false\n").contains(&"type-mismatch".to_string()));
    assert!(error_codes("export flag:: string: null\n").contains(&"type-mismatch".to_string()));
}

#[test]
fn logical_operators_and_the_ternary_need_booleans() {
    assert!(error_codes("export a: {1 ? 2 : 3}\n").contains(&"invalid-condition".to_string()));
    assert!(error_codes("export a: {1 && true}\n").contains(&"invalid-operand".to_string()));
    assert!(error_codes("export a: {!1}\n").contains(&"invalid-operand".to_string()));
}

#[test]
fn plus_on_values_it_cannot_combine_is_an_error() {
    assert!(error_codes("export a: {true + 1}\n").contains(&"invalid-operand".to_string()));
}

#[test]
fn double_plus_merges_dictionaries_deeply() {
    let source = "x:\n    a:\n        p: 1\ny:\n    a:\n        q: 2\n\nexport anchor A:\n    shallow: {x + y}\n    deep: {x ++ y}\n";
    let deep = property(source, "A", "deep");
    let Value::Dict(deep) = deep else { panic!("expected a dictionary") };
    assert!(matches!(deep.get("a"), Some(Value::Dict(a)) if a.len() == 2));
    let Value::Dict(shallow) = property(source, "A", "shallow") else { panic!() };
    assert!(matches!(shallow.get("a"), Some(Value::Dict(a)) if a.len() == 1));
}

#[test]
fn a_hyphen_inside_a_name_is_part_of_the_name() {
    let source = "export anchor K:\n    foo-bar: w\n    read: {this.foo-bar}\n";
    assert_eq!(text_of(&property(source, "K", "read")), "w");
}

#[test]
fn a_decimal_needs_its_leading_zero() {
    let source = "export anchor N:\n    a: .5\n    b: 0.5\n    c: 1e3\n";
    assert_eq!(property(source, "N", "a"), Value::string(".5"));
    assert_eq!(property(source, "N", "b"), Value::Number(0.5));
    assert_eq!(property(source, "N", "c"), Value::string("1e3"));
}

#[test]
fn an_escaped_comment_marker_is_text() {
    let source = "export anchor A:\n    b: \\ // \\ Just Text\n";
    assert_eq!(text_of(&property(source, "A", "b")), "// Just Text");
}

#[test]
fn compiled_output_holds_only_exports() {
    let sandbox = Sandbox::new("exports-only");
    sandbox.file(
        "main.pi",
        "anchor Hidden:\n    a: 1\n\nabstract anchor Shape:\n    a:: number\n\nexport anchor Shown:\n    b: 2\n\nx: 3\n",
    );
    let compilation = sandbox.compile("main.pi");
    let surface = compilation.compiled_surface(compilation.resolution.entry);
    let keys: Vec<&str> = surface.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["Shown"]);
}

#[test]
fn syntax_problems_are_reported_by_the_compilation() {
    let codes = error_codes("garbage line here\n");
    assert!(codes.contains(&"invalid-declaration".to_string()), "{codes:?}");
    let codes = error_codes("export anchor A:\n    a: 1\n\tb: 2\n");
    assert!(codes.contains(&"inconsistent-indentation".to_string()), "{codes:?}");
}

#[test]
fn syntax_rules_from_the_overview_are_enforced() {
    assert!(error_codes("anchor A as list:\n    a: 1\n").contains(&"reserved-keyword".to_string()));
    assert!(error_codes("export anchor A:\nexport x: 1\n").contains(&"empty-anchor".to_string()));
    assert!(error_codes("export myVariable::number:42\n").contains(&"constraint-spacing".to_string()));
    assert!(error_codes("export anchor A:\n    x::number: 1\n").contains(&"constraint-spacing".to_string()));
    assert!(error_codes("export anchor A:\n    a.b: 1\n").contains(&"invalid-key".to_string()));
}

#[test]
fn an_inheritance_cycle_shows_the_cycle() {
    let sandbox = Sandbox::new("cycle");
    sandbox.file("main.pi", "anchor A extends B:\n    x: 1\n\nanchor B extends A:\n    y: 1\n");
    let compilation = sandbox.compile("main.pi");
    assert!(compilation
        .diagnostics
        .iter()
        .any(|d| d.code == "inheritance-cycle" && d.message.contains("A -> B -> A")));
}

#[test]
fn a_plain_anchor_type_takes_the_winning_abstract() {
    let sandbox = Sandbox::new("winning-abstract");
    sandbox.file(
        "main.pi",
        "abstract anchor A:\n    a:: string\n\nabstract anchor B:\n    b:: string\n\nanchor Both extends A, B:\n    a: one\n    b: two\n\nexport anchor Holder:\n    onlyB:: B[]: [{Both}]\n",
    );
    assert!(!sandbox.compile("main.pi").has_errors());
    sandbox.file(
        "main.pi",
        "abstract anchor A:\n    a:: string\n\nabstract anchor B:\n    b:: string\n\nanchor Both extends A, B:\n    a: one\n    b: two\n\nexport anchor Holder:\n    onlyA:: A[]: [{Both}]\n",
    );
    assert!(sandbox.compile("main.pi").has_errors());
}

#[test]
fn a_duplicate_key_in_one_block_is_an_error() {
    assert!(error_codes("export anchor A:\n    a: 1\n    a: 2\n").contains(&"duplicate-key".to_string()));
}

#[test]
fn wrapping_is_the_only_way_to_escape() {
    let source = "export anchor A:\n    wrapped: Similarly\\ : \\\n    bare: back\\slash\n";
    assert_eq!(text_of(&property(source, "A", "wrapped")), "Similarly:");
    assert_eq!(text_of(&property(source, "A", "bare")), "back\\slash");
}

#[test]
fn an_abstract_nothing_implements_warns_unless_exported() {
    let sandbox = Sandbox::new("lone-abstract");
    sandbox.file("main.pi", "abstract anchor Card:\n    title:: string\n\nexport abstract anchor Shape:\n    a:: string\n");
    let compilation = sandbox.compile("main.pi");
    let lone: Vec<&str> = compilation
        .diagnostics
        .iter()
        .filter(|d| d.code == "unimplemented-abstract")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(lone, vec!["nothing implements `Card`"]);
}

#[test]
fn a_minus_in_front_of_an_expression_is_an_error() {
    let codes = error_codes("price: 5\nexport a: {-price}\n");
    assert!(codes.contains(&"invalid-expression".to_string()), "{codes:?}");
    let source = "price: 5\nexport anchor A:\n    a: {0 - price}\n    b: {-5}\n";
    assert_eq!(property(source, "A", "a"), Value::Number(-5.0));
    assert_eq!(property(source, "A", "b"), Value::Number(-5.0));
}

#[test]
fn braces_that_are_not_an_expression_are_an_error() {
    assert!(error_codes("export a: {1 +}\n").contains(&"invalid-expression".to_string()));
    assert!(error_codes("export a: ${}\n").contains(&"empty-expression".to_string()));
    let source = "export anchor A:\n    a: Use the \\ {} \\ syntax\n";
    assert_eq!(text_of(&property(source, "A", "a")), "Use the {} syntax");
}

#[test]
fn a_comment_has_to_be_on_its_own_line() {
    let source = "export anchor A:\n    // a comment\n    url: https://example.com // not a comment\n";
    assert_eq!(
        text_of(&property(source, "A", "url")),
        "https://example.com // not a comment"
    );
}

#[test]
fn a_dependency_can_pick_which_packages_to_take() {
    let sandbox = Sandbox::new("dependency-packages");
    sandbox.file(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: .\n    entry: ./index.pi\n\n    dependencies:\n        - https://github.com/acme/kits\n            tag: v2\n            packages: [ui-kit]\n        - https://github.com/acme/other\n",
    );
    sandbox.file("index.pi", "export anchor A:\n    a: 1\n");
    let (project, diagnostics) = piton_compile::config::load(&sandbox.dir, None);
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    assert_eq!(project.dependencies.len(), 2);
    assert_eq!(project.dependencies[0].packages, Some(vec!["ui-kit".to_string()]));
    assert_eq!(project.dependencies[1].packages, None);
}

/// Without its entry, a project has no entry module. Nothing is reachable,
/// and the other modules still load when a caller includes them.
// piton: Build.entry
#[test]
fn a_missing_entry_is_a_diagnostic_and_no_panic() {
    let sandbox = Sandbox::new("missing-entry");
    sandbox.file("other.pi", "export anchor Other:\n    description: A file that stays.\n");
    let compilation = sandbox.compile("index.pi");
    assert_eq!(compilation.entry(), None);
    let found: Vec<_> = compilation.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(found.len() == 1 && found[0].code == "missing-entry" && found[0].help.is_some(), "{found:?}");
    assert!(piton_compile::reach::from_entry(&compilation).reached.is_empty());
    let mut project = Project::for_file(&sandbox.dir.join("index.pi"));
    project.source_root = sandbox.dir.clone();
    project.root = sandbox.dir.clone();
    let wide = Compilation::build_including(project, &[sandbox.dir.join("other.pi")]);
    assert!(wide.find_anchor("Other").is_some() && wide.entry().is_none());
    assert!(piton_compile::reach::from_entry_with_imports(&wide).reached.is_empty());
}

// -- fixes from the review of the language core -----------------------------

/// Compiles `source` as `main.pi` and gives all its diagnostics.
fn compiled(name: &str, files: &[(&str, &str)]) -> (Sandbox, Compilation) {
    let sandbox = Sandbox::new(name);
    for (path, contents) in files {
        sandbox.file(path, contents);
    }
    let compilation = sandbox.compile("main.pi");
    (sandbox, compilation)
}

fn variable(compilation: &Compilation, name: &str) -> Value {
    let def = compilation
        .store()
        .variables
        .iter()
        .find(|def| def.name == name)
        .unwrap_or_else(|| panic!("no variable `{name}`"));
    compilation.variables.get(&def.id).cloned().expect("a value")
}

fn errors_of(compilation: &Compilation) -> Vec<(String, String)> {
    compilation
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| (d.code.clone(), d.message.clone()))
        .collect()
}

// piton: Inference.description
#[test]
fn text_with_an_interpolation_is_never_read_as_a_literal_again() {
    let (_sandbox, compilation) = compiled(
        "interpolated-text",
        &[(
            "main.pi",
            "major: 1\nminor: 10\nflag: tr\nexport version: {major}.{minor}\nexport stringified: ${major}.${minor}\n\
             export word: {flag}ue\nexport joined: {1}{2}\nexport alone: {minor}\nexport plain: 1.5\n",
        )],
    );
    assert!(errors_of(&compilation).is_empty(), "{:?}", errors_of(&compilation));
    assert_eq!(variable(&compilation, "version"), Value::string("1.10"));
    assert_eq!(variable(&compilation, "stringified"), Value::string("1.10"));
    assert_eq!(variable(&compilation, "word"), Value::string("true"));
    assert_eq!(variable(&compilation, "joined"), Value::string("12"));
    // A value that is exactly one interpolation keeps its own type.
    assert_eq!(variable(&compilation, "alone"), Value::Number(10.0));
    assert_eq!(variable(&compilation, "plain"), Value::Number(1.5));
}

// piton: Expressions.description
#[test]
fn an_anchor_that_copies_itself_in_is_a_cyclic_value() {
    let (_sandbox, compilation) = compiled(
        "copy-cycle",
        &[(
            "main.pi",
            "export anchor A:\n    me: {this}\n    link: @{this}\n\nexport anchor B:\n    other: {C}\n\nexport anchor C:\n    back: See {B} here\n",
        )],
    );
    let found: Vec<_> = compilation.diagnostics.iter().filter(|d| d.code == "cyclic-value").collect();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().any(|d| d.message.contains("(A -> A)")), "{found:?}");
    assert!(found.iter().any(|d| d.message.contains("(B -> C -> B)")), "{found:?}");
    // The report is at the name of the property.
    let self_copy = found.iter().find(|d| d.message.contains("`A.me`")).expect("A.me");
    assert_eq!(self_copy.span.start, "export anchor A:\n    ".len());
    // The values end. Each renderer gets a value without the cycle.
    let a = compilation.find_anchor("A").expect("A");
    assert_eq!(compilation.properties(a).get("me"), Some(&Value::Null));
    assert!(matches!(compilation.properties(a).get("link"), Some(Value::Reference(_))));
    for name in ["A", "B", "C"] {
        let id = compilation.find_anchor(name).expect("anchor");
        let _ = json::value(&Value::Anchor(id), &compilation);
        let context = markdown::Context { anchors: &compilation, links: &markdown::NoLinks };
        let _ = markdown::document(id, &context);
    }
}

// piton: ImportExport.description
#[test]
fn a_name_can_be_bound_only_once_in_a_file() {
    let (_sandbox, compilation) = compiled(
        "duplicate-import",
        &[
            ("a.pi", "export ok: 1\n"),
            ("b.pi", "export x: 2\n"),
            ("main.pi", "from ./a import x\nfrom ./b import x\nexport y: {x}\n"),
        ],
    );
    let errors = errors_of(&compilation);
    assert!(errors.iter().any(|(code, _)| code == "unresolved-import"), "{errors:?}");
    assert!(errors.iter().any(|(code, _)| code == "duplicate-import"), "{errors:?}");
    // The message names the module as the source writes it.
    let unresolved = errors.iter().find(|(code, _)| code == "unresolved-import").expect("diagnostic");
    assert_eq!(unresolved.1, "`x` is not exported by `./a`");

    let (_sandbox, compilation) = compiled(
        "shadowed-import",
        &[("b.pi", "export x: 2\n"), ("main.pi", "from ./b import x\nx: 3\nexport y: {x}\n")],
    );
    let errors = errors_of(&compilation);
    assert!(errors.iter().any(|(code, _)| code == "duplicate-declaration"), "{errors:?}");

    // An alias keeps both.
    let (_sandbox, compilation) = compiled(
        "aliased-import",
        &[("b.pi", "export x: 2\n"), ("main.pi", "from ./b import x OtherX\nx: 3\nexport y: {x + OtherX}\n")],
    );
    assert!(errors_of(&compilation).is_empty(), "{:?}", errors_of(&compilation));
    assert_eq!(variable(&compilation, "y"), Value::Number(5.0));
}

// piton: Numbers.representation
#[test]
fn a_number_too_large_for_a_float_is_an_error() {
    let big = format!("1{}", "0".repeat(400));
    let (_sandbox, compilation) = compiled(
        "infinite",
        &[(
            "main.pi",
            &format!("export a: {{1{zeros} * 1{zeros}}}\nexport b: {big}\nexport c: {{a + 1}}\n", zeros = "0".repeat(200)),
        )],
    );
    let errors = errors_of(&compilation);
    let codes: Vec<&str> = errors.iter().map(|(code, _)| code.as_str()).collect();
    assert_eq!(codes, vec!["number-out-of-range", "number-out-of-range"], "{errors:?}");
    assert_eq!(piton_core::format_number(f64::INFINITY), "null");
}

// piton: UserDefinedKeywords.description
#[test]
fn a_keyword_has_one_meaning_in_a_file() {
    let (_sandbox, compilation) = compiled(
        "duplicate-keyword",
        &[(
            "main.pi",
            "export abstract anchor Skill as skill:\n    title:: string\nexport abstract anchor Other as skill:\n    t:: string\nexport skill S:\n    title: hi\n",
        )],
    );
    let errors = errors_of(&compilation);
    assert_eq!(errors.iter().filter(|(code, _)| code == "duplicate-keyword").count(), 1, "{errors:?}");
    // The first declaration keeps the keyword. Thus `S` needs only `title`.
    assert!(!errors.iter().any(|(code, _)| code == "unimplemented-property"), "{errors:?}");

    let (_sandbox, compilation) = compiled(
        "own-keyword-wins",
        &[
            ("k.pi", "export abstract anchor Used as skill:\n    other:: string\n"),
            ("main.pi", "use ./k\nexport abstract anchor Own as skill:\n    title:: string\nexport skill S:\n    title: hi\n"),
        ],
    );
    assert!(errors_of(&compilation).is_empty(), "{:?}", errors_of(&compilation));
    let s = compilation.find_anchor("S").expect("S");
    let own = compilation.find_anchor("Own").expect("Own");
    assert!(compilation.store().inherits_from(s, own));
}

#[test]
fn a_failed_value_gives_one_error_and_no_more() {
    let source = "export a: {!!1}\nx:\n    a: 1\nexport d: {x.a.a.a}\nexport e: {nope + 1}\nexport f: {e + 1}\n\
                  export g: {p + 1}\nexport p: {g + 1}\n";
    let (_sandbox, compilation) = compiled("cascade", &[("main.pi", source)]);
    let errors = errors_of(&compilation);
    let codes: Vec<&str> = errors.iter().map(|(code, _)| code.as_str()).collect();
    assert_eq!(codes, vec!["invalid-operand", "invalid-access", "unresolved-symbol", "cyclic-value"], "{errors:?}");
    // A cycle of variables shows its chain, as a cycle of properties does.
    let cycle = &errors.iter().find(|(code, _)| code == "cyclic-value").expect("cycle").1;
    assert!(cycle.contains("(g -> p -> g)"), "{cycle}");

    let (_sandbox, compilation) = compiled(
        "property-cycle",
        &[("main.pi", "export anchor A:\n    x: {B.y + 1}\n\nexport anchor B:\n    y: {A.x + 1}\n")],
    );
    let found: Vec<_> = compilation.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "cyclic-value");
    assert!(found[0].message.contains("(A.x -> B.y -> A.x)"), "{}", found[0].message);
    // The report is at the property, not at the anchor.
    assert_eq!(found[0].span.start, "export anchor A:\n    ".len());
}

// piton: Expressions.description
#[test]
fn deep_inputs_give_errors_and_do_not_crash() {
    // The editor compiles on threads with a stack of 2 MiB. A build without
    // optimization has larger frames, so it gets the 8 MiB of a main thread.
    let stack = if cfg!(debug_assertions) { 8 } else { 2 } * 1024 * 1024;
    let result = std::thread::Builder::new()
        .stack_size(stack)
        .spawn(|| {
            // Each value reads the next one. Thus the first read goes down
            // the full chain.
            let mut chain = String::from("export first: {v0}\n");
            for index in 0..2_000 {
                chain.push_str(&format!("v{index}: {{v{} + 1}}\n", index + 1));
            }
            chain.push_str("v2000: 1\n");
            let mut inheritance = String::from("anchor A0:\n    x: 1\n");
            for index in 1..2_000 {
                inheritance.push_str(&format!("anchor A{index} extends A{}:\n    x: {{super.x + 1}}\n", index - 1));
            }
            inheritance.push_str("export anchor Last extends A1999:\n    y: 1\n");
            let mut cycle = String::new();
            for index in 0..5_000 {
                cycle.push_str(&format!("anchor C{index} extends C{}:\n    x: 1\n", (index + 1) % 5_000));
            }
            let sources = [
                ("brackets", format!("export a: {{{}1{}}}\n", "[".repeat(20_000), "]".repeat(20_000))),
                ("bangs", format!("export a: {{{}true}}\n", "!".repeat(20_000))),
                ("chain", chain),
                ("inheritance", inheritance),
            ];
            for (name, source) in &sources {
                let (_sandbox, compilation) = compiled(name, &[("main.pi", source)]);
                let errors = errors_of(&compilation);
                assert!(errors.iter().any(|(code, _)| code == "too-deep"), "{name}: {errors:?}");
            }
            // piton: Whitespace.depth
            let steps = |line: &dyn Fn(usize) -> String, levels: usize| (0..levels).map(|level| format!("{}{}\n", " ".repeat(level + 1), line(level))).collect::<String>();
            let blocks = |levels: usize| {
                [
                    ("lists", format!("export a:\n{}export b: 2\n", steps(&|_| "- x".into(), levels))),
                    ("properties", format!("export a:\n{}export b: 2\n", steps(&|level| if level + 1 == levels { "p: 1".into() } else { format!("p{level}:") }, levels))),
                    ("inline", format!("export a: {}x{}\nexport b: 2\n", "[".repeat(levels), "]".repeat(levels))),
                ]
            };
            for (name, source) in blocks(2_000) {
                let (_sandbox, compilation) = compiled(name, &[("main.pi", &source)]);
                let errors = errors_of(&compilation);
                assert_eq!(errors.iter().map(|(code, _)| code.as_str()).collect::<Vec<_>>(), ["too-deep"], "{name}: {errors:?}");
                assert_eq!(variable(&compilation, "b"), Value::Number(2.0), "{name}: the rest of the file is read");
            }
            for (name, source) in blocks(100) {
                let (_sandbox, compilation) = compiled(name, &[("main.pi", &source)]);
                assert!(compilation.diagnostics.is_empty(), "{name}: {:?}", compilation.diagnostics);
            }
            let (_sandbox, compilation) = compiled("long-cycle", &[("main.pi", &cycle)]);
            let errors = errors_of(&compilation);
            assert_eq!(errors.iter().filter(|(code, _)| code == "inheritance-cycle").count(), 5_000);
        })
        .expect("thread")
        .join();
    assert!(result.is_ok());
}

// piton: FilesAndModules.SourceFilesAndModules
#[test]
fn a_byte_order_mark_at_the_start_is_ignored() {
    let (_sandbox, compilation) = compiled("bom", &[("main.pi", "\u{FEFF}export a: 1\n")]);
    assert!(compilation.diagnostics.is_empty(), "{:?}", compilation.diagnostics);
    assert_eq!(variable(&compilation, "a"), Value::Number(1.0));
}

#[test]
fn an_unclosed_string_or_escape_is_named_as_such() {
    let codes = error_codes("export a: {\"unterminated}\nexport b: \\ abc\n");
    assert_eq!(codes, vec!["unterminated-string", "unterminated-escape"]);
}

// piton: Whitespace.depth
#[test]
fn the_deepest_block_compiles_on_a_small_stack() {
    let result = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            // The body of the anchor and the value are the first two levels.
            for (line, last) in [("- item", "- end"), ("key:", "key: end")] {
                let lines: String = (2..100).map(|level| format!("{}{}\n", "    ".repeat(level), if level == 99 { last } else { line })).collect();
                let json = compile_to_json(&format!("export anchor Deep:\n    value:\n{lines}"), "Deep");
                assert!(json.contains("end"), "{json}");
            }
        })
        .expect("thread")
        .join();
    assert!(result.is_ok());
}
