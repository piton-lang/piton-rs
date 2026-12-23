//! The tests that the user writes, edits and deletes: their names, files and
//! text. A model only names the file of a new one.

// piton: ChatTesting.writing
// piton: ChatTesting.managing

use std::collections::BTreeSet;
use std::path::{Component, Path};

use piton_query::snapshot::SpecSnapshot;
use piton_source::edit::{self, FileChange};
use piton_syntax::ast::{AnchorDecl, BlockItem, Item, ValueNode};

/// The file of a test that no answer placed, below the specification root.
const GENERAL: &str = "tests/General.pi";

/// The space for the files of the specification in the request, in bytes.
const ROOM: usize = 24_000;

const REFUSED: &str = "Piton cannot hold this as it is. Write it in other words.";

#[derive(Debug, Clone, PartialEq)]
pub struct NewTest {
    pub statement: String,
    /// `spec`, `code` or `both`.
    pub against: String,
}

/// A test that is in its file.
#[derive(Debug, Clone)]
pub struct Saved {
    pub name: String,
    pub change: FileChange,
}

/// A name from the words of the statement.
fn name(statement: &str, taken: &BTreeSet<String>) -> String {
    const QUIET: [&str; 24] = ["a", "an", "the", "of", "to", "in", "on", "at", "by", "for", "is", "are", "be", "it", "its", "that", "this", "with", "and", "or", "must", "should", "will", "can"];
    let words = statement.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    let mut out = String::new();
    for word in words.filter(|w| !QUIET.contains(&w.to_lowercase().as_str())).take(6) {
        if out.len() + word.len() > 48 {
            break;
        }
        out.push_str(&word[..1].to_uppercase());
        out.push_str(&word[1..]);
    }
    if !out.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.insert_str(0, "Test");
    }
    let free = |name: &String| !taken.contains(name);
    if free(&out) { out } else { (2..).map(|n| format!("{out}{n}")).find(free).unwrap() }
}

/// The question for the model: the statement and the files with their
/// declarations.
pub fn question(root: &Path, test: &NewTest) -> String {
    let tools = piton_dev::tools::Tools::new(root);
    let all = tools.snapshot();
    let base = specification(root, &tools);
    let mut files: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    for (key, declaration) in &all.declarations {
        if let Some((file, name)) = key.rsplit_once('#').filter(|(f, _)| f.ends_with(".pi") && inside(f, &base)) {
            files.entry(file).or_default().push(if crate::handover::is_test(declaration, &all) { format!("{name} (test)") } else { name.to_string() });
        }
    }
    let mut list = String::new();
    for (file, names) in &files {
        let line = format!("- {file}: {}\n", crate::text::truncate(&names.join(", "), 400, "…"));
        if list.len() + line.len() > ROOM {
            break;
        }
        list.push_str(&line);
    }
    let against = match test.against.as_str() {
        "spec" => "the specification",
        "code" => "the implementation",
        _ => "the specification and the implementation",
    };
    format!("The specification root is {base}/.\n\nIts files and their declarations:\n{list}\nThe test, which is judged against {against}:\n{}\n\nForm of the answer: {{\"file\": \"{base}/tests/Subject.pi\"}}", test.statement)
}

/// The specification root, relative to the project.
fn specification(root: &Path, tools: &piton_dev::tools::Tools) -> String {
    let source = tools.workspace.project().0.source_root;
    let relative = source.strip_prefix(&tools.workspace.root).or_else(|_| source.strip_prefix(root)).unwrap_or(Path::new(""));
    let text = relative.to_string_lossy().replace('\\', "/");
    if text.is_empty() { ".".into() } else { text.trim_start_matches("./").to_string() }
}

fn inside(file: &str, base: &str) -> bool {
    base == "." || file.strip_prefix(base).is_some_and(|rest| rest.starts_with('/'))
}

