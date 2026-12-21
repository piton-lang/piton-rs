//! Completion for the composer: commands and their arguments after `/`,
//! files, directories and declarations after `@`.

use super::composer::Composer;
use super::overlay::score;
use super::views;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Command,
    Value,
    File,
    Directory,
    Declaration,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub label: String,
    pub detail: String,
    /// The text that replaces the word.
    pub insert: String,
    pub kind: Kind,
}

/// What completion can offer, kept by the interface.
#[derive(Default)]
pub struct Sources {
    pub files: Vec<String>,
    pub directories: Vec<String>,
    /// Declarations: name, key and description.
    pub declarations: Vec<(String, String, String)>,
    pub models: Vec<(String, String)>,
    pub profiles: Vec<String>,
    pub sessions: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Completion {
    pub items: Vec<Item>,
    pub selected: usize,
    /// The byte offset where the completed word starts.
    pub start: usize,
    /// The text that produced the items, so that Esc can hide them.
    pub dismissed: Option<String>,
    pub sources: Sources,
}

impl Completion {
    /// Recomputes the items for the text before the cursor.
    pub fn update(&mut self, composer: &Composer) {
        let text = composer.text().to_string();
        if self.dismissed.as_deref() == Some(text.as_str()) {
            self.items.clear();
            return;
        }
        self.dismissed = None;
        let (start, items) = self::items(&text, composer.cursor, &self.sources);
        // A complete command with no more to offer needs no list.
        let exact = items.len() == 1 && items[0].insert.trim_end() == text.trim_end();
        let previous = self.items.first().map(|i| i.label.clone());
        self.items = if exact { Vec::new() } else { items };
        self.start = start;
        if self.items.first().map(|i| i.label.clone()) != previous {
            self.selected = 0;
        }
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
    }

    /// Puts the selected item in the composer, and hides the list.
    pub fn accept(&mut self, composer: &mut Composer) -> Option<Item> {
        let item = self.items.get(self.selected)?.clone();
        let insert = if matches!(item.kind, Kind::File | Kind::Declaration | Kind::Value) { format!("{} ", item.insert) } else { item.insert.clone() };
        let insert = if item.kind == Kind::Directory { item.insert.clone() } else { insert };
        composer.replace_back(self.start, &insert);
        self.items.clear();
        Some(item)
    }
}

fn ranked<T>(filter: &str, items: impl Iterator<Item = (String, T)>, limit: usize) -> Vec<(i64, String, T)> {
    let mut scored: Vec<(i64, String, T)> = items.filter_map(|(text, value)| score(filter, &text).map(|s| (s, text, value))).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.len().cmp(&b.1.len())));
    scored.truncate(limit);
    scored
}

/// The items for the text before the cursor.
pub fn items(text: &str, cursor: usize, sources: &Sources) -> (usize, Vec<Item>) {
    let before = &text[..cursor];
    // A command and its argument.
    if let Some(rest) = before.strip_prefix('/') {
        if !rest.contains('\n') {
            return match rest.split_once(' ') {
                None => (0, commands(rest)),
                Some((name, argument)) if !argument.contains(' ') => {
                    let start = cursor - argument.len();
                    (start, arguments(&format!("/{name}"), argument, sources))
                }
                _ => (0, Vec::new()),
            };
        }
    }
    let start = before.rfind(|c: char| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
    let word = &before[start..];
    if let Some(filter) = word.strip_prefix('@') {
        return (start, references(filter, sources));
    }
    (0, Vec::new())
}

fn commands(filter: &str) -> Vec<Item> {
    let all = views::commands().map(|(name, args, help)| (name.trim_start_matches('/').to_string(), (*name, *args, *help)));
    ranked(filter, all, 40)
        .into_iter()
        .map(|(_, _, (name, args, help))| Item {
            label: name.to_string(),
            detail: if args.is_empty() { help.to_string() } else { format!("{args}  {help}") },
            insert: if args.starts_with('<') || args.starts_with('[') { format!("{name} ") } else { name.to_string() },
            kind: Kind::Command,
        })
        .collect()
}

fn values(filter: &str, options: Vec<(String, String)>) -> Vec<Item> {
    ranked(filter, options.into_iter(), 30)
        .into_iter()
        .map(|(_, value, detail)| Item { label: value.clone(), detail, insert: value, kind: Kind::Value })
        .collect()
}

fn arguments(command: &str, filter: &str, sources: &Sources) -> Vec<Item> {
    let fixed = |list: &[&str]| list.iter().map(|v| (v.to_string(), String::new())).collect::<Vec<_>>();
    match command {
        "/model" => values(filter, sources.models.clone()),
        "/profile" => values(filter, sources.profiles.iter().map(|p| (p.clone(), String::new())).collect()),
        "/reasoning" | "/effort" | "/think" => values(filter, fixed(&["off", "low", "medium", "high", "xhigh", "max", "default"])),
        "/mode" => values(filter, fixed(&["read-only", "edit", "auto", "full"])),
        "/resume" => values(filter, sources.sessions.clone()),
        "/spec" => {
            let mut options = fixed(&["browse", "changes", "check", "unused", "format"]);
            options.push(("context".to_string(), "the task of the last handoff".to_string()));
            options.extend(sources.declarations.iter().map(|(name, key, _)| (name.clone(), key.clone())));
            values(filter, options)
        }
        _ => Vec::new(),
    }
}

fn references(filter: &str, sources: &Sources) -> Vec<Item> {
    let mut out: Vec<(i64, Item)> = Vec::new();
    for (s, name, (key, description)) in ranked(filter, sources.declarations.iter().map(|(n, k, d)| (n.clone(), (k.clone(), d.clone()))), 8) {
        out.push((s + 5, Item { label: name.clone(), detail: if description.is_empty() { key } else { description }, insert: format!("@{name}"), kind: Kind::Declaration }));
    }
    for (s, dir, _) in ranked(filter, sources.directories.iter().map(|d| (format!("{d}/"), ())), 6) {
        out.push((s, Item { label: dir.clone(), detail: String::new(), insert: format!("@{dir}"), kind: Kind::Directory }));
    }
    for (s, file, _) in ranked(filter, sources.files.iter().map(|f| (f.clone(), ())), 12) {
        out.push((s, Item { label: file.clone(), detail: String::new(), insert: format!("@{file}"), kind: Kind::File }));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().take(12).map(|(_, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_arguments_and_references() {
        let sources = Sources {
            files: vec!["src/main.rs".into(), "src/lib.rs".into()],
            directories: vec!["src".into()],
            declarations: vec![("Search".into(), "spec/search.pi#Search".into(), "Finds notes".into())],
            models: vec![("sonnet".into(), "claude-sonnet".into())],
            ..Default::default()
        };
        let (start, found) = super::items("/mod", 4, &sources);
        assert_eq!(start, 0);
        assert!(found.iter().any(|i| i.label == "/model"));
        let (start, found) = super::items("/model so", 9, &sources);
        assert_eq!((start, found[0].insert.as_str()), (7, "sonnet"));
        let text = "look at @mai";
        let (start, found) = super::items(text, text.len(), &sources);
        assert_eq!(start, 8);
        assert_eq!(found[0].insert, "@src/main.rs");
        let text = "@sear";
        let (_, found) = super::items(text, text.len(), &sources);
        assert_eq!(found[0].kind, Kind::Declaration);
    }
}
