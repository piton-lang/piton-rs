//! The knowledge tree: one tree of everything that an agent can look up.
//!
//! piton: KnowledgeTree
//!
//! Each source gives its items in one form: a name, a sentence, terms for
//! the search, and the branches above it. The map, the search and the
//! selection use only this form. The cost of a selection follows the depth
//! of the tree, because each view of it has a bound.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use piton_query::{Decl, DeclSource, Model};

use crate::guidance::{discipline_of, discipline_title, stem, Entry, Library};
use crate::tools::ToolContext;

/// The most children that a branch shows.
pub const BRANCH: usize = 50;
/// The most lines of the map.
pub const MAP: usize = 80;
/// The most lines of the branches that one step opens.
pub const STEP: usize = 160;
/// The most matches beside the map.
pub const MATCHES: usize = 24;

/// The most characters of a sentence in a view.
const SHOWN: usize = 190;

/// The most files of a project that the tree reads.
const FILES: usize = 200_000;

/// The most dependencies with a description from their package.
const DESCRIBED: usize = 300;

/// The most bytes of a file that the scan reads.
const SCANNED: usize = 1_500_000;

/// The most definitions in the sentence of a source file.
const DEFINITIONS: usize = 8;

/// The time that a message waits for a tree that still builds.
pub const WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Where an item comes from, and thus which tool reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Knowledge,
    Specification,
    Code,
    Skill,
    Document,
    Dependency,
}

impl Source {
    /// The name of the branch that holds the items of the source.
    fn area(self) -> &'static str {
        match self {
            Source::Knowledge => "knowledge",
            Source::Specification => "specification",
            // A directory shows its source and its documents together.
            Source::Code | Source::Document => "files",
            Source::Skill => "skills",
            Source::Dependency => "packages",
        }
    }
}

// --- the search terms -----------------------------------------------------

/// A stable hash of a term.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Words that say nothing about a subject.
const EMPTY: &[&str] = &[
    "a", "an", "and", "any", "are", "as", "at", "be", "been", "by", "can", "could", "did", "do", "does", "for", "from", "get", "give", "had", "has", "have", "how", "i", "if", "in", "into", "is", "it", "its", "just", "know", "like",
    "make", "me", "my", "no", "not", "of", "on", "one", "or", "our", "please", "should", "so", "some", "tell", "that", "the", "their", "them", "then", "there", "these", "they", "this", "to", "us", "use", "want", "was", "we", "what",
    "when", "where", "which", "who", "why", "will", "with", "would", "you", "your",
];

/// The words of a text as stems. A compound name such as `GlassMaterial`
/// gives itself and its parts.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 2) {
        let mut parts: Vec<String> = Vec::new();
        let mut lower = false;
        for c in word.chars() {
            if parts.is_empty() || c.is_uppercase() && lower {
                parts.push(String::new());
            }
            lower = c.is_lowercase() || c.is_numeric();
            parts.last_mut().unwrap().extend(c.to_lowercase());
        }
        if parts.len() > 1 {
            out.push(word.to_lowercase());
        }
        out.extend(parts.into_iter().filter(|p| p.len() >= 2).map(|p| stem(&p)));
    }
    out.retain(|w| !EMPTY.contains(&w.as_str()));
    out
}

/// The terms of an item with their weights, sorted by hash.
#[derive(Debug, Clone, Default)]
pub struct Terms(Vec<(u64, u8)>);

/// The weights of a term: in the name, in the terms of the source, in the
/// sentence, and in the text.
const NAME: u8 = 6;
const TERM: u8 = 3;
const SENTENCE: u8 = 4;
const TEXT: u8 = 1;

impl Terms {
    fn add(&mut self, text: &str, weight: u8) {
        self.0.extend(words(text).iter().map(|w| (hash(w), weight)));
    }

    /// Keeps the best weight of each term.
    fn close(mut self) -> Terms {
        self.0.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        self.0.dedup_by_key(|t| t.0);
        self.0.shrink_to_fit();
        self
    }

    fn weight(&self, term: u64) -> u8 {
        self.0.binary_search_by_key(&term, |t| t.0).map(|i| self.0[i].1).unwrap_or(0)
    }
}

// --- the items ------------------------------------------------------------

/// One thing that an agent can look up.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    pub sentence: String,
    pub source: Source,
    /// The branches above the item, from the top, without the area.
    trail: Vec<String>,
    terms: Terms,
    /// What the tool of the source reads: a key, a path or a name.
    pub target: String,
    /// True for knowledge whose package the project excludes.
    pub excluded: bool,
}

/// What a source says about one of its branches.
#[derive(Debug, Clone)]
pub struct Branch {
    pub id: String,
    /// The written sentence. An empty one comes from the children.
    pub sentence: String,
    terms: Terms,
    /// The branch above, for a branch that no item reaches through.
    above: Option<String>,
    /// True for a discipline: a choice can name it.
    pub discipline: bool,
}

/// The items and the branches of one source.
#[derive(Debug, Clone)]
struct Part {
    source: Source,
    items: Vec<Arc<Item>>,
    branches: Vec<Arc<Branch>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Child {
    Branch(usize),
    Item(usize),
}

#[derive(Debug, Clone)]
struct Node {
    id: String,
    sentence: String,
    /// False when the sentence comes from the children.
    written: bool,
    discipline: bool,
    count: usize,
    children: Vec<Child>,
    source: Option<Source>,
    terms: Terms,
}

/// One result of a search.
#[derive(Debug, Clone)]
pub struct Match<'a> {
    pub id: &'a str,
    pub sentence: &'a str,
    pub source: Source,
    pub branch: bool,
    pub score: f32,
}

