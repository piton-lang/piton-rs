//! What Piton Chat knows about Piton: the specification of Piton itself, as
//! entries of the knowledge list.
//!
//! piton: InstructionLibrary.knowledge
//!
//! The binary embeds `spec/scope` and compiles it once. Each declaration
//! gives one entry. Its name, its sentence and its references come from the
//! declaration, so no other document can differ from it. The commands, the
//! keys and the themes come from the program itself.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use piton_query::{Decl, Model};
use serde_json::Value as Json;

use crate::guidance::{self, Entry, Role};

/// The origin of the entries.
pub const ORIGIN: &str = "the specification of Piton";

/// The start of the name of each entry. A project can have the same names.
pub const PREFIX: &str = "piton/";

/// The directory of the groups.
const SCOPE: &str = "spec/scope/";

/// The group of the commands, with the facts of the program.
const COMMANDS: &str = "tooling/cli";

/// An entry with more tokens gives its description and its parts.
const LARGE: u64 = 1_800;

/// The most characters of the first text in a sentence.
const SENTENCE: usize = 220;

/// The most names of parts in a sentence.
const PARTS: usize = 12;

/// A part with a name that more entries have says nothing about one of them.
const COMMON: usize = 4;

/// The group of a file: its directory below the scope. The directories of
/// the language and below a group with few files join their parent.
fn group(file: &str) -> String {
    let parts: Vec<&str> = file.trim_start_matches(SCOPE).split('/').collect();
    let depth = if parts[0] == "tooling" && parts.get(1).is_some_and(|p| *p == "cli" || *p == "editors") { 2 } else { 1 };
    parts[..depth.min(parts.len() - 1)].join("/")
}

/// The name of the discipline of a group, such as `PitonBelaySpecification`.
fn discipline(group: &str) -> String {
    let mut out = String::from("Piton");
    for word in group.rsplit('/').next().unwrap_or(group).split('-') {
        let mut chars = word.chars();
        out.extend(chars.next().into_iter().flat_map(char::to_uppercase).chain(chars));
    }
    out.push_str("Specification");
    out
}

/// The first text of a value, in source order.
pub(crate) fn first_text(value: &Json) -> Option<String> {
    match value {
        Json::String(text) => Some(text.clone()).filter(|t| !t.trim().is_empty() && !t.trim_start().starts_with("```")),
        Json::Array(items) => items.iter().find_map(first_text),
        Json::Object(map) if map.contains_key("$ref") => None,
        Json::Object(map) => map.values().find_map(first_text),
        _ => None,
    }
}

/// The first sentence of a text, up to a bound.
pub(crate) fn sentence(text: &str) -> String {
    let text = text.split("```").next().unwrap_or(text).split("\n\n").next().unwrap_or(text).split_whitespace().collect::<Vec<_>>().join(" ");
    let first = text.split_inclusive(". ").next().unwrap_or("").trim().trim_end_matches([':', '.']);
    match first.char_indices().nth(SENTENCE) {
        Some((at, _)) => format!("{} ...", first[..at].rsplit_once(' ').map(|(a, _)| a).unwrap_or(&first[..at])),
        None => first.to_string(),
    }
}

/// Collects the targets of the references of a value.
fn targets(value: &Json, out: &mut BTreeSet<String>) {
    match value {
        Json::String(text) => {
            for part in text.split("@{").skip(1) {
                let key = part.split('}').next().unwrap_or("");
                out.insert(key.rsplit('#').next().unwrap_or(key).split('.').next().unwrap_or("").to_string());
            }
        }
        Json::Array(items) => items.iter().for_each(|i| targets(i, out)),
        Json::Object(map) => {
            if let Some(key) = map.get("$ref").and_then(Json::as_str) {
                out.insert(key.rsplit('#').next().unwrap_or(key).split('.').next().unwrap_or("").to_string());
            }
            map.values().for_each(|v| targets(v, out));
        }
        _ => {}
    }
}