/// The file in the answer of the model, when a test can go there.
fn place(answer: &str, base: &str) -> Option<String> {
    let json = answer.get(answer.find('{')?..=answer.rfind('}')?)?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let file = value["file"].as_str()?.trim().trim_start_matches("./").to_string();
    let plain = Path::new(&file).components().all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.')));
    let clean = file.chars().all(|c| c.is_alphanumeric() || "/._- ".contains(c));
    (plain && clean && file.ends_with(".pi") && !file.ends_with("piton.config.pi") && inside(&file, base)).then_some(file)
}

/// The declaration. The raw form keeps words that Piton reads as syntax.
fn declaration(name: &str, test: &NewTest, raw: bool) -> String {
    format!("export test {name}:\n{}\n    against: {}\n", expects(std::slice::from_ref(&test.statement), raw), test.against)
}

fn expects(statements: &[String], raw: bool) -> String {
    match statements {
        [one] if raw => format!("    expects:\n        \\\\\\\n        {one}\n        \\\\\\"),
        [one] => format!("    expects:\n        {one}"),
        many => format!("    expects:\n{}", many.iter().map(|s| format!("        - {s}")).collect::<Vec<_>>().join("\n")),
    }
}

/// The text of the file with the new test at its end.
fn with(before: Option<&str>, declaration: &str) -> String {
    let before = before.unwrap_or("").trim_end();
    let import = "use @piton/test";
    let has = before.lines().any(|l| l.trim() == import);
    let mut out = String::new();
    if !has {
        out.push_str(import);
        out.push_str("\n\n");
    }
    if !before.is_empty() {
        out.push_str(before);
        out.push_str("\n\n");
    }
    out + declaration
}

/// Puts the test in its file. Nothing changes when the specification would
/// get an error or the test would get other words.
pub fn save(root: &Path, test: &NewTest, answer: Option<&str>) -> Result<Saved, String> {
    let statement = test.statement.split_whitespace().collect::<Vec<_>>().join(" ");
    let test = NewTest { statement, ..test.clone() };
    let tools = piton_dev::tools::Tools::new(root);
    let (all, errors) = (tools.snapshot(), tools.all_errors().len());
    let base = specification(root, &tools);
    let general = if base == "." { GENERAL.to_string() } else { format!("{base}/{GENERAL}") };
    let file = answer.and_then(|a| place(a, &base)).unwrap_or(general);
    let path = edit::resolve(root, Path::new(&file), false)?;
    let before = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("cannot read {file}: {error}")),
    };
    let taken = all.declarations.keys().map(|k| crate::ledger::short(k).to_string()).collect();
    let name = name(&test.statement, &taken);
    let contents = [false, true].map(|raw| with(before.as_deref(), &declaration(&name, &test, raw)));
    let change = commit(root, &file, before.as_deref(), contents.map(Some).into(), errors, |all| holds(all, &name, &test))?;
    Ok(Saved { name, change })
}

/// Writes the first content that gives no new error and holds what it must.
/// `None` deletes the file. Without such a content the file stays as it was.
fn commit(root: &Path, file: &str, before: Option<&str>, contents: Vec<Option<String>>, errors: usize, holds: impl Fn(&SpecSnapshot) -> bool) -> Result<FileChange, String> {
    let path = edit::resolve(root, Path::new(file), false)?;
    let tools = piton_dev::tools::Tools::new(root);
    for content in contents {
        let op = match content {
            Some(text) => edit::Op::Write { path: path.clone(), content: piton_syntax::format::format(&text, &path) },
            None => edit::Op::Delete { path: path.clone() },
        };
        let expected = [(path.clone(), before.map(|t| piton_source::revision(t.as_bytes())))].into();
        let set = edit::ChangeSet { ops: vec![op], expected, require_observation: true };
        let change = edit::plan(root, &set).and_then(|plan| edit::apply(&plan)).map_err(|e| e.to_string())?.pop().ok_or("This changes nothing.")?;
        if tools.all_errors().len() <= errors && holds(&tools.snapshot()) {
            return Ok(change);
        }
        // The file gets its old text.
        match before {
            Some(text) => std::fs::write(&path, text).map_err(|e| format!("cannot restore {file}: {e}"))?,
            None => {
                let _ = std::fs::remove_file(&path);
                // Only an empty directory goes.
                let _ = path.parent().map(std::fs::remove_dir);
            }
        }
    }
    Err(REFUSED.into())
}

