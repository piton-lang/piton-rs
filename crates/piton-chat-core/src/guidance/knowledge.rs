//! Knowledge selection by discipline.
//!
//! piton: InstructionLibrary.disciplines
//!
//! The harness first recognizes each discipline of the work from the
//! discipline declarations of the library, then selects within each one.
//! Disciplines do not compete for slots: each recognized discipline keeps
//! its best entry before any discipline gets a second. The budget follows
//! the task. Nothing here calls a model.

use std::collections::{BTreeMap, BTreeSet};

use super::{name_stems, stem, stems, title, Entry, Library, Role, Selected, Selection, Signals};

/// The scale of a task, which sets the budget of its guidance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Tier {
    #[default]
    Question,
    Small,
    Ordinary,
    Substantial,
    Complex,
}

impl Tier {
    /// The target size of the guidance of a task of this scale, in tokens.
    // piton: InstructionLibrary.budget
    // piton: ChatLimits.guidance
    pub fn target(self) -> u64 {
        use crate::limits::*;
        match self {
            Tier::Question => GUIDANCE_QUESTION_TOKENS,
            Tier::Small => GUIDANCE_SMALL_TOKENS,
            Tier::Ordinary => GUIDANCE_ORDINARY_TOKENS,
            Tier::Substantial => GUIDANCE_SUBSTANTIAL_TOKENS,
            Tier::Complex => GUIDANCE_COMPLEX_TOKENS,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tier::Question => "a question",
            Tier::Small => "a small change",
            Tier::Ordinary => "an ordinary feature",
            Tier::Substantial => "a feature of several disciplines",
            Tier::Complex => "an application or architectural work",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// How the work concerns a discipline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    /// The task names it or its terms.
    Task,
    /// The earlier work of a follow-up, or the specification that the task
    /// concerns, names it.
    Continued,
    /// A discipline of the task implies it.
    Implied,
    /// The project uses its language or a dependency of it.
    Project,
}

impl Strength {
    pub fn as_str(self) -> &'static str {
        match self {
            Strength::Task => "task",
            Strength::Continued => "earlier work",
            Strength::Implied => "implied",
            Strength::Project => "project",
        }
    }
}

// piton: InstructionLibrary.selection
/// The importance of a candidate for the work. It decides the order of
/// allocation and of reduction; the order of discovery never does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Priority {
    /// The profile, always or appliesTo.
    Required,
    /// A primary objective concerns it, its discipline, or the entry that
    /// a relation reached it from.
    Objective,
    /// The request matches it.
    Task,
    /// The project, a start point, implication or earlier work.
    #[default]
    Context,
}

impl Priority {
    pub fn as_str(self) -> &'static str {
        match self {
            Priority::Required => "required",
            Priority::Objective => "objective",
            Priority::Task => "task",
            Priority::Context => "context",
        }
    }
}

/// A discipline that the work concerns.
#[derive(Debug, Clone, PartialEq)]
pub struct Recognized {
    pub name: String,
    pub title: String,
    pub strength: Strength,
    pub reason: String,
    /// The relevance of the discipline for the work: about 1 for a
    /// discipline that the task names, less for context and implication,
    /// more for a stressed one. It sets the share of the budget.
    pub weight: f32,
    /// The steps of implication from a discipline of the task. 0 for the
    /// task itself.
    pub depth: u8,
    /// True when a primary objective concerns the discipline.
    pub objective: bool,
}

/// The relevance below which implication and optional relations stop.
const RELEVANCE_FLOOR: f32 = 0.3;

/// The most entries that may use a rare term.
const RARE: usize = 4;

/// The relevance that each optional step keeps.
const RELEVANCE_STEP: f32 = 0.6;

/// A discipline of a bundled package that the project did not install.
#[derive(Debug, Clone, PartialEq)]
pub struct Unavailable {
    /// The install name, such as `guidance-terminal`.
    pub package: String,
    pub discipline: String,
    pub reason: String,
}

impl Unavailable {
    /// The command that installs the package.
    pub fn command(&self) -> String {
        format!("piton tether guidance:{}", self.package.trim_start_matches("guidance-"))
    }
}

/// How much of an entry a prompt holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Form {
    #[default]
    Full,
    /// The summary and the essential properties.
    Concise,
}

/// The terms of a task: stems of its words, its text for phrases, both
/// with the synonyms of the library, and the technologies that it names.
pub struct Terms {
    pub stems: BTreeSet<String>,
    /// The stems in order, with spaces around each: ` a b c `.
    pub text: String,
    /// Technologies that the task names in any way, also to exclude them.
    pub named: BTreeSet<String>,
    /// Technologies that the task names to use them, from the disciplines.
    pub requested: BTreeSet<String>,
    /// Terms that a synonym added, with the term of the task.
    pub expanded: BTreeMap<String, String>,
    /// The stems of the task alone, in order: ` a b c `.
    pub original: String,
    /// The requested technologies that the task says to use.
    pub required: BTreeSet<String>,
}

/// The stems of a phrase, joined by spaces.
fn phrase_stems(phrase: &str) -> String {
    phrase.split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| !w.is_empty()).map(stem).collect::<Vec<_>>().join(" ")
}

impl Terms {
    pub fn new(signals: &Signals, disciplines: &[&Entry]) -> Terms {
        let stems: BTreeSet<String> = signals.words.iter().map(|w| stem(w)).collect();
        let text = format!(" {} ", signals.text.split_whitespace().map(stem).collect::<Vec<_>>().join(" "));
        let mut terms = Terms { stems, original: text.clone(), text, named: BTreeSet::new(), requested: BTreeSet::new(), expanded: BTreeMap::new(), required: BTreeSet::new() };
        // piton: InstructionLibrary.disciplines
        // A term of the task counts as each term of its group. One pass:
        // a synonym never adds the synonyms of its synonyms.
        let mut added: Vec<(String, String)> = Vec::new();
        for discipline in disciplines {
            for group in &discipline.synonyms {
                if let Some(found) = group.iter().find(|t| terms.hit(t)) {
                    for term in group.iter().filter(|t| *t != found) {
                        added.push((term.clone(), found.clone()));
                    }
                }
            }
        }
        for (term, from) in added {
            let term = term.to_lowercase();
            if term.contains(' ') {
                terms.text.push_str(&format!("{} ", phrase_stems(&term)));
            } else {
                terms.stems.insert(stem(&term));
            }
            terms.expanded.entry(term).or_insert(from);
        }
        // A technology counts when the task names it. Only the curated
        // technologies of the disciplines count, so a common word such as
        // "three" never names a library.
        for discipline in disciplines {
            for tech in discipline.languages.iter().chain(&discipline.dependencies) {
                let tech = tech.to_lowercase();
                if tech.len() >= 3 && (signals.words.contains(&tech) || signals.text.contains(&format!(" {tech} "))) {
                    terms.named.insert(tech.clone());
                    // piton: InstructionLibrary.disciplines
                    // A comparison, an exclusion and the name of a palette
                    // request no technology.
                    use crate::readiness::Use;
                    let uses = crate::readiness::uses(&signals.raw, &tech);
                    if !uses.is_empty() && !uses.iter().any(|u| matches!(u, Use::Required | Use::Named)) {
                        // The word itself then shows no subject of the work.
                        terms.stems.remove(&stem(&tech));
                        terms.original = terms.original.replace(&format!(" {} ", stem(&tech)), " ");
                        continue;
                    }
                    if uses.contains(&Use::Required) {
                        terms.required.insert(tech.clone());
                    }
                    terms.requested.insert(tech);
                }
            }
        }
        // piton: InstructionLibrary.disciplines
        // A name that is also an ordinary word counts only where the text
        // requires the technology.
        let known = |word: &str| disciplines.iter().any(|d| d.technologies().any(|t| t.eq_ignore_ascii_case(word)));
        for tech in disciplines.iter().flat_map(|d| &d.technologies) {
            if crate::readiness::demands(&signals.raw, tech, &known) {
                let tech = tech.to_lowercase();
                terms.named.insert(tech.clone());
                terms.required.insert(tech.clone());
                terms.requested.insert(tech);
            }
        }
        terms
    }

    /// A term as the reason shows it: with the term of the task that a
    /// synonym added it for.
    pub fn shown(&self, term: &str) -> String {
        match self.expanded.get(&term.to_lowercase()) {
            Some(from) if !self.direct(term) => format!("{term} (as {from})"),
            _ => term.to_string(),
        }
    }

    /// True when the task itself has the term, not only a synonym of it.
    pub fn direct(&self, term: &str) -> bool {
        let term = term.trim().to_lowercase();
        if term.contains(' ') {
            self.original.contains(&format!(" {} ", phrase_stems(&term)))
        } else {
            self.original.split_whitespace().any(|w| w == stem(&term))
        }
    }

    /// True when the task has a term: a phrase in order, or a word.
    pub fn hit(&self, term: &str) -> bool {
        let term = term.trim().to_lowercase();
        if term.is_empty() {
            return false;
        }
        if term.contains(' ') {
            self.text.contains(&format!(" {} ", phrase_stems(&term)))
        } else {
            self.stems.contains(&stem(&term))
        }
    }

    pub fn is_empty(&self) -> bool {
        self.stems.is_empty()
    }
}