/// The discipline that holds the groups in the knowledge tree.
const ITSELF: &str = "PitonItself";

fn entry(name: &str, level: &str, summary: String) -> Entry {
    let within = (level == "discipline").then(|| ITSELF.to_string());
    let roles = [Role::Author, Role::Implementer, Role::Reviewer].iter().map(|r| r.as_str().to_string()).collect();
    Entry { name: name.into(), level: level.into(), summary, origin: ORIGIN.into(), file: "spec".into(), roles, order: 50.0, within, ..Entry::default() }
}

/// An entry with its text, its size and its parts.
fn filled(name: &str, discipline: &str, summary: String, properties: Vec<(String, Json)>) -> Entry {
    let mut out = entry(&format!("{PREFIX}{name}"), "reference", summary);
    out.discipline = Some(discipline.into());
    out.text = guidance::render(&properties);
    out.tokens = crate::usage::estimate_tokens(&out.text);
    out.fingerprint = piton_source::revision(out.text.as_bytes());
    out.properties = properties;
    if out.tokens > LARGE && out.properties.len() > 1 {
        let parts: Vec<String> = out.properties.iter().map(|(k, _)| format!("- {}.{k} (~{} tokens)", out.name, crate::usage::estimate_tokens(&out.property(k).unwrap_or_default()))).collect();
        let lead = out.properties.iter().find(|(k, _)| k == "description").and_then(|_| out.property("description")).unwrap_or_else(|| out.summary.clone());
        out.brief = Some(format!("{lead}\n\nRead a part with guidance_query:\n{}", parts.join("\n")));
    }
    out
}

/// The facts about Piton Chat that the program itself holds.
fn program() -> Vec<Entry> {
    use crate::tui::views::{commands as slash, KEYS};
    let of = |name: &str, summary: &str, text: String| filled(name, &discipline(COMMANDS), summary.into(), vec![("text".into(), text.into())]);
    let commands = slash().map(|(name, args, help)| format!("- {}: {help}\n", format!("{name} {args}").trim())).collect();
    let keys = KEYS.iter().map(|(task, keys)| format!("{task}:\n{}\n", keys.iter().map(|(key, help)| format!("- {key}: {help}\n")).collect::<String>())).collect();
    let mut out = vec![of("ChatCommands", "Each slash command that the user can type in Piton Chat, with what it does.", commands), of("ChatKeys", "Each keyboard shortcut of Piton Chat.", keys)];
    if let Ok(themes) = crate::tui::palette::themes() {
        let lines: String = themes.order.iter().filter_map(|n| themes.palettes.get(n)).map(|p| format!("- {} ({}){}\n", p.name, p.title, if p.name == themes.default { ", the default" } else { "" })).collect();
        out.push(of("ChatThemes", "The colour theme of Piton Chat.", format!("Piton Chat has no choice of themes. Its theme is:\n{lines}\nThe value plain of appearance.theme in the user file, or the variable NO_COLOR, turns the colours off.")));
    }
    out
}

/// The discipline of the files that declare the keywords.
const KEYWORDS: &str = "PitonKeywordFiles";