/// What a name of the tree is.
pub enum Found<'a> {
    Item(&'a Item),
    /// A branch, and whether it is a discipline of the library.
    Branch { id: &'a str, discipline: bool },
}

#[derive(Debug, Default)]
pub struct Tree {
    items: Vec<Arc<Item>>,
    nodes: Vec<Node>,
    item_ids: HashMap<String, usize>,
    branch_ids: HashMap<String, usize>,
}

/// True for the path of a test file.
fn is_test(path: &str) -> bool {
    path.split(['/', '_', '-', '.']).any(|p| ["test", "tests", "spec", "__tests__"].contains(&p))
}

/// The short form of a name below its branch.
fn short<'a>(id: &'a str, above: &str) -> &'a str {
    if let Some((_, name)) = id.split_once(".pi#") {
        return name;
    }
    let trimmed = id.trim_end_matches('/');
    if let Some(below) = trimmed.strip_prefix(above).filter(|b| !above.is_empty() && !b.is_empty()) {
        return below;
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((at, _)) => format!("{} ...", text[..at].rsplit_once(' ').map(|(a, _)| a).unwrap_or(&text[..at])),
        None => text.to_string(),
    }
}

impl Tree {
    /// Builds the tree from its parts.
    // piton: KnowledgeTree.shape
    fn build(parts: &[Arc<Part>], areas: &BTreeMap<&'static str, String>) -> Tree {
        let mut tree = Tree::default();
        tree.node("", None);
        let mut kept: HashSet<usize> = HashSet::from([0]);
        let mut linked: HashSet<(usize, usize)> = HashSet::new();
        for part in parts.iter().filter(|p| !p.items.is_empty()) {
            let area = tree.node(part.source.area(), Some(part.source));
            tree.nodes[area].sentence = areas.get(part.source.area()).cloned().unwrap_or_default();
            tree.nodes[area].written = !tree.nodes[area].sentence.is_empty();
            tree.nodes[0].children.push(Child::Branch(area));
            kept.insert(area);
            for branch in &part.branches {
                let at = tree.node(&branch.id, Some(part.source));
                let node = &mut tree.nodes[at];
                node.sentence = branch.sentence.clone();
                node.written = !branch.sentence.is_empty();
                node.discipline = branch.discipline;
                node.terms = branch.terms.clone();
                if branch.discipline {
                    kept.insert(at);
                }
            }
            for branch in part.branches.iter().filter(|b| b.discipline) {
                let at = tree.node(&branch.id, Some(part.source));
                let above = branch.above.as_ref().filter(|a| **a != branch.id).map(|a| tree.node(a, Some(part.source))).unwrap_or(area);
                if linked.insert((above, at)) {
                    tree.nodes[above].children.push(Child::Branch(at));
                }
            }
            for item in &part.items {
                if tree.item_ids.contains_key(&item.id) {
                    continue;
                }
                let mut above = area;
                for id in &item.trail {
                    let at = tree.node(id, Some(part.source));
                    if !tree.nodes[at].discipline && linked.insert((above, at)) {
                        tree.nodes[above].children.push(Child::Branch(at));
                    }
                    above = at;
                }
                tree.item_ids.insert(item.id.clone(), tree.items.len());
                tree.nodes[above].children.push(Child::Item(tree.items.len()));
                tree.items.push(item.clone());
            }
        }
        tree.close(0, &kept, &mut HashSet::new());
        tree
    }