/// A test of the project, as the list and the dialog show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub name: String,
    pub file: String,
    /// The statements as the specification resolves them.
    pub shown: Vec<String>,
    /// The statements as the file has them, with their references. `None` is
    /// a form that the dialog cannot show.
    pub statements: Option<Vec<String>>,
    /// `None` leaves the side to the settings of the project.
    pub against: Option<String>,
}

/// The parts of a test that the dialog changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Parts {
    pub name: String,
    pub statements: Vec<String>,
    pub against: Option<String>,
}

/// Every test of the project, by file and in the order of the file.
pub fn list(root: &Path) -> Vec<Known> {
    let all = piton_dev::tools::Tools::new(root).snapshot();
    let mut files: std::collections::BTreeMap<String, Vec<(usize, Known)>> = Default::default();
    let mut sources: std::collections::BTreeMap<String, String> = Default::default();
    for test in crate::handover::tests(&all) {
        let Some((file, name)) = test.key.rsplit_once('#') else { continue };
        let source = sources.entry(file.to_string()).or_insert_with(|| std::fs::read_to_string(root.join(file)).unwrap_or_default());
        let shown = resolved(test);
        let parsed = piton_syntax::parser::parse(source, Path::new(file)).file;
        let Some(anchor) = parsed.anchors().find(|a| a.name == name) else { continue };
        let known = Known { name: name.into(), file: file.into(), statements: statements(source, anchor, &shown), shown, against: test.resolved.get("against").and_then(|v| v.as_str()).map(str::to_string) };
        files.entry(file.to_string()).or_default().push((anchor.span.start, known));
    }
    files
        .into_values()
        .flat_map(|mut tests| {
            tests.sort_by_key(|(start, _)| *start);
            tests.into_iter().map(|(_, known)| known)
        })
        .collect()
}

fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn resolved(test: &piton_query::snapshot::DeclSnapshot) -> Vec<String> {
    match test.resolved.get("expects") {
        Some(serde_json::Value::Array(items)) => items.iter().map(|i| plain(i.as_str().unwrap_or_default())).collect(),
        Some(serde_json::Value::String(text)) => vec![plain(text)],
        _ => Vec::new(),
    }
}

/// The statements in the source of a test. A test that inherits them has
/// the resolved ones.
fn statements(source: &str, anchor: &AnchorDecl, shown: &[String]) -> Option<Vec<String>> {
    let usable = !shown.is_empty() && shown.iter().all(|s| !s.is_empty());
    let Some(property) = anchor.body.properties().find(|p| p.name == "expects") else {
        return usable.then(|| shown.to_vec());
    };
    let found = match text(source, &property.value) {
        Some(one) => vec![one],
        None => {
            let items = &property.value.block.as_ref().filter(|_| property.value.inline.is_none())?.items;
            items.iter().map(|i| if let BlockItem::ListItem(item) = i { text(source, &item.value) } else { None }).collect::<Option<Vec<_>>>()?
        }
    };
    // Without a reference, the source must say what the resolved test says.
    let same = found.len() == shown.len() && found.iter().zip(shown).all(|(a, b)| a == b || a.contains('{'));
    (usable && same).then_some(found)
}

/// The words of a value that is only prose, or only one raw block.
fn text(source: &str, value: &ValueNode) -> Option<String> {
    if value.inline_list.is_some() {
        return None;
    }
    let mut out: Vec<String> = value.inline.iter().map(|l| source[l.span.start..l.span.end].to_string()).collect();
    for item in value.block.iter().flat_map(|b| &b.items) {
        match item {
            BlockItem::Prose(lines) => out.push(source[lines.span.start..lines.span.end].to_string()),
            BlockItem::Escape(raw) if out.is_empty() => out.push(raw.lines.join(" ")),
            _ => return None,
        }
    }
    let out = plain(&out.join(" "));
    (!out.is_empty()).then_some(out)
}