/// The bundled files that declare the keywords, with their source.
// piton: InstructionLibrary.knowledge
fn keyword_files() -> Vec<Entry> {
    let mut out = Vec::new();
    let modules: Vec<_> = piton_compile::prelude::module_sources().into_iter().collect();
    let plain = |source: &str| source.replace(['\u{e000}', '\u{e001}'], "").trim().to_string();
    for (path, source) in modules.iter().map(|(p, s)| (p.to_string(), s.to_string())) {
        // Each declaration, with its keyword when it gives one.
        let declared: Vec<String> = source
            .lines()
            .filter_map(|l| l.strip_prefix("export "))
            .filter_map(|l| l.split_once("anchor ").map(|(_, rest)| rest).or_else(|| l.strip_prefix("piton-plugin ")))
            .map(|rest| {
                let name = rest.split([' ', ':']).next().unwrap_or("");
                match rest.split_once(" as ") {
                    Some((_, keyword)) => format!("{} ({name})", keyword.trim_end_matches(':')),
                    None => name.to_string(),
                }
            })
            .collect();
        if declared.is_empty() {
            continue;
        }
        let shown = declared.iter().take(PARTS).cloned().collect::<Vec<_>>().join(", ");
        let mut text = format!("```piton\n{}\n```", plain(&source));
        // A declaration has the properties of what it extends, so the entry
        // is whole only with them.
        let package = path.splitn(3, '/').take(2).collect::<Vec<_>>().join("/");
        let mut bases: Vec<String> = Vec::new();
        let mut waiting = vec![source.clone()];
        while let Some(text) = waiting.pop() {
            for rest in text.lines().filter_map(|l| l.strip_prefix("export ")?.split_once(" extends ").map(|(_, r)| r)) {
                let base = rest.split([' ', ':', ',']).next().unwrap_or("");
                let Some((from, code)) = modules.iter().find(|(p, _)| p.starts_with(package.as_str()) && p.ends_with(&format!("/{base}"))) else { continue };
                if *from != path && !bases.iter().any(|b| b.contains(&format!("From {from}:"))) {
                    bases.push(format!("From {from}:\n\n```piton\n{}\n```", plain(code)));
                    waiting.push(code.to_string());
                }
            }
        }
        for keyword in source.lines().filter(|l| l.starts_with("export ")).filter_map(|l| l.split_once(" as ").map(|(_, k)| k.trim_end_matches(':'))) {
            text.push_str(&format!("\n\nA file with `use {package}` at its top declares one as `export {keyword} Name:` with its properties below."));
        }
        for base in bases {
            text.push_str(&format!("\n\n{base}"));
        }
        let mut file = filled("", KEYWORDS, format!("The source that declares {shown}, with each property and its type."), vec![("text".into(), text.into())]);
        file.name = path.to_string();
        out.push(file);
    }
    out
}