    fn node(&mut self, id: &str, source: Option<Source>) -> usize {
        if let Some(at) = self.branch_ids.get(id) {
            return *at;
        }
        self.nodes.push(Node { id: id.into(), sentence: String::new(), written: false, discipline: false, count: 0, children: Vec::new(), source, terms: Terms::default() });
        self.branch_ids.insert(id.into(), self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    fn child_id(&self, child: Child) -> &str {
        match child {
            Child::Branch(at) => &self.nodes[at].id,
            Child::Item(at) => &self.items[at].id,
        }
    }

    fn child_count(&self, child: Child) -> usize {
        match child {
            Child::Branch(at) => self.nodes[at].count,
            Child::Item(_) => 1,
        }
    }

    /// Counts, joins and splits the branches below a node. `path` holds the
    /// nodes above, because two disciplines can name each other.
    fn close(&mut self, at: usize, kept: &HashSet<usize>, path: &mut HashSet<usize>) {
        path.insert(at);
        let children = std::mem::take(&mut self.nodes[at].children);
        let mut own: Vec<Child> = Vec::new();
        for child in children {
            let mut child = child;
            if let Child::Branch(b) = child {
                if path.contains(&b) {
                    continue;
                }
                self.close(b, kept, path);
                if self.nodes[b].count == 0 {
                    continue;
                }
                // A branch with one child is that child.
                if let ([only], false) = (self.nodes[b].children.as_slice(), kept.contains(&b)) {
                    child = *only;
                }
            }
            own.push(child);
        }
        // The areas keep their order. All other children go by name.
        if at != 0 {
            own.sort_by(|a, b| self.child_id(*a).cmp(self.child_id(*b)));
        }
        self.nodes[at].count = own.iter().map(|c| self.child_count(*c)).sum();
        if !self.nodes[at].written {
            let mut largest: Vec<Child> = own.clone();
            largest.sort_by_key(|c| std::cmp::Reverse(self.child_count(*c)));
            let names: Vec<&str> = largest.iter().take(DEFINITIONS).map(|c| short(self.child_id(*c), &self.nodes[at].id)).collect();
            self.nodes[at].sentence = format!("Holds {}{}", names.join(", "), if own.len() > names.len() { ", ..." } else { "" });
        }
        while own.len() > BRANCH {
            let size = BRANCH.max(own.len().div_ceil(BRANCH));
            let chunks: Vec<Vec<Child>> = own.chunks(size).map(<[Child]>::to_vec).collect();
            let (id, source) = (self.nodes[at].id.clone(), self.nodes[at].source);
            own = Vec::new();
            for (n, chunk) in chunks.into_iter().enumerate() {
                let part = self.node(&format!("{id}#{}", n + 1), source);
                self.nodes[part].sentence = format!("From {} to {}", short(self.child_id(chunk[0]), &id), short(self.child_id(chunk[chunk.len() - 1]), &id));
                self.nodes[part].count = chunk.iter().map(|c| self.child_count(*c)).sum();
                self.nodes[part].children = chunk;
                // A part that is still too large splits too.
                if self.nodes[part].children.len() > BRANCH {
                    self.close(part, kept, path);
                }
                own.push(Child::Branch(part));
            }
        }
        self.nodes[at].children = own;
        path.remove(&at);
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The thing that a name of the tree means.
    pub fn get(&self, id: &str) -> Option<Found<'_>> {
        let id = id.trim();
        if let Some(at) = self.item_ids.get(id) {
            return Some(Found::Item(&self.items[*at]));
        }
        let at = self.branch_ids.get(id).or_else(|| self.branch_ids.get(&format!("{id}/")))?;
        (*at != 0 && self.nodes[*at].count > 0).then(|| Found::Branch { id: &self.nodes[*at].id, discipline: self.nodes[*at].discipline })
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().map(|i| &**i)
    }

    /// The branches that no author described.
    pub fn undescribed(&self) -> Vec<&str> {
        self.nodes.iter().skip(1).filter(|n| !n.written && n.count > 0 && !n.id.contains('#')).map(|n| n.id.as_str()).collect()
    }

    /// The top of the tree.
    // piton: KnowledgeTree.shape
    pub fn map(&self) -> String {
        self.view(0, MAP)
    }

    /// The contents of a branch.
    pub fn contents(&self, id: &str) -> Option<String> {
        self.opened(id, BRANCH)
    }

    /// The contents of a branch, with the branches below it while lines
    /// remain.
    pub fn opened(&self, id: &str, lines: usize) -> Option<String> {
        let at = *self.branch_ids.get(id).or_else(|| self.branch_ids.get(&format!("{id}/")))?;
        let node = &self.nodes[at];
        (at != 0 && node.count > 0).then(|| format!("{} ({} items): {}\n{}", node.id, node.count, clip(&node.sentence, SHOWN), self.view(at, lines)))
    }

    /// The children of a node, and the branches below it that fit in the
    /// limit. The children share the lines: the one with the fewest open
    /// lines opens next. In one child, a higher branch opens first, then a
    /// smaller one.
    fn view(&self, root: usize, limit: usize) -> String {
        if self.nodes.is_empty() {
            return String::new();
        }
        let branches = |at: usize| self.nodes[at].children.iter().filter_map(|c| if let Child::Branch(b) = c { Some(*b) } else { None });
        let mut open: HashSet<usize> = HashSet::from([root]);
        let mut lines = self.nodes[root].children.len();
        // The queue holds the open lines of the child, the depth, the size,
        // the node and the child.
        let mut waiting: BTreeSet<(usize, usize, usize, usize, usize)> = branches(root).map(|b| (0, 1, self.nodes[b].children.len(), b, b)).collect();
        let mut used: HashMap<usize, usize> = HashMap::new();
        while let Some((share, depth, size, at, top)) = waiting.pop_first() {
            let now = used.get(&top).copied().unwrap_or(0);
            if lines + size > limit {
                continue;
            }
            if share != now {
                waiting.insert((now, depth, size, at, top));
                continue;
            }
            lines += size;
            used.insert(top, now + size);
            open.insert(at);
            waiting.extend(branches(at).map(|b| (now + size, depth + 1, self.nodes[b].children.len(), b, top)));
        }
        let mut out = String::new();
        self.render(root, 0, &open, &mut out);
        out
    }

    fn render(&self, at: usize, depth: usize, open: &HashSet<usize>, out: &mut String) {
        for child in &self.nodes[at].children {
            let indent = "  ".repeat(depth);
            match child {
                Child::Item(i) => {
                    let item = &self.items[*i];
                    out.push_str(&format!("{indent}- {}{}: {}\n", item.id, if item.excluded { " (not installed)" } else { "" }, clip(&item.sentence, SHOWN)));
                }
                Child::Branch(b) => {
                    let node = &self.nodes[*b];
                    let closed = if open.contains(b) { "" } else { ", not shown" };
                    out.push_str(&format!("{indent}+ {} ({} items{closed}): {}\n", node.id, node.count, clip(&node.sentence, SHOWN)));
                    if open.contains(b) {
                        self.render(*b, depth + 1, open, out);
                    }
                }
            }
        }
    }

    /// The items and disciplines that fit the words of a text, best first.
    /// A source gives at most `share` of them.
    // piton: KnowledgeTree.search
    pub fn search(&self, text: &str, limit: usize, share: usize) -> Vec<Match<'_>> {
        let mut query: Vec<u64> = words(text).iter().map(|w| hash(w)).collect();
        query.sort_unstable();
        query.dedup();
        if query.is_empty() {
            return Vec::new();
        }
        let all: Vec<(&Terms, usize, bool)> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| (&item.terms, i, false))
            .chain(self.nodes.iter().enumerate().filter(|(_, n)| n.discipline && n.count > 0).map(|(i, n)| (&n.terms, i, true)))
            .collect();
        // A term that most items have says little about one of them.
        let mut counts = vec![0u32; query.len()];
        let mut hits: Vec<(usize, Vec<u8>)> = Vec::new();
        for (at, (terms, _, _)) in all.iter().enumerate() {
            let weights: Vec<u8> = query.iter().map(|q| terms.weight(*q)).collect();
            if weights.iter().any(|w| *w > 0) {
                weights.iter().zip(counts.iter_mut()).for_each(|(w, c)| *c += u32::from(*w > 0));
                hits.push((at, weights));
            }
        }
        let tests = query.contains(&hash(&stem("test")));
        let total = all.len() as f32;
        let rarity: Vec<f32> = counts.iter().map(|c| (1.0 + total / (1.0 + *c as f32)).ln()).collect();
        let mut scored: Vec<Match> = hits
            .iter()
            .map(|(at, weights)| {
                let sum: f32 = weights.iter().zip(&rarity).map(|(w, r)| *w as f32 * r).sum();
                let covered = weights.iter().filter(|w| **w > 0).count() as f32 / query.len() as f32;
                let (terms, i, branch) = all[*at];
                // An item with very many terms matches much by accident.
                let score = sum * covered.sqrt() / (1.0 + 0.35 * (terms.0.len() as f32 / 150.0).ln_1p());
                let (id, sentence, source) = if branch { (&self.nodes[i].id, &self.nodes[i].sentence, self.nodes[i].source.unwrap_or(Source::Knowledge)) } else { (&self.items[i].id, &self.items[i].sentence, self.items[i].source) };
                // The implementation comes before its tests, except for a
                // question about tests.
                let score = if source == Source::Code && !tests && is_test(id) { score * 0.6 } else { score };
                Match { id, sentence, source, branch, score }
            })
            .collect();
        scored.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(b.id)));
        let mut given: BTreeMap<Source, usize> = BTreeMap::new();
        scored.retain(|m| {
            let count = given.entry(m.source).or_default();
            *count += 1;
            *count <= share
        });
        scored.truncate(limit);
        scored
    }

    /// The best matches of a message, as lines for the selection.
    pub fn matches(&self, text: &str) -> String {
        self.search(text, MATCHES, MATCHES / 3).iter().map(|m| format!("{} {}: {}\n", if m.branch { "+" } else { "-" }, m.id, clip(m.sentence, SHOWN))).collect()
    }
}