/// One candidate entry with its score and reasons.
#[derive(Debug, Clone)]
pub(crate) struct Candidate<'a> {
    entry: &'a Entry,
    score: u32,
    reasons: Vec<String>,
    discipline: String,
    /// True when only a start point or the project brings it: the concise
    /// form is enough until the budget has room.
    concise_first: bool,
    priority: Priority,
    /// The steps of the relation that reached it, 0 for a direct match.
    depth: u8,
    /// The path of relations that reached it.
    path: Option<String>,
}

/// The rank of a candidate: its importance, its evidence and its steps.
#[derive(Debug, Clone, Copy)]
struct Rank {
    priority: Priority,
    score: u32,
    depth: u8,
}

impl Candidate<'_> {
    fn rank(&self) -> Rank {
        Rank { priority: self.priority, score: self.score, depth: self.depth }
    }
}

/// The order of allocation: importance, then evidence, then steps, then
/// the order and the name of the entry.
fn by_rank(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    a.priority.cmp(&b.priority).then(b.score.cmp(&a.score)).then(a.depth.cmp(&b.depth)).then(a.entry.order.total_cmp(&b.entry.order)).then(a.entry.name.cmp(&b.entry.name))
}

/// True for a reason of the request itself: not the project, a start
/// point, the earlier work or what the agent says.
fn evidence(reason: &str) -> bool {
    strong(reason) && !reason.starts_with("the earlier work") && !reason.starts_with("the agent says")
}

/// True for a candidate that only its place as a start point brings.
fn start_only(c: &Candidate) -> bool {
    c.reasons.iter().all(|r| r.starts_with("start point of"))
}

/// True for an entry of a discipline of engineering itself.
fn discipline_of_general(library: &Library, entry: &Entry) -> bool {
    entry.discipline.as_deref().and_then(|d| library.get(d)).is_some_and(|d| d.level == "discipline" && d.origin == super::BUILT_IN)
}

/// True when a primary objective concerns a discipline: two of its terms,
/// or one of its technologies, are in the objective.
fn concerns_discipline(discipline: &Entry, primary: &Terms) -> bool {
    let terms: BTreeSet<String> = discipline.words.iter().filter(|w| primary.direct(w)).map(|w| stem(w)).collect();
    !primary.is_empty() && (terms.len() >= 2 || discipline.technologies().any(|t| primary.requested.contains(&t.to_lowercase())))
}

/// True when a primary objective concerns an entry: one of its terms or
/// technologies is in the objective.
fn concerns(entry: &Entry, primary: &Terms) -> bool {
    !primary.is_empty() && (entry.words.iter().any(|w| primary.direct(w)) || entry.languages.iter().chain(&entry.dependencies).any(|t| primary.requested.contains(&t.to_lowercase())))
}

/// The discipline key of an entry: its discipline, else its package.
pub fn discipline_of(entry: &Entry) -> String {
    match &entry.discipline {
        Some(name) => name.clone(),
        None if !entry.models.is_empty() => "models".into(),
        None => entry.origin.clone(),
    }
}

/// The reason of a discipline that only a chosen entry of it brings.
const ENTRY_CHOICE: &str = "the discovery of the task chose its entry";

/// The reason of an entry that is a primary choice.
const PRIMARY_CHOICE: &str = "the discovery of the task chose it as primary";

/// The tokens of the frame around the entries.
const FRAME: u64 = 400;