fn load() -> Result<Vec<Entry>, String> {
    let mut files = vec![
        ("piton.config.pi".to_string(), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n".to_string()),
        ("spec/index.pi".to_string(), "// The specification is in scope/.\n".to_string()),
    ];
    files.extend(guidance::SPECIFICATION.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    let dir = guidance::materialize_specification(&files)?;
    let compilation = guidance::compile_project(&dir)?;
    let errors = guidance::errors(&compilation, &dir);
    if !errors.is_empty() {
        return Err(format!("the specification of Piton has {} errors:\n{}", errors.len(), errors.join("\n")));
    }
    let model = Model::new(&compilation);
    let store = model.compilation.store();
    let mut groups: Vec<Entry> = Vec::new();
    let mut out: Vec<Entry> = Vec::new();
    for decl in model.all() {
        let Decl::Anchor(anchor) = decl else { continue };
        let def = store.anchor(anchor);
        let file = piton_source::relative(&dir, model.module_path(decl)).replace('\\', "/");
        if def.is_abstract || !file.starts_with(SCOPE) || model.source(decl) != piton_query::DeclSource::Project {
            continue;
        }
        let properties: Vec<(String, Json)> = def.properties.iter().map(|(k, v)| (k.clone(), piton_query::canon::value(&model, v))).filter(|(_, v)| !v.is_null()).collect();
        let group = group(&file);
        let key = discipline(&group);
        let lead = properties.iter().find(|(k, _)| k == "description").and_then(|(_, v)| first_text(v)).or_else(|| properties.iter().find_map(|(_, v)| first_text(v)));
        let lead = lead.map(|text| sentence(&guidance::reference_names(&text)));
        // The index of a directory speaks for its group.
        let index = file == format!("{SCOPE}{group}/index.pi");
        let known = groups.iter().position(|g| g.name == key);
        let at = known.unwrap_or_else(|| {
            groups.push(entry(&key, "discipline", String::new()));
            groups.len() - 1
        });
        if index && groups[at].summary.is_empty() || key == format!("Piton{}Specification", def.name) {
            groups[at].summary = lead.clone().unwrap_or_default();
        }
        let Some(lead) = lead else { continue };
        let mut see = BTreeSet::new();
        properties.iter().for_each(|(_, v)| targets(v, &mut see));
        see.remove(&def.name);
        let mut entry = filled(&def.name, &key, lead, properties);
        entry.file = file;
        entry.see = see.into_iter().map(|n| format!("{PREFIX}{n}")).collect();
        out.push(entry);
    }
    let mut uses: BTreeMap<String, usize> = BTreeMap::new();
    out.iter().flat_map(|e| &e.properties).for_each(|(k, _)| *uses.entry(k.clone()).or_default() += 1);
    for entry in &mut out {
        let parts: Vec<&str> = entry.properties.iter().map(|(k, _)| k.as_str()).filter(|k| uses[*k] <= COMMON).take(PARTS).collect();
        if !parts.is_empty() {
            entry.summary = format!("{} [{}]", entry.summary, parts.join(", "));
        }
        if let Some((_, Json::String(command))) = entry.properties.iter().find(|(k, _)| k == "commandName") {
            entry.summary = format!("The command piton {command}. {}", entry.summary);
        }
    }
    out.extend(program());
    let names: BTreeSet<String> = out.iter().map(|e| e.name.clone()).collect();
    out.iter_mut().for_each(|e| e.see.retain(|n| names.contains(n)));
    // A group without a text of its own names its first entries.
    for group in groups.iter_mut() {
        let own: Vec<&str> = out.iter().filter(|e| e.discipline.as_deref() == Some(group.name.as_str())).map(|e| e.name.trim_start_matches(PREFIX)).collect();
        if group.summary.is_empty() {
            group.summary = format!("What Piton has for {}", own.iter().take(PARTS).copied().collect::<Vec<_>>().join(", "));
        }
    }
    groups.push(entry(KEYWORDS, "discipline", "The .pi files that declare the keywords of Piton: the exact shape of piton-config, belay-config, instruction, skill, command, agent, the adapters, test, piton-package, piton-plugin and the guidance keywords.".into()));
    groups.extend(out);
    groups.extend(keyword_files());
    Ok(groups)
}

/// The entries of the specification with their disciplines. An error is a
/// defect of the build, which a test finds.
// piton: InstructionLibrary.knowledge
pub fn entries() -> Result<&'static [Entry], String> {
    static ENTRIES: OnceLock<Result<Vec<Entry>, String>> = OnceLock::new();
    ENTRIES.get_or_init(load).as_ref().map(|e| e.as_slice()).map_err(|e| e.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    // piton: InstructionLibrary.knowledge
    /// The embedded specification compiles. Each entry has a name, a
    /// sentence and references that lead to other entries.
    #[test]
    fn the_specification_is_navigable() {
        let started = std::time::Instant::now();
        let entries = entries().unwrap();
        eprintln!("{} entries in {:?}", entries.len(), started.elapsed());
        assert!(entries.len() > 150, "{}", entries.len());
        let mut names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        names.sort();
        assert!(names.windows(2).all(|w| w[0] != w[1]), "a name occurs twice");
        for e in entries {
            assert!(e.summary.split_whitespace().count() >= 2, "{}: {:?}", e.name, e.summary);
            assert!(e.see.iter().all(|n| names.binary_search(&n.as_str()).is_ok()), "{}", e.name);
        }
        for name in ["piton/Belay", "piton/ProjectConfig", "piton/Tether", "piton/TestKeyword", "piton/SpecificationOnlyMode", "piton/ChatThemes", "@piton/belay/Instruction", "@piton/config"] {
            assert!(names.binary_search(&name).is_ok(), "{name}");
        }
        let linked = entries.iter().filter(|e| !e.see.is_empty()).count();
        assert!(linked > 50, "{linked} entries refer to others");
    }
}