// --- the sources ----------------------------------------------------------

/// The knowledge of the library.
// piton: KnowledgeTree.sources
fn knowledge(library: &Library) -> Part {
    let excluded = |e: &Entry| library.settings.exclude.contains(&e.name);
    let held: BTreeSet<&str> = library.entries.iter().map(|e| e.name.as_str()).collect();
    let bundled = crate::guidance::catalogue().map(|c| c.as_slice()).unwrap_or_default();
    let mut part = Part { source: Source::Knowledge, items: Vec::new(), branches: Vec::new() };
    let mut groups: BTreeSet<String> = BTreeSet::new();
    let usable = |e: &&Entry| !excluded(e) && !e.roles.is_empty();
    let entries = library.entries.iter().map(|e| (e, false)).chain(bundled.iter().filter(|e| !held.contains(e.name.as_str())).map(|e| (e, true)));
    for (entry, missing) in entries.filter(|(e, _)| usable(e)) {
        let mut terms = Terms::default();
        let name = entry.name.trim_start_matches(crate::reference::PREFIX);
        terms.add(name, NAME);
        terms.add(&entry.summary, SENTENCE);
        for term in entry.words.iter().chain(&entry.languages).chain(&entry.dependencies).chain(&entry.technologies).chain(entry.synonyms.iter().flatten()) {
            terms.add(term, TERM);
        }
        let sentence = entry.summary.split_whitespace().collect::<Vec<_>>().join(" ");
        if entry.level == "discipline" {
            part.branches.push(Arc::new(Branch { id: entry.name.clone(), sentence, terms: terms.close(), above: entry.within.clone(), discipline: true }));
            continue;
        }
        if !entry.listed() {
            continue;
        }
        terms.add(&entry.text, TEXT);
        let group = discipline_of(entry);
        groups.insert(group.clone());
        part.items.push(Arc::new(Item { id: entry.name.clone(), sentence, source: Source::Knowledge, trail: vec![group], terms: terms.close(), target: entry.name.clone(), excluded: missing }));
    }
    // A group without a declaration has the title of its source.
    let known: BTreeSet<String> = part.branches.iter().map(|b| b.id.clone()).collect();
    for group in groups.difference(&known) {
        part.branches.push(Arc::new(Branch { id: group.clone(), sentence: discipline_title(library, group), terms: Terms::default(), above: None, discipline: false }));
    }
    part
}

/// The branches above a file: each directory on its path.
fn directories(path: &str) -> Vec<String> {
    path.char_indices().filter(|(_, c)| *c == '/').map(|(i, _)| path[..=i].to_string()).collect()
}