/// The title of a discipline key for people.
pub fn discipline_title(library: &Library, key: &str) -> String {
    match library.get(key).filter(|e| e.level == "discipline") {
        Some(_) => title(key),
        None if key == super::BUILT_IN => "Harness practice".into(),
        None if key == "models" => "Model guidance".into(),
        None if key == super::PROJECT => "Project knowledge".into(),
        None => {
            let name = key.trim_start_matches("guidance-");
            let mut out = String::new();
            for (i, c) in name.chars().enumerate() {
                if i == 0 {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
            }
            out
        }
    }
}

/// Rates a task by its breadth and length, for its budget. The word
/// lists come from the reference guidance FeatureWork and PrototypeWork.
// piton: InstructionLibrary.budget
pub fn tier(library: &Library, signals: &Signals, terms: &Terms, direct: usize, implied: usize) -> Tier {
    let length = signals.text.split_whitespace().count();
    if length == 0 {
        return Tier::Small;
    }
    if signals.activity {
        return Tier::Small;
    }
    if signals.question && direct == 0 && length <= 14 {
        return Tier::Question;
    }
    // Breadth: the disciplines of the task, and half of the implied ones.
    let mut breadth = direct * 2 + implied;
    // A long task or a large specification of the work is wider.
    if length > 80 || signals.scope > 6 {
        breadth += 2;
    }
    if length > 250 || signals.scope > 20 {
        breadth += 2;
    }
    // A short request that adds or builds something is a feature, not an
    // edit: "Add a preferences dialog".
    let opening: Vec<&str> = terms.original.split_whitespace().take(3).collect();
    let feature = library.get("FeatureWork").is_some_and(|e| e.words.iter().any(|w| opening.contains(&stem(w).as_str())));
    let tier = match breadth {
        0..=2 if length <= 12 => if feature { Tier::Ordinary } else { Tier::Small },
        0..=2 => Tier::Ordinary,
        3..=5 => Tier::Ordinary,
        6..=9 => Tier::Substantial,
        _ => Tier::Complex,
    };
    // A prototype needs less engineering detail.
    let prototype = library.get("PrototypeWork").is_some_and(|e| e.words.iter().any(|w| terms.direct(w)));
    match (prototype, tier) {
        (true, Tier::Complex) => Tier::Substantial,
        (true, Tier::Substantial) => Tier::Ordinary,
        (true, Tier::Ordinary) => Tier::Small,
        (_, tier) => tier,
    }
}

/// The weight that stress gives a discipline: its own terms that the task
/// uses directly, and an emphasis word in front of one of them.
fn emphasis(library: &Library, discipline: &Entry, terms: &Terms) -> f32 {
    let tokens: Vec<&str> = terms.original.split_whitespace().collect();
    let own: BTreeSet<String> = discipline.words.iter().filter(|w| !w.contains(' ')).map(|w| stem(w)).chain(discipline.languages.iter().chain(&discipline.dependencies).map(|t| stem(t))).collect();
    let direct = tokens.iter().filter(|t| own.contains(**t)).count();
    let mut weight = 0.15 * direct.min(4) as f32;
    if let Some(stress) = library.get("Emphasis") {
        let stressed: BTreeSet<String> = stress.words.iter().map(|w| stem(w)).collect();
        for (i, token) in tokens.iter().enumerate() {
            if own.contains(*token) && tokens[i.saturating_sub(3)..i].iter().any(|t| stressed.contains(*t)) {
                weight += 0.4;
                break;
            }
        }
    }
    weight
}

impl Entry {
    /// The words of a discipline that recognize it in a text. Words that
    /// other work also uses count only beside another term of it.
    // piton: InstructionLibrary.disciplines
    pub fn recognized_by(&self, terms: &Terms) -> Vec<&String> {
        let words: Vec<&String> = self.words.iter().filter(|w| terms.hit(w)).collect();
        // Several synonyms of one word of the text count as that word.
        let origin = |w: &&String| terms.expanded.get(&w.to_lowercase()).filter(|_| !terms.direct(w)).map_or_else(|| stem(w), |from| stem(from));
        let different: BTreeSet<String> = words.iter().map(origin).collect();
        let shared: BTreeSet<String> = self.ambiguous.iter().map(|w| stem(w)).collect();
        match different.iter().any(|w| !shared.contains(w)) || different.len() >= 2 {
            true => words,
            false => Vec::new(),
        }
    }

    /// The languages, the dependencies and the names of technologies.
    pub fn technologies(&self) -> impl Iterator<Item = &String> {
        self.languages.iter().chain(&self.dependencies).chain(&self.technologies)
    }
}

impl Library {
    /// The discipline declarations of the library for a role.
    pub fn disciplines(&self, role: Role) -> Vec<&Entry> {
        self.entries.iter().filter(|e| e.level == "discipline" && e.for_role(role) && !self.settings.exclude.contains(&e.name)).collect()
    }

    /// The concise form of an entry: its brief, else its summary, then its
    /// essential properties, with the name for retrieval. A brief without
    /// essentials stands alone.
    // piton: InstructionLibrary.selection
    pub fn concise(&self, entry: &Entry) -> String {
        self.concise_for(entry, None)
    }

    /// The concise form for a role: only properties that render for it.
    pub fn concise_for(&self, entry: &Entry, role: Option<Role>) -> String {
        // piton: InstructionLibrary.levels
        // The brief speaks to the roles that build and check.
        if let Some(role) = role.filter(|r| entry.own_part(*r)) {
            return entry.text_for(role).to_string();
        }
        let mut parts = vec![entry.brief.clone().unwrap_or_else(|| entry.summary.clone())];
        let names: Vec<String> = if !entry.essentials.is_empty() {
            entry.essentials.iter().filter(|k| entry.visible(k, role)).cloned().collect()
        } else if entry.brief.is_none() {
            entry.properties.iter().map(|(k, _)| k.clone()).filter(|k| entry.visible(k, role)).take(1).collect()
        } else {
            Vec::new()
        };
        for name in names {
            if let Some(text) = entry.property(&name) {
                parts.push(text);
            }
        }
        parts.push(format!("{} guidance_query {} returns the whole entry.)", super::CONCISE, entry.name));
        parts.join("\n\n")
    }

    /// The text of one selected entry, as a prompt holds it.
    // piton: InstructionLibrary.budget
    // A concise form that costs more than the full text is not used.
    pub fn entry_block(&self, selected: &Selected, role: Option<Role>) -> Option<String> {
        let entry = self.get(&selected.name)?;
        let full = match role {
            Some(role) => entry.text_for(role),
            None => entry.text.as_str(),
        };
        let concise = self.concise_for(entry, role);
        Some(match selected.form {
            Form::Concise if concise.len() < full.len() => format!("## {}\n\n{}", title(&entry.name), concise),
            _ => format!("## {}\n\n{full}{}", title(&entry.name), entry.sources_hint()),
        })
    }

    /// Recognizes the disciplines of the work, with their weights.
    // piton: InstructionLibrary.disciplines
    pub fn recognize(&self, signals: &Signals, terms: &Terms, context: &Terms) -> Vec<Recognized> {
        let role = signals.role;
        let mut out: Vec<Recognized> = Vec::new();
        // piton: InstructionLibrary.assistance
        // A discovery replaces the match of words: its disciplines lead.
        // An activity is an event of the work, so its words still count, but
        // only within the disciplines that `concerned` permits.
        let chosen = signals.discovery.as_ref().filter(|_| !signals.activity);
        let mut single: Vec<(String, String)> = Vec::new();
        if let Some(found) = chosen {
            let refused = self.unconfirmed(signals, terms, context);
            for (primary, choice) in found.primary.iter().map(|c| (true, c)).chain(found.supporting.iter().map(|c| (false, c))) {
                if refused.contains(&choice.name) {
                    continue;
                }
                if !self.disciplines(role).iter().any(|d| d.name == choice.name) {
                    single.extend(self.get(&choice.name).filter(|e| e.listed() && (found.question || e.for_role(role))).map(|e| (discipline_of(e), e.name.clone())));
                    continue;
                }
                let reason = format!("the discovery of the task chose it as {}", if primary { "primary" } else { "supporting" });
                out.push(Recognized { name: choice.name.clone(), title: title(&choice.name), strength: Strength::Task, reason, weight: if primary { 1.8 } else { 0.9 }, depth: 0, objective: primary });
            }
            // A chosen entry recognizes its discipline for itself only: the
            // start points of the discipline stay back.
            for (key, name) in single {
                if !out.iter().any(|r| r.name == key) {
                    out.push(Recognized { title: discipline_title(self, &key), name: key, strength: Strength::Task, reason: format!("{ENTRY_CHOICE} {name}"), weight: 0.9, depth: 0, objective: false });
                }
            }
        }
        for discipline in self.disciplines(role) {
            let named: Vec<&String> = discipline.technologies().filter(|t| terms.requested.contains(&t.to_lowercase())).collect();
            let mut words = discipline.recognized_by(terms);
            words.sort_by_key(|w| !terms.direct(w));
            let project: Vec<&String> = discipline
                .languages
                .iter()
                .filter(|l| signals.languages.contains(&l.to_lowercase()))
                .chain(discipline.dependencies.iter().filter(|d| signals.dependencies.contains(&d.to_lowercase())))
                .collect();
            if chosen.is_some() && out.iter().any(|r| r.name == discipline.name) {
                continue;
            }
            let kinds: Vec<&String> = discipline.tasks.iter().filter(|t| signals.tasks.contains(&t.to_lowercase())).collect();
            let earlier: Vec<&String> = discipline
                .technologies()
                .filter(|t| context.requested.contains(&t.to_lowercase()))
                .chain(discipline.recognized_by(context))
                .collect();
            let required: Vec<&String> = named.iter().copied().filter(|t| terms.required.contains(&t.to_lowercase())).collect();
            let (strength, reason, weight) = if chosen.is_some() && !required.is_empty() {
                // piton: InstructionLibrary.assistance
                // A discovery never takes away what the work requires.
                (Strength::Task, format!("the work requires {}", join(&required, 3)), 1.0 + emphasis(self, discipline, terms))
            } else if chosen.is_some() {
                // The facts of the project stay, and the kind of the work
                // concerns the disciplines of engineering itself.
                if discipline.origin == super::BUILT_IN && kinds.iter().any(|k| *k != "new-project") {
                    (Strength::Task, format!("task {}", join(&kinds, 2)), 0.8)
                } else if !project.is_empty() {
                    (Strength::Project, format!("the project uses {}", join(&project, 3)), 0.3)
                } else {
                    continue;
                }
            } else if !named.is_empty() {
                (Strength::Task, format!("the task names {}", join(&named, 3)), 1.0 + emphasis(self, discipline, terms))
            } else if !words.is_empty() {
                (Strength::Task, format!("the task says {}", words.iter().take(3).map(|w| terms.shown(w)).collect::<Vec<_>>().join(", ")), 1.0 + emphasis(self, discipline, terms))
            } else if !kinds.is_empty() && !signals.text.trim().is_empty() {
                (Strength::Task, format!("task {}", join(&kinds, 2)), 0.8)
            } else if !earlier.is_empty() {
                (Strength::Continued, format!("the earlier work says {}", join(&earlier, 3)), 0.6)
            } else if !project.is_empty() {
                (Strength::Project, format!("the project uses {}", join(&project, 3)), 0.3)
            } else {
                continue;
            };
            out.push(Recognized { name: discipline.name.clone(), title: title(&discipline.name), strength, reason, weight, depth: 0, objective: false });
        }
        // piton: InstructionLibrary.relationships
        // Implication goes through several disciplines. Its relevance falls
        // at each step, and a step below the floor needs words of the work.
        let mut queue: Vec<(String, f32, u8)> = out.iter().filter(|r| matches!(r.strength, Strength::Task | Strength::Continued) && !r.reason.starts_with(ENTRY_CHOICE)).map(|r| (r.name.clone(), r.weight.min(1.0), 0)).collect();
        let mut visited: BTreeSet<String> = queue.iter().map(|(n, _, _)| n.clone()).collect();
        while !queue.is_empty() {
            let (by, weight, depth) = queue.remove(0);
            let Some(from) = self.get(&by) else { continue };
            for name in from.implies.clone() {
                let Some(discipline) = self.get(&name).filter(|e| e.level == "discipline" && e.for_role(role)) else { continue };
                let reached = weight * RELEVANCE_STEP;
                let matched = discipline.words.iter().any(|w| terms.hit(w) || context.hit(w));
                if reached < RELEVANCE_FLOOR && (!matched || chosen.is_some()) {
                    continue;
                }
                let path = if depth == 0 { title(&by) } else { format!("{} (implied)", title(&by)) };
                match out.iter_mut().find(|r| r.name == name) {
                    Some(found) if found.strength == Strength::Project => {
                        found.strength = Strength::Implied;
                        found.reason = format!("{path} implies it; {}", found.reason);
                        found.weight = reached.max(found.weight);
                        found.depth = depth + 1;
                    }
                    Some(_) => {}
                    None => out.push(Recognized { name: name.clone(), title: title(&name), strength: Strength::Implied, reason: format!("{path} implies it"), weight: reached, depth: depth + 1, objective: false }),
                }
                if visited.insert(name.clone()) {
                    queue.push((name, reached, depth + 1));
                }
            }
        }
        out
    }

    /// The disciplines that a discovery permits for the work: its choices
    /// with what they imply, the technologies that the project uses, and
    /// the disciplines of engineering itself. `None` without a discovery.
    // piton: InstructionLibrary.assistance
    fn concerned(&self, signals: &Signals, terms: &Terms, context: &Terms) -> Option<BTreeSet<String>> {
        let found = signals.discovery.as_ref()?;
        let mut out = BTreeSet::new();
        for d in self.entries.iter().filter(|e| e.level == "discipline") {
            let project = d.languages.iter().any(|l| signals.languages.contains(&l.to_lowercase())) || d.dependencies.iter().any(|x| signals.dependencies.contains(&x.to_lowercase()));
            let required = d.technologies().map(|t| t.to_lowercase()).any(|t| terms.required.contains(&t) || context.required.contains(&t));
            if project || required || d.origin == super::BUILT_IN {
                out.insert(d.name.clone());
            }
        }
        out.extend(self.reach(found));
        Some(out)
    }

    /// The choices of a discovery with each discipline that they imply.
    fn reach(&self, found: &crate::selector::Discovery) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = found.choices().map(|c| self.get(&c.name).filter(|e| e.level != "discipline").map(discipline_of).unwrap_or_else(|| c.name.clone())).collect();
        let mut queue: Vec<String> = out.iter().cloned().collect();
        while let Some(name) = queue.pop() {
            for next in self.get(&name).map(|d| d.implies.clone()).unwrap_or_default() {
                if out.insert(next.clone()) {
                    queue.push(next);
                }
            }
        }
        out
    }

    /// True when a discovery covers a discipline: a choice, an implied one
    /// or a discipline of engineering itself.
    pub fn covers(&self, found: &crate::selector::Discovery, name: &str) -> bool {
        self.get(name).is_none_or(|d| d.level != "discipline" || d.origin == super::BUILT_IN) || self.reach(found).contains(name)
    }

    /// The technologies of a discovery that the resolved specification does
    /// not confirm, for the roles that build from it. The specification
    /// wins: when it names other technologies, these choices select nothing.
    // piton: InstructionLibrary.assistance
    pub fn unconfirmed(&self, signals: &Signals, terms: &Terms, context: &Terms) -> BTreeSet<String> {
        let Some(found) = signals.discovery.as_ref().filter(|_| signals.role != Role::Author) else { return BTreeSet::new() };
        if terms.requested.is_empty() && context.requested.is_empty() {
            return BTreeSet::new();
        }
        found
            .choices()
            .filter_map(|c| self.get(&c.name))
            .filter(|d| {
                let technologies: Vec<String> = d.technologies().map(|t| t.to_lowercase()).collect();
                let known = |t: &String| signals.languages.contains(t) || signals.dependencies.contains(t) || terms.requested.contains(t) || context.requested.contains(t);
                !technologies.is_empty() && !technologies.iter().any(known) && !d.words.iter().any(|w| terms.hit(w) || context.hit(w))
            })
            .map(|d| d.name.clone())
            .collect()
    }

    /// Selects the guidance of one prompt.
    // piton: InstructionLibrary.selection
    pub fn select(&self, signals: &Signals) -> Selection {
        let role = signals.role;
        let disciplines = self.disciplines(role);
        let terms = Terms::new(signals, &disciplines);
        let context_signals = {
            let mut c = Signals::new(role);
            c.add_words(&signals.context);
            c
        };
        let context = Terms::new(&context_signals, &disciplines);
        let weak = {
            let mut w = Signals::new(role);
            w.add_words(&signals.weak);
            Terms::new(&w, &disciplines)
        };
        let mut recognized = self.recognize(signals, &terms, &context);
        // piton: InstructionLibrary.intent
        // The primary objectives concern some disciplines more than others.
        let primary = {
            let mut p = Signals::new(role);
            p.add_words(&signals.primary_text());
            Terms::new(&p, &disciplines)
        };
        let rare = self.rare_stems();
        // piton: InstructionLibrary.selection
        // The statements of the request: each objective without the
        // excluded ones, else each sentence of the task. The terms of a
        // description must occur together in one statement, so that a long
        // task does not match a description by chance.
        let statements: Vec<Terms> = {
            use super::intent::Kind;
            let kinds = [Kind::Primary, Kind::Supporting, Kind::Limited, Kind::Preserved];
            let objectives: Vec<String> = signals.objectives.iter().filter(|o| kinds.contains(&o.kind)).map(|o| o.subject.clone()).filter(|t| !t.trim().is_empty()).collect();
            let texts = if objectives.is_empty() { sentences(&signals.raw) } else { objectives };
            texts
                .iter()
                .map(|text| {
                    let mut r = Signals::new(role);
                    r.add_words(text);
                    Terms::new(&r, &disciplines)
                })
                .collect()
        };
        // piton: InstructionLibrary.assistance
        let concerned = self.concerned(signals, &terms, &context);
        let unrelated = |key: &str| concerned.as_ref().is_some_and(|c| !c.contains(key) && self.get(key).is_some_and(|d| d.level == "discipline"));
        recognized.retain(|r| !unrelated(&r.name));
        for r in recognized.iter_mut().filter(|_| signals.discovery.is_none() || signals.activity) {
            if self.get(&r.name).is_some_and(|d| concerns_discipline(d, &primary)) {
                r.objective = true;
                r.weight += 1.0;
                r.reason = format!("{}; a primary objective concerns it", r.reason);
            }
        }
        // piton: InstructionLibrary.selection
        // The work can name a language only to leave it as it is, next to
        // another one. Its knowledge, and that of the project below it, then
        // has no part in the work.
        let kept = self.kept_languages(signals, &terms);
        let mut withheld: Vec<(String, String)> = Vec::new();
        if !kept.is_empty() {
            let all = signals.languages.iter().all(|l| kept.contains(l));
            recognized.retain(|r| {
                let Some(d) = self.get(&r.name).filter(|d| d.level == "discipline") else { return true };
                let own = !d.languages.is_empty() && d.languages.iter().all(|l| kept.contains(&l.to_lowercase()));
                let below = all && r.strength == Strength::Project;
                if own || below {
                    withheld.push((r.name.clone(), format!("the work leaves {} unchanged", kept.iter().cloned().collect::<Vec<_>>().join(", "))));
                }
                !(own || below)
            });
        }
        let unrelated = |key: &str| unrelated(key) || withheld.iter().any(|(n, _)| n == key);
        let mut selection = Selection { role: Some(role), objectives: signals.objectives.clone(), ..Selection::default() };
        if let Some(found) = &signals.discovery {
            selection.discovery = found.lines();
            selection.unconfirmed = self.unconfirmed(signals, &terms, &context).into_iter().collect();
        }
        // piton: InstructionLibrary.assistance
        // A question gets what the discovery chose, for each role.
        let asked: BTreeSet<&str> = signals.discovery.as_ref().filter(|d| d.question && !signals.activity).map(|d| d.choices().map(|c| c.name.as_str()).collect()).unwrap_or_default();
        let eligible = |e: &Entry| {
            (e.for_role(role) || asked.contains(e.name.as_str()))
                && !self.settings.exclude.contains(&e.name)
                && signals.permits(e)
                && matches!(e.level.as_str(), "selected" | "demand" | "reference")
        };
        // The candidates, and the entries that only the catalogue lists.
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut related: Vec<(u32, &Entry, String)> = Vec::new();
        for entry in self.entries.iter().filter(|e| eligible(e)) {
            let key = discipline_of(entry);
            let found = recognized.iter().find(|r| r.name == key).cloned();
            let (mut score, mut reasons, mut concise_first) = self.score(entry, signals, &terms, &context, &weak, &primary, found.as_ref(), &statements);
            // piton: InstructionLibrary.assistance
            // A chosen entry arrives itself, before each other match.
            if let Some(choice) = signals.discovery.as_ref().filter(|_| !signals.activity && !selection.unconfirmed.contains(&entry.name)) {
                let place = if choice.primary.iter().any(|c| c.name == entry.name) { Some(PRIMARY_CHOICE) } else { choice.supporting.iter().any(|c| c.name == entry.name).then_some("the discovery of the task chose it as supporting") };
                if let Some(place) = place {
                    score += 40;
                    reasons.insert(0, place.into());
                    concise_first = false;
                }
            }
            // piton: InstructionLibrary.inspection
            if signals.present.contains(&entry.name) {
                if !reasons.is_empty() {
                    selection.available.push((entry.name.clone(), format!("{}; the context already holds it", reasons.join("; "))));
                }
                continue;
            }
            // piton: InstructionLibrary.selection
            // A description of an effect finds the knowledge of its
            // technique: terms that are rare in the library and that the
            // summary or the brief of the entry use.
            // Only the request counts, not the resolved specification or the
            // results that a long task carries: those use many terms by chance.
            if reasons.is_empty() && entry.level != "reference" {
                let described = statements.iter().map(|r| self.described(entry, r, &rare)).max_by_key(Vec::len).unwrap_or_default();
                if described.len() >= 2 {
                    score = 2 * described.len().min(4) as u32;
                    reasons.push(format!("described by the task: {}", described.join(", ")));
                }
            }
            if !reasons.is_empty() {
                // The evidence of the discipline counts too: the distinct
                // words of the task that it uses, at most three.
                score += self.get(&key).filter(|d| d.level == "discipline").map(|d| d.words.iter().filter(|w| terms.direct(w)).map(|w| stem(w)).collect::<BTreeSet<_>>().len().min(3) as u32).unwrap_or(0);
                // Knowledge specific to the role counts more for it.
                if entry.roles.len() == 1 || entry.scoped.iter().any(|(_, roles)| roles.len() == 1 && roles[0] == role.as_str()) {
                    score += 2;
                }
                candidates.push(Candidate { entry, score, reasons, discipline: key, concise_first, priority: Priority::Context, depth: 0, path: None });
                continue;
            }
            // The catalogue: two distinct terms of its words, name or
            // summary, one of them of its own words. One word alone can mean
            // something else.
            let own: BTreeSet<String> = entry.words.iter().filter(|w| terms.hit(w)).map(|w| stem(w)).collect();
            let mut described = name_stems(&entry.name);
            described.extend(stems(&entry.summary));
            described.retain(|s| terms.stems.contains(s));
            described.extend(own.iter().cloned());
            if !own.is_empty() && described.len() >= 2 && entry.level != "reference" && !unrelated(&key) {
                related.push(((own.len() * 2 + described.len()) as u32, entry, "words of the task match it".into()));
            }
        }
        // An entry that the task matches recognizes its discipline.
        for candidate in candidates.iter().filter(|c| !unrelated(&c.discipline)) {
            if !recognized.iter().any(|r| r.name == candidate.discipline) && candidate.reasons.iter().any(|r| evidence(r)) {
                let objective = concerns(candidate.entry, &primary) || self.described(candidate.entry, &primary, &rare).len() >= 2;
                recognized.push(Recognized {
                    name: candidate.discipline.clone(),
                    title: discipline_title(self, &candidate.discipline),
                    strength: Strength::Task,
                    reason: format!("{} matches the task{}", candidate.entry.name, if objective { "; a primary objective concerns it" } else { "" }),
                    weight: if objective { 1.8 } else { 0.8 },
                    depth: 0,
                    objective,
                });
            }
        }
        // piton: InstructionLibrary.disciplines
        // The start points of a technology deliver when no entry of it
        // matches the work more closely. The principles of engineering
        // itself apply next to a more specific practice.
        // A new application needs both.
        let whole = signals.tasks.contains("new-project");
        let technology = |d: &Entry| !whole && d.technologies().next().is_some();
        let closer: BTreeSet<String> = candidates.iter().filter(|c| c.reasons.iter().any(|r| evidence(r)) && !start_only(c)).filter(|c| c.entry.level == "demand" && self.get(&c.discipline).is_some_and(|d| technology(d) && !d.members.contains(&c.entry.name))).map(|c| c.discipline.clone()).collect();
        candidates.retain(|c| {
            let keep = !start_only(c) || !closer.contains(&c.discipline);
            if !keep {
                selection.available.push((c.entry.name.clone(), format!("{}; another entry of the discipline matches the work more closely", c.reasons.join("; "))));
            }
            keep
        });
        // Candidates of a discipline that nothing recognized wait in the
        // catalogue.
        candidates.retain(|c| {
            let keep = recognized.iter().any(|r| r.name == c.discipline) || c.reasons.iter().any(|r| mandatory(r));
            if !keep && !unrelated(&c.discipline) {
                selection.available.push((c.entry.name.clone(), c.reasons.join("; ")));
            }
            keep
        });
        // The scale comes from the request itself; the earlier work of a
        // follow-up adds one step at most.
        let supporting = recognized.iter().filter(|r| r.reason.ends_with("chose it as supporting") || r.reason.starts_with(ENTRY_CHOICE)).count();
        let direct = recognized.iter().filter(|r| r.strength == Strength::Task).count().saturating_sub(supporting) + usize::from(recognized.iter().any(|r| r.strength == Strength::Continued));
        let implied = recognized.iter().filter(|r| r.strength == Strength::Implied).count() / 2 + supporting;
        let tier = tier(self, signals, &terms, direct, implied);
        // piton: InstructionLibrary.budget
        // The room of the context: the window less the request, the output
        // limit and a reserve for the tool results to come. The guidance
        // takes at most half of it.
        let mut budget = tier.target();
        // piton: InstructionLibrary.budget
        // A question can need an entry that is larger than its target. The
        // choices raise a small target, and the contents that the user asks
        // for come on top.
        if let Some(choice) = signals.discovery.as_ref().filter(|_| !signals.activity) {
            let wanted: u64 = candidates.iter().filter(|c| c.reasons[0].starts_with("the discovery of the task chose it")).map(|c| c.entry.tokens_for(role) + 40).sum();
            if wanted > 0 {
                budget = budget.max((wanted + FRAME).min(Tier::Substantial.target()));
            }
            if role != Role::Reviewer {
                // The library gives the contents of its own branches only.
                selection.overview = choice.overview.iter().filter(|n| *n == super::ALL || self.get(n).is_some()).cloned().collect();
                budget += selection.overview.iter().map(|n| crate::usage::estimate_tokens(&self.overview(n))).sum::<u64>();
            }
        }
        // The reviewer examines the work; the rest is a query away.
        if role == Role::Reviewer {
            budget /= 2;
        }
        if signals.window > 0 {
            let used = if signals.used > 0 { signals.used } else { signals.window / 4 };
            let room = signals.window.saturating_sub(used + signals.reserve + signals.window / 5);
            selection.room = Some(room);
            budget = budget.min(room / 2);
        }
        // piton: InstructionLibrary.budget
        // The guidance never dominates the working context.
        if signals.working > 0 {
            budget = budget.min(signals.working / 6);
        }
        if let Some(limit) = self.settings.budget {
            budget = budget.min(limit as u64);
        }
        selection.tier = tier;
        selection.budget = budget;
        selection.request = signals.used;
        // A small change does not need the knowledge of the technologies of
        // the project, for any role; the author gets it for feature work.
        if tier <= Tier::Small && !signals.text.trim().is_empty() || signals.text.trim().is_empty() && role == Role::Author {
            candidates.retain(|c| {
                let strength = recognized.iter().find(|r| r.name == c.discipline).map(|r| r.strength);
                let keep = strength != Some(Strength::Project) || c.reasons.iter().any(|r| strong(r));
                if !keep {
                    selection.available.push((c.entry.name.clone(), format!("{}; the project uses it, and the task is {}", c.reasons.join("; "), tier.label())));
                }
                keep
            });
        }
        // piton: InstructionLibrary.placement
        // The author gets a technology of the project when the request
        // concerns it: the technology implies a discipline of the task, or
        // the work is substantial. A redesign of an egui interface gets egui
        // knowledge, not Rust knowledge.
        if role == Role::Author && tier < Tier::Substantial {
            let task: BTreeSet<&str> = recognized.iter().filter(|r| matches!(r.strength, Strength::Task | Strength::Continued)).map(|r| r.name.as_str()).collect();
            let relevant = |key: &str| self.get(key).is_some_and(|d| d.implies.iter().any(|i| task.contains(i.as_str())));
            candidates.retain(|c| {
                let project = recognized.iter().find(|r| r.name == c.discipline).is_some_and(|r| r.strength == Strength::Project);
                let keep = !project || relevant(&c.discipline) || c.reasons.iter().any(|r| strong(r));
                if !keep {
                    selection.available.push((c.entry.name.clone(), format!("{}; the request does not concern this technology of the project", c.reasons.join("; "))));
                }
                keep
            });
        }
        // piton: InstructionLibrary.intent
        // The importance of each candidate: required, the objective, the
        // request, or context.
        for c in candidates.iter_mut() {
            let discipline_objective = recognized.iter().any(|r| r.name == c.discipline && r.objective);
            // A description alone is weaker evidence than a word.
            let described_only = c.reasons.iter().all(|r| r.starts_with("described by the task") || !evidence(r));
            let direct = c.reasons.iter().any(|r| evidence(r)) && (!described_only || self.described(c.entry, &primary, &rare).len() >= 2);
            c.priority = if c.reasons.iter().any(|r| mandatory(r)) {
                Priority::Required
            } else if c.reasons.iter().any(|r| r == PRIMARY_CHOICE) {
                Priority::Objective
            } else if (direct && (concerns(c.entry, &primary) || self.described(c.entry, &primary, &rare).len() >= 2))
                || (discipline_objective && c.reasons.iter().any(|r| r.starts_with("entry point of") || r.starts_with("start point of")))
            {
                // The entry concerns a primary objective itself, or it is
                // where the discipline of the objective starts.
                Priority::Objective
            } else if direct
                || c.reasons.iter().any(|r| r.starts_with("entry point of") && recognized.iter().any(|d| d.name == c.discipline && d.strength == Strength::Task && (d.reason.starts_with("the task") || d.reason.starts_with("the discovery"))))
                || (c.entry.roles.len() == 1 && recognized.iter().any(|d| d.name == c.discipline))
            {
                Priority::Task
            } else {
                Priority::Context
            };
        }
        // piton: InstructionLibrary.relationships
        // Relevance goes along relations before allocation.
        self.propagate(&mut candidates, signals, &terms, &context, &rare, &|e: &Entry| eligible(e) && !unrelated(&discipline_of(e)));
        candidates.sort_by(by_rank);
        let mut state = Allocation { library: self, signals, budget, used: 0, taken: BTreeSet::new(), blocked: BTreeMap::new(), selection };
        // Pass 1: the required knowledge and the knowledge of the objective,
        // in full where the budget has room.
        for c in candidates.iter().filter(|c| c.priority <= Priority::Objective) {
            let form = if c.concise_first { Form::Concise } else { Form::Full };
            state.add(c.entry, form, &c.reasons.join("; "), &c.discipline, c.rank(), c.priority == Priority::Required);
        }
        // Pass 2: each other discipline of the request gets its best entry,
        // concise, so that one discipline never takes the whole budget.
        let mut represented: BTreeSet<String> = state.selection.selected.iter().map(|s| s.discipline.clone()).collect();
        let of_task = |key: &str| recognized.iter().any(|r| r.name == key && r.strength == Strength::Task);
        for c in candidates.iter().filter(|c| c.priority == Priority::Task || (c.priority == Priority::Context && of_task(&c.discipline))) {
            if represented.insert(c.discipline.clone()) {
                state.add(c.entry, Form::Concise, &c.reasons.join("; "), &c.discipline, c.rank(), false);
            }
        }
        // Pass 3: the rest by importance and rank, concise. A long entry never
        // pushes out several others; pass 4 makes the first ones whole.
        for c in &candidates {
            if state.taken.contains(&c.entry.name) {
                continue;
            }
            let concise = state.cost(c.entry, Form::Concise);
            let reason = c.reasons.join("; ");
            if (c.concise_first || c.score >= 4 || c.priority <= Priority::Task || c.depth > 0 || of_task(&c.discipline)) && state.used + concise <= budget {
                state.add(c.entry, Form::Concise, &reason, &c.discipline, c.rank(), false);
            } else if state.used + concise <= budget {
                state.drop(&c.entry.name, format!("{reason}; a weak match of {} importance, listed for retrieval", c.priority.as_str()));
            } else {
                state.drop(&c.entry.name, format!("{reason}; {} importance, over the budget of {budget} tokens for {}", c.priority.as_str(), tier.label()));
            }
        }
        // Pass 4: concise entries become whole where the budget has room,
        // by importance and rank.
        for c in &candidates {
            let Some(index) = state.selection.selected.iter().position(|s| s.name == c.entry.name && s.form == Form::Concise) else { continue };
            // Knowledge that only context brings stays concise.
            if c.priority == Priority::Context {
                continue;
            }
            let extra = c.entry.tokens_for(role).saturating_sub(state.selection.selected[index].tokens);
            if state.used + extra <= budget {
                state.used += extra;
                let selected = &mut state.selection.selected[index];
                selected.form = Form::Full;
                selected.tokens = c.entry.tokens_for(role);
            }
        }
        let Allocation { used, taken, mut selection, .. } = state;
        selection.tokens = used;
        // The catalogue: what did not fit, then related reading and the
        // entries that the words of the task find.
        let mut catalogue: Vec<String> = Vec::new();
        let listable = |name: &String| self.get(name).is_some_and(|e| eligible(e) && e.level != "reference") && !taken.contains(name) && !signals.present.contains(name);
        for name in selection.dropped.iter().map(|(n, _)| n).chain(selection.available.iter().map(|(n, _)| n)) {
            if listable(name) && !catalogue.contains(name) {
                catalogue.push(name.clone());
            }
        }
        related.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.order.total_cmp(&b.1.order)).then(a.1.name.cmp(&b.1.name)));
        for (_, entry, _) in &related {
            if listable(&entry.name) && !catalogue.contains(&entry.name) {
                catalogue.push(entry.name.clone());
            }
        }
        let mut named: Vec<String> = Vec::new();
        if !signals.task_only {
            for part in ["base", "harness", "piton", "role"] {
                for entry in self.core(role, part) {
                    named.extend(entry.see.iter().cloned());
                }
            }
        }
        for selected in &selection.selected {
            if let Some(entry) = self.get(&selected.name) {
                named.extend(entry.see.iter().cloned());
            }
        }
        for name in named {
            if listable(&name) && !catalogue.contains(&name) {
                catalogue.push(name);
            }
        }
        catalogue.truncate(8 + 4 * tier.index());
        selection.catalogue = catalogue;
        selection.disciplines = recognized
            .into_iter()
            .filter(|r| r.strength != Strength::Project || selection.selected.iter().any(|s| s.discipline == r.name))
            .collect();
        selection.disciplines.sort_by(|a, b| a.strength.cmp(&b.strength).then(b.weight.total_cmp(&a.weight)).then(a.name.cmp(&b.name)));
        // piton: GuidancePackages.availability
        if !terms.is_empty() {
            selection.unavailable = self.unavailable(signals, &terms);
        }
        let mut activated: Vec<String> = selection.selected.iter().filter_map(|s| self.get(&s.name)).filter(|e| e.activated).map(|e| e.origin.clone()).collect();
        activated.sort();
        activated.dedup();
        selection.activated = activated;
        self.fit(&mut selection);
        // piton: InstructionLibrary.assistance
        // A choice of the discovery that brings no text keeps its reason.
        if let Some(found) = &signals.discovery {
            for choice in found.choices() {
                let delivered = selection.selected.iter().any(|s| s.discipline == choice.name || s.name == choice.name) || signals.present.contains(&choice.name);
                if delivered || selection.unconfirmed.contains(&choice.name) || withheld.iter().any(|(n, _)| *n == choice.name) {
                    continue;
                }
                let own = |name: &String| *name == choice.name || self.get(name).is_some_and(|e| discipline_of(e) == choice.name);
                let why = if !self.entries.iter().any(|e| eligible(e) && (e.name == choice.name || discipline_of(e) == choice.name)) {
                    format!("it has no entry for the {}", role.as_str())
                } else if let Some((_, why)) = selection.dropped.iter().find(|(n, _)| own(n)) {
                    why.clone()
                } else {
                    "the work concerns no entry of it".to_string()
                };
                withheld.push((choice.name.clone(), why));
            }
        }
        selection.withheld = withheld;
        selection
    }

    /// The languages that the work names only in statements of what stays as
    /// it is, when other statements name another language. Empty otherwise.
    // piton: InstructionLibrary.selection
    fn kept_languages(&self, signals: &Signals, terms: &Terms) -> BTreeSet<String> {
        use super::intent::Kind;
        let languages: BTreeSet<String> = self.entries.iter().filter(|e| e.level == "discipline").flat_map(|e| &e.languages).map(|l| l.to_lowercase()).filter(|l| terms.requested.contains(l) || crate::readiness::holds(&signals.raw, l)).collect();
        if languages.len() < 2 {
            return BTreeSet::new();
        }
        let statements = super::intent::read(self, &signals.raw, "the work");
        let kept = |language: &String| {
            let named: Vec<Kind> = statements.iter().filter(|s| crate::readiness::holds(&s.text, language)).map(|s| s.kind).collect();
            !named.is_empty() && named.iter().all(|k| matches!(k, Kind::Preserved | Kind::Excluded))
        };
        let (kept, work): (BTreeSet<String>, BTreeSet<String>) = languages.into_iter().partition(kept);
        // Another language that only a comparison names is no work.
        if work.iter().any(|l| terms.requested.contains(l)) { kept } else { BTreeSet::new() }
    }

    /// Fits the guidance as rendered into the budget: the catalogue first,
    /// then full entries become concise, then the entries of the lowest
    /// relevance leave. Mandatory entries stay, and the rest is overflow.
    // piton: InstructionLibrary.budget
    pub fn fit(&self, selection: &mut Selection) {
        let budget = selection.budget;
        let size = |s: &Selection| crate::usage::estimate_tokens(&self.selected_text(s));
        let mut used = size(selection);
        while used > budget && !selection.catalogue.is_empty() {
            selection.catalogue.pop();
            used = size(selection);
        }
        // piton: InstructionLibrary.budget
        // The entries of the lowest importance and rank go first; the
        // position of an entry never decides.
        let worst_first = |selection: &Selection| -> Vec<String> {
            let mut list: Vec<&Selected> = selection.selected.iter().filter(|s| s.priority != Priority::Required).collect();
            list.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.score.cmp(&b.score)).then(b.depth.cmp(&a.depth)).then(b.name.cmp(&a.name)));
            list.into_iter().map(|s| s.name.clone()).collect()
        };
        for name in worst_first(selection) {
            if used <= budget {
                break;
            }
            let Some(index) = selection.selected.iter().position(|s| s.name == name && s.form == Form::Full) else { continue };
            let Some(entry) = self.get(&name) else { continue };
            let concise = crate::usage::estimate_tokens(&self.concise_for(entry, selection.role));
            if concise < selection.selected[index].tokens {
                let selected = &mut selection.selected[index];
                selected.form = Form::Concise;
                selected.tokens = concise;
                used = size(selection);
            }
        }
        // The only entry of a discipline of the task leaves after the others.
        let worst = worst_first(selection);
        let of_task: BTreeSet<String> = selection.disciplines.iter().filter(|d| d.strength == Strength::Task).map(|d| d.name.clone()).collect();
        for (name, others) in worst.iter().map(|n| (n, true)).chain(worst.iter().map(|n| (n, false))) {
            if used <= budget {
                break;
            }
            let Some(index) = selection.selected.iter().position(|s| s.name == *name) else { continue };
            let this = &selection.selected[index];
            if others && of_task.contains(&this.discipline) && selection.selected.iter().filter(|s| s.discipline == this.discipline).count() == 1 {
                continue;
            }
            let removed = selection.selected.remove(index);
            // A prerequisite leaves with the entry that includes it.
            let included = format!("included by {}", removed.name);
            let mut gone = vec![removed];
            while let Some(i) = selection.selected.iter().position(|s| s.reason == included) {
                gone.push(selection.selected.remove(i));
            }
            for removed in gone {
                selection.dropped.push((removed.name.clone(), format!("{}; {} importance, the rendered guidance exceeds the budget", removed.reason, removed.priority.as_str())));
                if !selection.catalogue.contains(&removed.name) {
                    selection.catalogue.insert(0, removed.name);
                }
            }
            used = size(selection);
            // A name in the catalogue costs too; it leaves when it does not fit.
            while used > budget && !selection.catalogue.is_empty() {
                selection.catalogue.pop();
                used = size(selection);
            }
        }
        selection.overflow = used.saturating_sub(budget);
        selection.tokens = used;
        selection.bytes = self.selected_text(selection).len();
    }

    /// The score of an entry for the work, with its reasons, and whether
    /// its concise form is enough at first. No reason means no candidate.
    #[allow(clippy::too_many_arguments)]
    fn score(&self, entry: &Entry, signals: &Signals, terms: &Terms, context: &Terms, weak: &Terms, primary: &Terms, discipline: Option<&Recognized>, statements: &[Terms]) -> (u32, Vec<String>, bool) {
        let mut reasons = Vec::new();
        let mut score = 0u32;
        if self.settings.include.contains(&entry.name) {
            return (100, vec!["the profile includes it".into()], false);
        }
        if entry.level == "reference" {
            return (0, Vec::new(), false);
        }
        if entry.always && !signals.task_only {
            return (90, vec![format!("{} marks it always", entry.origin)], false);
        }
        // piton: InstructionLibrary.intent
        // One word is a match within a discipline of the task, and within
        // any recognized discipline when a primary objective uses it.
        let task_discipline = discipline.is_some_and(|d| d.strength == Strength::Task) || (discipline.is_some() && entry.words.iter().any(|w| !w.contains(' ') && primary.direct(w)));
        // A phrase that a synonym of one word added counts as that word.
        let mut phrases: Vec<&String> = entry.words.iter().filter(|w| w.contains(' ') && terms.hit(w) && (terms.direct(w) || terms.expanded.get(&w.to_lowercase()).is_some_and(|o| o.contains(' ')))).collect();
        let mut words: Vec<&String> = entry.words.iter().filter(|w| terms.hit(w) && !phrases.contains(w)).collect();
        phrases.sort_by_key(|w| !terms.direct(w));
        words.sort_by_key(|w| !terms.direct(w));
        let shown = |list: &[&String], most: usize| list.iter().take(most).map(|w| terms.shown(w)).collect::<Vec<_>>().join(", ");
        // piton: InstructionLibrary.selection
        // A term of the task counts once, also when its synonyms match
        // several words of the entry: "slow" is one term, not five.
        let origins = |list: &[&String]| -> usize {
            let set: BTreeSet<String> = list.iter().map(|w| if terms.direct(w) { stem(w) } else { terms.expanded.get(&w.to_lowercase()).map(|o| stem(o)).unwrap_or_else(|| stem(w)) }).collect();
            set.len()
        };
        let distinct_words = origins(&words);
        if !phrases.is_empty() {
            score += 3 * origins(&phrases) as u32 + 2 * distinct_words as u32;
            reasons.push(format!("phrase {}", shown(&phrases, 2)));
        } else if distinct_words >= 2 || (distinct_words == 1 && task_discipline) {
            score += 2 * distinct_words as u32;
            reasons.push(format!("words {}", shown(&words, 3)));
        }
        // piton: InstructionLibrary.selection
        // One statement shows a situation when it has all its words. The
        // disciplines of engineering itself need no other sign.
        let general = || discipline_of_general(self, entry);
        if discipline.is_some_and(|d| d.strength != Strength::Project) || general() {
            if let Some(found) = entry.situations.iter().find(|s| statements.iter().any(|st| s.split_whitespace().all(|w| st.hit(w)))) {
                score += 4;
                reasons.push(format!("situation {found}"));
            }
        }
        let named: Vec<&String> = entry.technologies().filter(|t| terms.requested.contains(&t.to_lowercase())).collect();
        if !named.is_empty() {
            score += 4;
            reasons.push(format!("the task names {}", join(&named, 3)));
        }
        let tasks: Vec<&String> = entry.tasks.iter().filter(|t| signals.tasks.contains(&t.to_lowercase())).collect();
        if !tasks.is_empty() {
            score += 4;
            reasons.push(format!("task {}", join(&tasks, 3)));
        }
        if entry.models.iter().any(|m| !signals.model.is_empty() && signals.model.contains(&m.to_lowercase())) {
            score += 3;
            reasons.push(format!("model {}", signals.model));
        }
        let applied: Vec<&String> = entry
            .applies
            .iter()
            .filter(|target| {
                signals.declarations.iter().any(|d| *target == d || target.starts_with(&format!("{d}.")) || d.starts_with(&format!("{target}.")) || target.rsplit('.').next() == Some(d.as_str()))
            })
            .collect();
        if !applied.is_empty() {
            score += 5;
            reasons.push(format!("applies to {}", join(&applied, 3)));
        }
        // The earlier work of a follow-up, with less weight than the task.
        if reasons.is_empty() && discipline.is_some() {
            let earlier: Vec<&String> = entry.words.iter().filter(|w| context.hit(w)).collect();
            if earlier.iter().any(|w| w.contains(' ')) || earlier.len() >= 2 {
                score += earlier.len().min(3) as u32;
                reasons.push(format!("the earlier work says {}", join(&earlier, 3)));
            }
        }
        // What the agent says it does next counts only within a discipline
        // that the events or the task recognized.
        if reasons.is_empty() && discipline.is_some_and(|d| d.strength != Strength::Project) {
            let said: Vec<&String> = entry.words.iter().filter(|w| weak.hit(w)).collect();
            if said.iter().any(|w| w.contains(' ')) || said.len() >= 2 {
                score += 1;
                reasons.push(format!("the agent says {}", join(&said, 3)));
            }
        }
        let mut concise_first = false;
        if let Some(d) = discipline {
            // The entry point of a recognized discipline, and its start
            // points.
            let point = entry.level == "selected" && entry.discipline.as_deref() == Some(d.name.as_str());
            let project: Vec<&String> = entry
                .languages
                .iter()
                .filter(|l| signals.languages.contains(&l.to_lowercase()))
                .chain(entry.dependencies.iter().filter(|x| signals.dependencies.contains(&x.to_lowercase())))
                .collect();
            let start = self.get(&d.name).is_some_and(|disc| disc.members.contains(&entry.name));
            if reasons.is_empty() && !d.reason.starts_with(ENTRY_CHOICE) && (point || start || (!project.is_empty() && entry.level == "selected")) {
                let what = if point || !project.is_empty() && entry.level == "selected" { "entry point" } else { "start point" };
                reasons.push(format!("{what} of {} ({})", d.title, d.reason));
                score += if d.strength == Strength::Task { 2 } else { 1 };
                concise_first = !matches!(d.strength, Strength::Task | Strength::Continued) || d.weight < 0.5;
            } else if !reasons.is_empty() && (point || start) {
                score += 1;
            }
        }
        if !reasons.is_empty() {
            let mut described = name_stems(&entry.name);
            described.extend(stems(&entry.summary));
            score += described.iter().filter(|s| terms.stems.contains(*s)).count().min(3) as u32;
        }
        (score, reasons, concise_first)
    }

    /// The disciplines of bundled packages that the task concerns and that
    /// neither the project nor activation provides.
    // piton: GuidancePackages.availability
    pub fn unavailable(&self, signals: &Signals, terms: &Terms) -> Vec<Unavailable> {
        let Ok(collection) = super::catalogue() else { return Vec::new() };
        // piton: InstructionLibrary.assistance
        if let Some(found) = &signals.discovery {
            let package = |name: &str| collection.iter().find(|e| e.level == "discipline" && e.name == name).map(|e| e.origin.clone());
            return found.missing.iter().filter_map(|c| Some(Unavailable { package: package(&c.name)?, discipline: title(&c.name), reason: "the discovery of the task chose it".into() })).collect();
        }
        let all: Vec<&Entry> = collection.iter().filter(|e| e.level == "discipline" && e.for_role(signals.role)).collect();
        // The technologies that the task names, also of packages that the
        // project lacks.
        let terms_all = Terms::new(signals, &all);
        let _ = terms;
        let mut out: Vec<Unavailable> = Vec::new();
        for discipline in all {
            if self.get(&discipline.name).is_some() || self.packages.iter().any(|(n, _, _)| *n == discipline.origin) || out.iter().any(|u| u.package == discipline.origin) {
                continue;
            }
            let named: Vec<&String> = discipline.technologies().filter(|t| terms_all.requested.contains(&t.to_lowercase())).collect();
            let words: Vec<&String> = discipline.words.iter().filter(|w| terms_all.hit(w)).collect();
            let reason = if !named.is_empty() {
                format!("the task names {}", join(&named, 3))
            } else if !words.is_empty() {
                format!("the task says {}", join(&words, 3))
            } else {
                continue;
            };
            out.push(Unavailable { package: discipline.origin.clone(), discipline: title(&discipline.name), reason });
        }
        out
    }
}