/// The source and the number of errors, when the test is still as `known`
/// says.
fn current(root: &Path, known: &Known) -> Result<(String, usize), String> {
    if !list(root).contains(known) {
        return Err("The test changed in its file after you opened it. Open it again.".into());
    }
    let source = std::fs::read_to_string(root.join(&known.file)).map_err(|e| format!("cannot read {}: {e}", known.file))?;
    Ok((source, piton_dev::tools::Tools::new(root).all_errors().len()))
}

/// Changes the parts of a test in its file. The rest of the file stays.
pub fn change(root: &Path, known: &Known, new: &Parts) -> Result<Saved, String> {
    let new = Parts { name: new.name.trim().into(), statements: new.statements.iter().map(|s| plain(s)).filter(|s| !s.is_empty()).collect(), against: new.against.clone() };
    if new.statements.is_empty() {
        return Err("A test needs a statement.".into());
    }
    if !new.name.starts_with(|c: char| c.is_ascii_alphabetic()) || !new.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("A name has only letters and digits, and starts with a letter.".into());
    }
    let (source, errors) = current(root, known)?;
    let key = format!("{}#{}", known.file, new.name);
    let all = piton_dev::tools::Tools::new(root).snapshot();
    if new.name != known.name && all.declarations.contains_key(&key) {
        return Err(format!("{} already has a declaration with the name {}.", known.file, new.name));
    }
    let file = piton_syntax::parser::parse(&source, Path::new(&known.file)).file;
    let anchor = file.anchors().find(|a| a.name == known.name).ok_or("The test is gone.")?;
    let words = known.statements.as_ref() != Some(&new.statements);
    let build = |raw: bool| {
        let mut parts: Vec<(usize, usize, String)> = Vec::new();
        // A property that the test does not have goes below its name.
        let below = source[anchor.name_span.end..].find('\n').map_or(source.len(), |i| anchor.name_span.end + i + 1);
        let mut put = |name: &str, text: String| match anchor.body.properties().find(|p| p.name == name) {
            Some(p) => parts.push((p.span.start, p.span.end, text)),
            None => parts.push((below, below, format!("{text}\n"))),
        };
        if words {
            put("expects", expects(&new.statements, raw));
        }
        if let Some(side) = new.against.as_ref().filter(|_| new.against != known.against) {
            put("against", format!("    against: {side}"));
        }
        parts.push((anchor.name_span.start, anchor.name_span.end, new.name.clone()));
        parts.sort_by_key(|(start, ..)| std::cmp::Reverse(*start));
        let mut out = source.clone();
        for (start, end, text) in parts {
            out.replace_range(start..end, &text);
        }
        Some(out)
    };
    // A statement with references resolves to other words than its source.
    let refers = known.statements.iter().flatten().zip(&known.shown).any(|(a, b)| a != b);
    let holds = |all: &SpecSnapshot| {
        all.declarations.get(&key).is_some_and(|d| {
            let side = d.resolved.get("against").and_then(|v| v.as_str()).map(str::to_string);
            let text = resolved(d);
            crate::handover::is_test(d, all) && side == new.against && if words { text == new.statements || refers && text.len() == new.statements.len() } else { text == known.shown }
        })
    };
    if !words && new.name == known.name && new.against == known.against {
        return Err("This changes nothing.".into());
    }
    let contents = if words { vec![build(false), build(true)] } else { vec![build(false)] };
    let change = commit(root, &known.file, Some(&source), contents, errors, holds).map_err(|why| {
        if why == REFUSED && new.name != known.name { format!("{why} The name can also be in use by another declaration.") } else { why }
    })?;
    Ok(Saved { name: new.name, change })
}