/// The declarations of the project.
// piton: KnowledgeTree.sources
fn specification(workspace: &piton_dev::Workspace) -> Part {
    let mut part = Part { source: Source::Specification, items: Vec::new(), branches: Vec::new() };
    let compilation = workspace.compile();
    let model = Model::new(&compilation);
    let store = model.compilation.store();
    let decls: Vec<Decl> = model.all().into_iter().filter(|d| model.source(*d) == DeclSource::Project && !model.is_guidance(*d)).collect();
    let mut count: HashMap<&str, usize> = HashMap::new();
    decls.iter().for_each(|d| *count.entry(model.name(*d)).or_default() += 1);
    for decl in &decls {
        let name = model.name(*decl);
        let key = model.key(*decl);
        let file = key.split('#').next().unwrap_or("").to_string();
        let mut terms = Terms::default();
        terms.add(name, NAME);
        let (sentence, anchor) = match decl {
            Decl::Anchor(anchor) => {
                let def = store.anchor(*anchor);
                let properties: Vec<(&String, serde_json::Value)> = def.properties.iter().map(|(k, v)| (k, piton_query::canon::value(&model, v))).collect();
                let lead = properties.iter().find(|(k, _)| *k == "description").and_then(|(_, v)| crate::reference::first_text(v)).or_else(|| properties.iter().find_map(|(_, v)| crate::reference::first_text(v)));
                let lead = lead.map(|t| crate::reference::sentence(&crate::guidance::reference_names(&t))).unwrap_or_default();
                properties.iter().for_each(|(k, _)| terms.add(k, TERM));
                let names: Vec<&str> = properties.iter().map(|(k, _)| k.as_str()).filter(|k| *k != "description").take(12).collect();
                let names = if names.is_empty() { String::new() } else { format!(" [{}]", names.join(", ")) };
                (format!("{}{}{lead}{names}", def.keyword, if lead.is_empty() { "" } else { ". " }), true)
            }
            Decl::Variable(variable) => (format!("variable {}", crate::reference::sentence(&store.variable(*variable).value.as_ref().map(|v| model.display_value(v)).unwrap_or_default())), false),
        };
        terms.add(&sentence, SENTENCE);
        model.prose_lines(*decl).iter().for_each(|line| terms.add(line, TEXT));
        // The index of a directory speaks for it.
        if anchor && file.ends_with("/index.pi") {
            if let Decl::Anchor(a) = decl {
                let written = store.anchor(*a).properties.get("description").and_then(|v| model.plain_text(v));
                let dir = format!("project/{}", file.trim_end_matches("index.pi"));
                if let Some(text) = written.filter(|_| !part.branches.iter().any(|b| b.id == dir)) {
                    part.branches.push(Arc::new(Branch { id: dir, sentence: crate::reference::sentence(&text), terms: Terms::default(), above: None, discipline: false }));
                }
            }
        }
        let id = if count[name] > 1 { format!("project/{key}") } else { format!("project/{name}") };
        part.items.push(Arc::new(Item { id, sentence, source: Source::Specification, trail: directories(&file).into_iter().map(|d| format!("project/{d}")).collect(), terms: terms.close(), target: key, excluded: false }));
    }
    part
}

/// The comment at the start of a file, without its marks.
fn lead_comment(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut block = false;
    for line in text.lines().take(40) {
        let trimmed = line.trim();
        if trimmed.is_empty() && out.is_empty() || trimmed.starts_with("#!") {
            continue;
        }
        let opens = trimmed.starts_with("/*") || trimmed.starts_with("\"\"\"") || trimmed.starts_with("<!--");
        let comment = block || opens || ["//", "# ", "--", ";;"].iter().any(|m| trimmed.starts_with(m));
        if !comment {
            break;
        }
        if opens {
            block = true;
        }
        let closes = trimmed.ends_with("*/") || trimmed.ends_with("-->") || trimmed.ends_with("\"\"\"") && (trimmed.len() > 3 || !opens);
        if closes {
            block = false;
        }
        let bare = trimmed.trim_start_matches(['/', '*', '#', '!', '-', ';', '"', '<']).trim_end_matches(['*', '/', '"', '>']).trim();
        // A blank line of the comment ends its first paragraph.
        if bare.is_empty() && !out.is_empty() {
            break;
        }
        if !bare.is_empty() {
            out.push(bare.to_string());
        }
    }
    let text = out.join(" ");
    let legal = ["copyright", "spdx", "license", "eslint", "generated"].iter().any(|w| text.to_lowercase().contains(w));
    if legal { String::new() } else { text }
}