/// True for a reason that selection must keep: the profile, the project or
/// a declaration requires the entry.
pub fn mandatory(reason: &str) -> bool {
    ["the profile includes", "applies to"].iter().any(|p| reason.starts_with(p)) || reason.contains("marks it always")
}

/// True for a reason of the work itself, not of context.
pub fn strong(reason: &str) -> bool {
    !(reason.starts_with("language") || reason.starts_with("dependency") || reason.starts_with("start point") || reason.starts_with("entry point"))
}

fn join(items: &[&String], most: usize) -> String {
    items.iter().take(most).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
}

/// The state of an allocation of the budget.
struct Allocation<'a> {
    library: &'a Library,
    signals: &'a Signals,
    budget: u64,
    used: u64,
    taken: BTreeSet<String>,
    /// Entries that a selected entry conflicts with, and that entry.
    blocked: BTreeMap<String, String>,
    selection: Selection,
}

impl Allocation<'_> {
    fn cost(&self, entry: &Entry, form: Form) -> u64 {
        match form {
            Form::Full => entry.tokens_for(self.signals.role),
            Form::Concise => crate::usage::estimate_tokens(&self.library.concise_for(entry, Some(self.signals.role))).min(entry.tokens_for(self.signals.role)),
        }
    }

    fn eligible(&self, entry: &Entry) -> bool {
        let role = self.signals.role;
        entry.for_role(role)
            && self.signals.permits(entry)
            && !self.library.settings.exclude.contains(&entry.name)
            && matches!(entry.level.as_str(), "selected" | "demand" | "reference")
            && !self.signals.present.contains(&entry.name)
    }

    fn drop(&mut self, name: &str, why: String) {
        if !self.taken.contains(name) && !self.selection.dropped.iter().any(|(n, _)| n == name) {
            self.selection.dropped.push((name.to_string(), why));
        }
    }

    /// Adds an entry and its prerequisites, which get its rank. `force`
    /// keeps the entry over the budget in its concise form. The relations
    /// were followed before the allocation.
    // piton: InstructionLibrary.relationships
    fn add(&mut self, entry: &Entry, form: Form, reason: &str, discipline: &str, rank: Rank, force: bool) {
        if self.taken.contains(&entry.name) {
            return;
        }
        if let Some(by) = self.blocked.get(&entry.name).cloned() {
            self.drop(&entry.name, format!("{reason}; it conflicts with {by}, which is selected"));
            return;
        }
        let mut form = form;
        let mut cost = self.cost(entry, form);
        if self.used + cost > self.budget {
            form = Form::Concise;
            cost = self.cost(entry, form);
            if self.used + cost > self.budget && !force {
                self.drop(&entry.name, format!("{reason}; {} importance, over the budget of {} tokens", rank.priority.as_str(), self.budget));
                return;
            }
        }
        // Prerequisites come first, to any depth, once each.
        let mut visiting = BTreeSet::new();
        self.prerequisites(entry, rank, &mut visiting);
        self.push(entry, form, reason.to_string(), discipline, rank);
        for name in &entry.conflicts {
            self.blocked.entry(name.clone()).or_insert_with(|| entry.name.clone());
        }
    }

    /// The includes of an entry, to any depth, with the rank of the entry
    /// that includes them. A cycle stops at an entry that the walk visits.
    fn prerequisites(&mut self, entry: &Entry, rank: Rank, visiting: &mut BTreeSet<String>) {
        if !visiting.insert(entry.name.clone()) {
            return;
        }
        for name in entry.includes.clone() {
            if let Some(included) = self.library.get(&name).filter(|e| self.eligible(e)) {
                if !self.taken.contains(&included.name) && !visiting.contains(&included.name) {
                    self.prerequisites(included, rank, visiting);
                    let key = discipline_of(included);
                    self.push(included, Form::Full, format!("included by {}", entry.name), &key, rank);
                }
            }
        }
    }

    fn push(&mut self, entry: &Entry, form: Form, reason: String, discipline: &str, rank: Rank) {
        if !self.taken.insert(entry.name.clone()) {
            return;
        }
        let tokens = self.cost(entry, form);
        self.used += tokens;
        self.selection.dropped.retain(|(n, _)| *n != entry.name);
        self.selection.selected.push(Selected { name: entry.name.clone(), reason, tokens, discipline: discipline.to_string(), form, priority: rank.priority, score: rank.score, depth: rank.depth });
    }
}