/// Deletes a test with the comment above it, and a file that then has no
/// declaration.
pub fn delete(root: &Path, known: &Known) -> Result<Saved, String> {
    let (source, errors) = current(root, known)?;
    let file = piton_syntax::parser::parse(&source, Path::new(&known.file)).file;
    let anchor = file.anchors().find(|a| a.name == known.name).ok_or("The test is gone.")?;
    let mut start = anchor.span.start;
    while start > 0 {
        let line = source[..start - 1].rfind('\n').map_or(0, |i| i + 1);
        if !source[line..start].trim_start().starts_with("//") {
            break;
        }
        start = line;
    }
    let others = file.items.iter().any(|i| !matches!(i, Item::Use(_) | Item::From(_)) && i.span() != anchor.span);
    let rest = others.then(|| format!("{}\n\n{}", source[..start].trim_end(), source[anchor.span.end..].trim_start()).trim_start().to_string());
    let key = format!("{}#{}", known.file, known.name);
    let change = commit(root, &known.file, Some(&source), vec![rest], errors, |all| !all.declarations.contains_key(&key))
        .map_err(|why| if why == REFUSED { "Another file needs this test, so it stays.".into() } else { why })?;
    Ok(Saved { name: known.name.clone(), change })
}

/// True when the specification has the test with the exact words.
fn holds(all: &SpecSnapshot, name: &str, test: &NewTest) -> bool {
    let found = all.declarations.iter().find(|(key, _)| crate::ledger::short(key) == name).map(|(_, d)| d);
    found.is_some_and(|d| {
        let text = d.resolved.get("expects").and_then(|v| v.as_str()).unwrap_or_default();
        crate::handover::is_test(d, all) && text.split_whitespace().eq(test.statement.split_whitespace())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(statement: &str) -> NewTest {
        NewTest { statement: statement.into(), against: "both".into() }
    }

    #[test]
    fn a_test_keeps_the_words_of_the_user_and_goes_to_the_named_file() {
        let root = std::env::temp_dir().join(format!("piton-chat-new-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("spec")).unwrap();
        let root = piton_compile::paths::canonicalize(&root).unwrap();
        std::fs::write(root.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n").unwrap();
        std::fs::write(root.join("spec/index.pi"), "export anchor Counter:\n    description: It starts at zero.\n").unwrap();
        let asked = question(&root, &test("It stays"));
        assert!(asked.contains("- spec/index.pi: Counter\n") && asked.contains("It stays"), "{asked}");

        let first = save(&root, &test("The counter never goes below zero"), Some("{\"file\": \"spec/tests/Counter.pi\"}")).unwrap();
        assert_eq!((first.name.as_str(), first.change.path.as_str(), first.change.action), ("CounterNeverGoesBelowZero", "spec/tests/Counter.pi", "created"));
        // The same words get another name, and the file keeps what it has.
        let again = save(&root, &test("The counter never goes below zero"), Some("{\"file\": \"spec/tests/Counter.pi\"}")).unwrap();
        assert_eq!((again.name.as_str(), again.change.action), ("CounterNeverGoesBelowZero2", "modified"));
        // Words that Piton reads as syntax stay as they are.
        for awkward in ["Note: the {name} field shows \"x\" // and more", "- is a list", "@{Counter} agrees with itself", "5"] {
            let saved = save(&root, &test(awkward), None).unwrap();
            assert_eq!(saved.change.path, "spec/tests/General.pi", "{awkward}");
        }
        let text = std::fs::read_to_string(root.join("spec/tests/Counter.pi")).unwrap();
        assert!(text.matches("use @piton/test").count() == 1 && text.contains("    against: both"), "{text}");
        assert!(piton_dev::tools::Tools::new(&root).all_errors().is_empty());

        // No form holds these words, so nothing changes.
        assert!(save(&root, &test("\\\\\\"), Some("{\"file\": \"spec/other/New.pi\"}")).is_err());
        assert!(!root.join("spec/other").exists());
        // An answer cannot leave the specification.
        for bad in ["../x.pi", "src/x.pi", "spec/../x.pi", "/etc/x.pi", "spec/x.rs", "specs/x.pi", "spec/.x/y.pi"] {
            assert_eq!(place(&format!("{{\"file\": \"{bad}\"}}"), "spec"), None, "{bad}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_edit_changes_only_its_parts_and_a_deletion_leaves_the_rest() {
        let root = std::env::temp_dir().join(format!("piton-chat-edit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("spec/tests")).unwrap();
        let root = piton_compile::paths::canonicalize(&root).unwrap();
        let file = root.join("spec/tests/Counter.pi");
        std::fs::write(root.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n").unwrap();
        std::fs::write(root.join("spec/index.pi"), "export anchor Counter:\n    description: It starts at zero.\n    start: 7\n").unwrap();
        std::fs::write(&file, "use @piton/test\nfrom ../index import Counter\n\n// Keep me.\nexport test First:\n    tags: [a]\n    expects:\n        It starts at {Counter.start}\n        and stays\n\n// With its test.\nexport test Many:\n    expects:\n        - One holds\n        - Two holds\n    against: code\n\nexport test Odd:\n    expects:\n        An intro\n\n        - with a list\n").unwrap();
        let read = || std::fs::read_to_string(&file).unwrap();
        let find = |name: &str| list(&root).into_iter().find(|t| t.name == name).unwrap();
        assert_eq!(list(&root).iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["First", "Many", "Odd"]);
        let first = find("First");
        assert_eq!(first.statements.as_deref(), Some(&["It starts at {Counter.start} and stays".to_string()][..]));
        assert_eq!((first.shown[0].as_str(), &first.against), ("It starts at 7 and stays", &None));
        assert_eq!(find("Odd").statements, None, "the dialog cannot show this form");

        // The reference, the tags and the comments stay.
        let parts = Parts { name: "Start".into(), statements: vec!["It always starts at {Counter.start}".into()], against: Some("spec".into()) };
        change(&root, &first, &parts).unwrap();
        let text = read();
        assert!(text.contains("// Keep me.\nexport test Start:") && text.contains("tags: [a]") && text.contains("It always starts at {Counter.start}") && text.contains("against: spec"), "{text}");
        assert_eq!(find("Start").shown, ["It always starts at 7"]);
        assert!(change(&root, &first, &parts).unwrap_err().contains("changed in its file"));

        // A list keeps its form, and an empty field goes.
        let many = find("Many");
        let of = |statements: &[&str]| Parts { name: "Many".into(), statements: statements.iter().map(|s| s.to_string()).collect(), against: Some("code".into()) };
        change(&root, &many, &of(&["One holds", "Two is new", "", "Three holds"])).unwrap();
        assert_eq!(find("Many").shown, ["One holds", "Two is new", "Three holds"]);
        assert!(change(&root, &find("Many"), &of(&["", " "])).is_err());
        assert!(change(&root, &find("Many"), &Parts { name: "Start".into(), ..of(&["x"]) }).unwrap_err().contains("already"));

        // A name that another file uses stays.
        std::fs::write(root.join("spec/other.pi"), "from ./tests/Counter import Many\n\nexport anchor Other:\n    see: @{Many}\n").unwrap();
        let before = read();
        assert!(change(&root, &find("Many"), &Parts { name: "Renamed".into(), ..of(&["One holds"]) }).is_err());
        assert!(delete(&root, &find("Many")).unwrap_err().contains("needs this test"));
        assert_eq!(read(), before);
        std::fs::remove_file(root.join("spec/other.pi")).unwrap();

        delete(&root, &find("Many")).unwrap();
        assert!(!read().contains("With its test") && read().contains("Keep me"), "{}", read());
        delete(&root, &find("Start")).unwrap();
        delete(&root, &find("Odd")).unwrap();
        assert!(!file.exists(), "an empty file goes");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