/// The names of the declarations that the landmarks of a text name.
fn landmarks(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for rest in text.split("piton: ").skip(1) {
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if name.chars().next().is_some_and(char::is_uppercase) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// What the scan of one file gives.
#[derive(Debug, Clone)]
struct Scanned {
    item: Option<Arc<Item>>,
    /// The sentence that the file gives to its directory.
    directory: Option<String>,
}

fn scan_code(path: &str, text: &str) -> Scanned {
    let lead = crate::reference::sentence(&lead_comment(text));
    let code = text.split("\n#[cfg(test)]").next().unwrap_or(text);
    let (mut types, mut functions) = (Vec::new(), Vec::new());
    let mut terms = Terms::default();
    for line in code.lines() {
        if let Some((_, comment)) = line.split_once("//").or_else(|| line.trim_start().strip_prefix('#').map(|c| ("", c))) {
            terms.add(comment, TEXT);
        }
        let Some((kind, name)) = piton_source::index::declares(line) else { continue };
        terms.add(&name, TERM);
        let list = if kind == "function" { &mut functions } else { &mut types };
        if !list.contains(&name) {
            list.push(name);
        }
    }
    let marks = landmarks(text);
    let defined: Vec<String> = types.into_iter().chain(functions).take(DEFINITIONS).collect();
    let mut sentence = lead.clone();
    for (label, names) in [("Defines", &defined), ("Implements", &marks)] {
        if !names.is_empty() {
            sentence.push_str(&format!("{}{label} {}", if sentence.is_empty() { "" } else { ". " }, names.iter().take(DEFINITIONS).cloned().collect::<Vec<_>>().join(", ")));
        }
    }
    if sentence.is_empty() {
        sentence = format!("{} lines", text.lines().count());
    }
    terms.add(path, TERM);
    terms.add(Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(""), NAME);
    marks.iter().for_each(|m| terms.add(m, SENTENCE));
    terms.add(&lead, SENTENCE);
    let speaks = ["mod", "lib", "main", "index", "__init__", "doc"].contains(&Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(""));
    Scanned {
        item: Some(Arc::new(Item { id: path.into(), sentence, source: Source::Code, trail: directories(path), terms: terms.close(), target: path.into(), excluded: false })),
        directory: (speaks && !lead.is_empty()).then_some(lead),
    }
}

fn scan_document(path: &str, text: &str) -> Scanned {
    let mut terms = Terms::default();
    let mut title = String::new();
    let mut lead = String::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            continue;
        } else if let Some(heading) = line.strip_prefix('#') {
            let heading = heading.trim_start_matches('#').trim();
            terms.add(heading, TERM);
            if title.is_empty() {
                title = heading.to_string();
            }
        } else if lead.is_empty() && line.chars().next().is_some_and(char::is_alphanumeric) {
            lead = crate::reference::sentence(line);
        }
    }
    let sentence = [title.as_str(), lead.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ");
    let sentence = if sentence.is_empty() { format!("{} lines", text.lines().count()) } else { sentence };
    terms.add(&sentence, SENTENCE);
    terms.add(path, NAME);
    let readme = short(path, "").to_lowercase().starts_with("readme");
    Scanned {
        item: Some(Arc::new(Item { id: path.into(), sentence, source: Source::Document, trail: directories(path), terms: terms.close(), target: path.into(), excluded: false })),
        directory: (readme && !lead.is_empty()).then_some(lead),
    }
}

/// The kind of a file of the project for the tree.
fn file_source(path: &str) -> Option<Source> {
    // A hidden directory holds settings and generated output.
    if path.split('/').any(|p| p.starts_with('.')) || path.starts_with("tethers/") {
        return None;
    }
    let name = short(path, "");
    let extension = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if ["md", "mdx", "markdown"].contains(&extension.as_str()) {
        // The prompt holds the instruction files already.
        return (!["AGENTS.md", "CLAUDE.md", "SKILL.md"].contains(&name)).then_some(Source::Document);
    }
    (piton_source::index::is_source(Path::new(path)) || ["css", "scss", "html", "sql", "proto"].contains(&extension.as_str())).then_some(Source::Code)
}

fn scan(root: &Path, path: &str) -> Scanned {
    let nothing = Scanned { item: None, directory: None };
    let Some(source) = file_source(path) else { return nothing };
    let Ok(mut bytes) = std::fs::read(root.join(path)) else { return nothing };
    bytes.truncate(SCANNED);
    if piton_source::is_binary(&bytes) {
        return nothing;
    }
    let text = String::from_utf8_lossy(&bytes);
    if source == Source::Document { scan_document(path, &text) } else { scan_code(path, &text) }
}

/// The direct dependencies that the manifests of the project name.
fn direct(root: &Path, manifests: &[String]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for path in manifests.iter().take(200) {
        let Ok(text) = std::fs::read_to_string(root.join(path)) else { continue };
        if path.ends_with("package.json") {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            for field in ["dependencies", "devDependencies", "peerDependencies"] {
                out.extend(value.get(field).and_then(|f| f.as_object()).into_iter().flatten().map(|(k, _)| k.clone()));
            }
            continue;
        }
        let Ok(value) = text.parse::<toml::Table>() else { continue };
        let mut tables: Vec<&toml::Table> = vec![&value];
        tables.extend(value.get("workspace").and_then(|w| w.as_table()));
        tables.extend(value.get("target").and_then(|t| t.as_table()).into_iter().flatten().filter_map(|(_, t)| t.as_table()));
        for table in tables {
            for field in ["dependencies", "dev-dependencies", "build-dependencies"] {
                for (name, spec) in table.get(field).and_then(|f| f.as_table()).into_iter().flatten() {
                    // A path names a part of this project.
                    if spec.get("path").is_none() {
                        out.insert(spec.get("package").and_then(|p| p.as_str()).unwrap_or(name).to_string());
                    }
                }
            }
        }
        let python = value.get("project").and_then(|p| p.get("dependencies")).and_then(|d| d.as_array());
        for wanted in python.into_iter().flatten().filter_map(|v| v.as_str()) {
            out.insert(wanted.split(|c: char| !(c.is_alphanumeric() || "-_.".contains(c))).next().unwrap_or("").to_string());
        }
    }
    out.remove("");
    out
}

/// The direct dependencies, with the description of the installed package.
// piton: KnowledgeTree.sources
fn dependencies(root: &Path, manifests: &[String]) -> Part {
    let mut part = Part { source: Source::Dependency, items: Vec::new(), branches: Vec::new() };
    let wanted = direct(root, manifests);
    if wanted.is_empty() {
        return part;
    }
    let mut versions: BTreeMap<String, crate::tools::docs::Dependency> = BTreeMap::new();
    for dependency in crate::tools::docs::dependencies(root) {
        versions.insert(dependency.name.clone(), dependency);
    }
    for (count, name) in wanted.into_iter().enumerate() {
        let known = versions.get(&name);
        let version = known.map(|d| format!("{} {}", d.ecosystem.as_str(), d.version)).unwrap_or_else(|| "not resolved".into());
        let about = known.filter(|_| count < DESCRIBED).and_then(|d| crate::tools::docs::locate(root, &name, Some(d.ecosystem)).ok()).and_then(|p| described(&p.dir)).unwrap_or_default();
        let sentence = if about.is_empty() { version } else { format!("{version}. {}", crate::reference::sentence(&about)) };
        let mut terms = Terms::default();
        terms.add(&name, NAME);
        terms.add(&sentence, SENTENCE);
        part.items.push(Arc::new(Item { id: format!("package/{name}"), sentence, source: Source::Dependency, trail: Vec::new(), terms: terms.close(), target: name, excluded: false }));
    }
    part
}

/// The description that the manifest of an installed package has.
fn described(dir: &Path) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(dir.join("Cargo.toml")) {
        return text.parse::<toml::Table>().ok()?.get("package")?.get("description")?.as_str().map(str::to_string);
    }
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    serde_json::from_str::<serde_json::Value>(&text).ok()?.get("description")?.as_str().map(str::to_string)
}