/// The sentences of a text: the parts between a full stop, a question
/// mark, an exclamation mark, a blank line or a list item.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let end = match c {
            '.' | '!' | '?' | ';' => chars.peek().is_none_or(|n| n.is_whitespace()),
            '\n' => chars.peek().is_some_and(|n| *n == '\n' || *n == '-' || *n == '*'),
            _ => false,
        };
        if end {
            if !current.trim().is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.clear();
        } else {
            current.push(c);
        }
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

impl Library {
    /// The stems that few entries use in their summary, brief and words. The
    /// limit is a count, so that unrelated entries never change it.
    fn rare_stems(&self) -> BTreeSet<String> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for entry in self.entries.iter().filter(|e| matches!(e.level.as_str(), "selected" | "demand")) {
            for stem in self.described_stems(entry) {
                *counts.entry(stem).or_default() += 1;
            }
        }
        counts.into_iter().filter(|(_, n)| *n <= RARE).map(|(s, _)| s).collect()
    }

    fn described_stems(&self, entry: &Entry) -> BTreeSet<String> {
        let mut own = stems(&entry.summary);
        if let Some(brief) = &entry.brief {
            own.extend(stems(brief));
        }
        for word in &entry.words {
            own.extend(stems(word));
        }
        own
    }

    /// The rare terms of the work that the summary, the brief or the words
    /// of an entry use. Only the words of the work count, not the synonyms
    /// that they added.
    /// Short words such as "most" are function words more often than
    /// terms of a technique, so a term has five letters at least.
    fn described(&self, entry: &Entry, terms: &Terms, rare: &BTreeSet<String>) -> Vec<String> {
        let own: BTreeSet<&str> = terms.original.split_whitespace().collect();
        self.described_stems(entry).into_iter().filter(|s| s.chars().count() >= 5 && rare.contains(s) && own.contains(s.as_str())).collect()
    }

    /// True when the technologies of an entry, or of its discipline when it
    /// names none, are in the project or the request. A compound name such
    /// as egui-wgpu is compatible when each of its parts is.
    // piton: InstructionLibrary.relationships
    fn compatible(&self, entry: &Entry, signals: &Signals, terms: &Terms, context: &Terms) -> bool {
        let mut techs: Vec<&String> = entry.languages.iter().chain(&entry.dependencies).collect();
        if techs.is_empty() {
            if let Some(discipline) = entry.discipline.as_deref().and_then(|d| self.get(d)) {
                techs = discipline.languages.iter().chain(&discipline.dependencies).collect();
            }
        }
        let known = |t: &str| signals.languages.contains(t) || signals.dependencies.contains(t) || terms.requested.contains(t) || context.requested.contains(t) || terms.stems.contains(t);
        techs.is_empty()
            || techs.iter().any(|t| {
                let t = t.to_lowercase();
                known(&t) || (t.contains('-') && t.split('-').all(|part| part.len() >= 2 && known(part)))
            })
    }

    /// Follows the relations of the candidates for up to three steps. A
    /// reached entry gets the importance of its source and a lower rank;
    /// an entry that several paths reach keeps its best importance.
    // piton: InstructionLibrary.relationships
    #[allow(clippy::too_many_arguments)]
    fn propagate<'a>(&'a self, candidates: &mut Vec<Candidate<'a>>, signals: &Signals, terms: &Terms, context: &Terms, rare: &BTreeSet<String>, eligible: &dyn Fn(&Entry) -> bool) {
        let role = signals.role;
        // Companions apply both ways, and specializes is the reverse of
        // specializations.
        let mut companions: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut specialized: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for entry in &self.entries {
            for name in &entry.companions {
                companions.entry(entry.name.as_str()).or_default().push(name.as_str());
                companions.entry(name.as_str()).or_default().push(entry.name.as_str());
            }
            for name in &entry.specializes {
                specialized.entry(name.as_str()).or_default().push(entry.name.as_str());
            }
        }
        let mut frontier: Vec<usize> = (0..candidates.len()).filter(|i| candidates[*i].priority <= Priority::Task).collect();
        for _ in 0..3 {
            let mut next_frontier = Vec::new();
            for index in frontier {
                let source = candidates[index].clone();
                let mut relations: Vec<(&str, &str)> = source.entry.specializations.iter().map(|n| (n.as_str(), "specialization of")).collect();
                relations.extend(specialized.get(source.entry.name.as_str()).into_iter().flatten().map(|n| (*n, "specialization of")));
                if role != Role::Author {
                    relations.extend(source.entry.verified_by.iter().map(|n| (n.as_str(), "verifies")));
                }
                relations.extend(companions.get(source.entry.name.as_str()).into_iter().flatten().map(|n| (*n, "companion of")));
                for (name, kind) in relations {
                    let Some(next) = self.get(name).filter(|e| eligible(e) && e.level != "reference" && !signals.present.contains(&e.name)) else { continue };
                    if next.name == source.entry.name || !self.compatible(next, signals, terms, context) {
                        continue;
                    }
                    let evident = next.words.iter().any(|w| terms.hit(w) || context.hit(w)) || !self.described(next, terms, rare).is_empty();
                    let follows = match kind {
                        "verifies" => true,
                        "specialization of" => source.priority <= Priority::Objective || evident,
                        _ => evident,
                    };
                    if !follows {
                        continue;
                    }
                    let priority = match (source.priority, kind) {
                        (Priority::Required, _) => Priority::Objective,
                        (Priority::Objective, "companion of") if source.depth > 0 => Priority::Context,
                        (Priority::Objective, _) => Priority::Objective,
                        (_, "companion of") => Priority::Context,
                        (p, _) => p,
                    };
                    let path = source.path.clone().unwrap_or_else(|| source.entry.name.clone());
                    let reason = format!("{kind} {}", source.entry.name);
                    let route = format!("{path} \u{2192} {}", next.name);
                    match candidates.iter().position(|c| c.entry.name == next.name) {
                        Some(i) if priority < candidates[i].priority => {
                            let c = &mut candidates[i];
                            c.priority = priority;
                            c.reasons.insert(0, reason);
                            c.path = Some(route);
                            c.depth = source.depth + 1;
                            c.score = c.score.max(source.score.saturating_sub(2));
                            c.concise_first = false;
                            next_frontier.push(i);
                        }
                        Some(_) => {}
                        None => {
                            candidates.push(Candidate { entry: next, score: source.score.saturating_sub(2), reasons: vec![reason], discipline: discipline_of(next), concise_first: false, priority, depth: source.depth + 1, path: Some(route) });
                            next_frontier.push(candidates.len() - 1);
                        }
                    }
                }
            }
            if next_frontier.is_empty() {
                break;
            }
            frontier = next_frontier;
        }
    }
}