fn skills(list: &[crate::tools::skills::Skill]) -> Part {
    let items = list
        .iter()
        .map(|s| {
            let mut terms = Terms::default();
            terms.add(&s.name, NAME);
            terms.add(&s.description, SENTENCE);
            Arc::new(Item { id: format!("skill/{}", s.name), sentence: s.description.clone(), source: Source::Skill, trail: Vec::new(), terms: terms.close(), target: s.name.clone(), excluded: false })
        })
        .collect();
    Part { source: Source::Skill, items, branches: Vec::new() }
}

// --- the state ------------------------------------------------------------

type Stamp = (u64, Option<SystemTime>);

#[derive(Default)]
struct State {
    files: HashMap<String, (Stamp, Scanned)>,
    workspace: Option<piton_dev::Workspace>,
    /// The parts by source, each with the key of its content.
    parts: BTreeMap<Source, (String, Arc<Part>)>,
    tree: Option<(String, Arc<Tree>)>,
    /// The files that the last refresh read, for tests and the preview.
    read: usize,
}

/// Keeps the tree of a session.
#[derive(Default)]
pub struct Keeper {
    state: Mutex<State>,
    latest: Mutex<Option<Arc<Tree>>>,
}

/// What a refresh needs from the tool context.
struct Inputs {
    root: PathBuf,
    library: Arc<Library>,
    deny: globset::GlobSet,
    skills: Vec<crate::tools::skills::Skill>,
    specification: bool,
}

fn inputs(ctx: &ToolContext) -> Inputs {
    let mut deny = globset::GlobSetBuilder::new();
    ctx.deny_read.iter().filter_map(|p| globset::Glob::new(p).ok()).for_each(|g| {
        deny.add(g);
    });
    Inputs { root: ctx.root.clone(), library: ctx.library(), deny: deny.build().unwrap_or_else(|_| globset::GlobSet::empty()), skills: ctx.skills.clone(), specification: ctx.piton.is_some() }
}

/// The written sentences of the areas, from the library.
fn areas(library: &Library) -> BTreeMap<&'static str, String> {
    let entry = library.get("KnowledgeAreas");
    [Source::Knowledge, Source::Specification, Source::Code, Source::Skill, Source::Dependency]
        .into_iter()
        .filter_map(|s| {
            let text = entry?.properties.iter().find(|(k, _)| k == s.area()).and_then(|(_, v)| v.as_str())?;
            Some((s.area(), text.split_whitespace().collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

/// The tree of a library alone.
pub fn of_library(library: &Library) -> Tree {
    Tree::build(&[Arc::new(knowledge(library))], &areas(library))
}

fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok()))
}

impl Keeper {
    /// The tree now. It reads only what changed after the last call.
    // piton: KnowledgeTree.freshness
    fn refresh(&self, inputs: &Inputs) -> Arc<Tree> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = &mut *state;
        let key = format!("{}:{}:{:?}", inputs.library.fingerprint, inputs.library.entries.len(), inputs.library.settings.exclude);
        let part = |state: &mut State, source: Source, key: String, make: &mut dyn FnMut(&mut State) -> Part| {
            if state.parts.get(&source).is_none_or(|(k, _)| *k != key) {
                let part = make(state);
                state.parts.insert(source, (key, Arc::new(part)));
            }
        };
        part(state, Source::Knowledge, key, &mut |_| knowledge(&inputs.library));
        part(state, Source::Skill, inputs.skills.iter().map(|s| format!("{}\n", s.name)).collect(), &mut |_| skills(&inputs.skills));
        if state.tree.is_none() {
            // A message that does not wait longer gets this much.
            let parts: Vec<Arc<Part>> = state.parts.values().map(|(_, p)| p.clone()).collect();
            *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(Tree::build(&parts, &areas(&inputs.library))));
        }
        let walk = piton_source::walk::Walk::new(&inputs.root).limit(FILES).files();
        let paths: Vec<String> = walk.files.iter().map(|f| piton_source::relative(&inputs.root, f)).filter(|p| !inputs.deny.is_match(p)).collect();
        self.read_files(state, &inputs.root, &paths);
        // A selection must know that the tree does not show each file.
        let mut areas = areas(&inputs.library);
        if walk.truncated {
            areas.entry(Source::Code.area()).or_default().push_str(&format!(" Only the first {FILES} files are here; search finds the others."));
        }
        if inputs.specification {
            part(state, Source::Specification, crate::guidance::project_files_fingerprint(&inputs.root), &mut |state| {
                let workspace = state.workspace.get_or_insert_with(|| piton_dev::Workspace::open(&inputs.root));
                let mut part = specification(workspace);
                part.items.retain(|i| !inputs.deny.is_match(i.target.split('#').next().unwrap_or("")));
                part
            });
        }
        let manifests: Vec<String> = paths.iter().filter(|p| ["Cargo.toml", "package.json", "pyproject.toml"].contains(&short(p, "")) && !p.split('/').any(|s| s.starts_with('.'))).cloned().collect();
        let key = manifests.iter().map(|m| m.as_str()).chain(["Cargo.lock"]).map(|m| format!("{m}{:?}", stamp(&inputs.root.join(m)))).collect::<String>();
        part(state, Source::Dependency, key, &mut |_| dependencies(&inputs.root, &manifests));
        let keys: String = state.parts.values().map(|(k, _)| format!("{k}\0")).collect();
        if let Some((known, tree)) = &state.tree {
            if *known == keys {
                return tree.clone();
            }
        }
        let parts: Vec<Arc<Part>> = state.parts.values().map(|(_, p)| p.clone()).collect();
        let tree = Arc::new(Tree::build(&parts, &areas));
        state.tree = Some((keys, tree.clone()));
        *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(tree.clone());
        tree
    }

    /// Reads the files that are new or changed, in parallel, and makes the
    /// parts of the code and the documents.
    fn read_files(&self, state: &mut State, root: &Path, paths: &[String]) {
        let wanted: Vec<(&String, Stamp)> = paths.iter().filter(|p| file_source(p).is_some()).filter_map(|p| stamp(&root.join(p)).map(|s| (p, s))).collect();
        let changed: Vec<(&String, Stamp)> = wanted.iter().filter(|(p, s)| state.files.get(*p).is_none_or(|(known, _)| known != s)).copied().collect();
        state.read = changed.len();
        let held: HashSet<&String> = wanted.iter().map(|(p, _)| *p).collect();
        let before = state.files.len();
        state.files.retain(|p, _| held.contains(p));
        if changed.is_empty() && before == state.files.len() && state.parts.contains_key(&Source::Code) {
            return;
        }
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
        let size = changed.len().div_ceil(threads).max(1);
        let read: Vec<(String, (Stamp, Scanned))> = std::thread::scope(|scope| {
            let workers: Vec<_> = changed.chunks(size).map(|chunk| scope.spawn(move || chunk.iter().map(|(p, s)| (p.to_string(), (*s, scan(root, p)))).collect::<Vec<_>>())).collect();
            workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
        });
        state.files.extend(read);
        let mut part = Part { source: Source::Code, items: Vec::new(), branches: Vec::new() };
        let mut spoken: HashSet<String> = HashSet::new();
        // A readme speaks before a source file does.
        for source in [Source::Document, Source::Code] {
            for (path, _) in &wanted {
                let Some((_, scanned)) = state.files.get(*path) else { continue };
                let Some(item) = scanned.item.as_ref().filter(|i| i.source == source) else { continue };
                part.items.push(item.clone());
                if let (Some(text), Some(dir)) = (&scanned.directory, item.trail.last()) {
                    if spoken.insert(dir.clone()) {
                        part.branches.push(Arc::new(Branch { id: dir.clone(), sentence: text.clone(), terms: Terms::default(), above: None, discipline: false }));
                    }
                }
            }
        }
        let key = piton_source::revision(wanted.iter().map(|(p, s)| format!("{p}{s:?}")).collect::<String>().as_bytes());
        state.parts.insert(Source::Code, (key, Arc::new(part)));
    }

    /// The count of files that the last refresh read.
    pub fn files_read(&self) -> usize {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).read
    }
}

/// The tree of the project now, on this thread.
pub fn now(ctx: &ToolContext) -> Arc<Tree> {
    ctx.tree.refresh(&inputs(ctx))
}

/// The tree of the project now, or the parts that are ready when it still
/// builds after `wait`.
// piton: KnowledgeTree.freshness
pub async fn current(ctx: &ToolContext, wait: std::time::Duration) -> Arc<Tree> {
    let (keeper, inputs) = (ctx.tree.clone(), inputs(ctx));
    let library = inputs.library.clone();
    let work = tokio::task::spawn_blocking(move || keeper.refresh(&inputs));
    if let Ok(Ok(tree)) = tokio::time::timeout(wait, work).await {
        return tree;
    }
    let latest = ctx.tree.latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
    latest.unwrap_or_else(|| Arc::new(of_library(&library)))
}

/// Starts to build the tree in the background.
// piton: KnowledgeTree.freshness
pub fn warm(ctx: &ToolContext) {
    let (keeper, inputs) = (ctx.tree.clone(), inputs(ctx));
    std::thread::spawn(move || {
        keeper.refresh(&inputs);
    });
}
