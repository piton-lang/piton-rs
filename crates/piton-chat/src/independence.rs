//! Whether a failed check can affect a declaration.
//!
//! piton: ImplementationLifecycle.independence
//!
//! The files of the project form a graph of uses. A failed test reaches the
//! files that its test sources use, directly or through others. A claim is
//! independent only when its files share nothing with them. A doubtful use
//! counts as a use, so what the harness does not know keeps a claim open.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use piton_source::index::{is_source, outline_of};

use crate::accounting::Settled;
use crate::checks::{Check, Purpose};
use crate::connection::{is_test, Profiles};
use crate::ledger::short;

/// The facts of one source file.
struct Node {
    /// The names that others can use.
    defines: BTreeSet<String>,
    /// The identifiers of its code, without its own definitions.
    mentions: BTreeSet<String>,
    /// The name that an import uses for the file.
    stem: String,
    /// The tests of the file, with their module path.
    tests: Vec<String>,
}

/// The uses between the source files of a project on its current revision.
pub struct Uses {
    nodes: BTreeMap<String, Node>,
    /// True when the project has more files than the harness reads.
    partial: bool,
}

/// The most source files that the harness compares.
const FILES: usize = 2_000;

/// True for a line that only lists or exports modules.
fn listing(line: &str, path: &str) -> bool {
    let line = line.trim();
    let rust = line.strip_prefix("pub ").or_else(|| line.strip_prefix("pub(crate) ")).unwrap_or(line);
    rust.starts_with("mod ") && line.ends_with(';')
        || line.starts_with("pub use ")
        || line.starts_with("export ") && line.contains(" from ")
        || path.ends_with("__init__.py") && (line.starts_with("from ") || line.starts_with("import "))
}

fn stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    if matches!(stem, "mod" | "index" | "__init__" | "lib" | "main") {
        return path.rsplit('/').nth(1).filter(|d| *d != "src").unwrap_or("").to_string();
    }
    stem.to_string()
}

impl Uses {
    /// Reads the source files. `files` are relative to the root.
    pub fn read(root: &Path, files: &[String]) -> Uses {
        let sources: Vec<&String> = files.iter().filter(|f| is_source(Path::new(f.as_str()))).collect();
        let partial = sources.len() > FILES;
        let nodes = sources
            .into_iter()
            .take(FILES)
            .filter_map(|path| {
                let text = std::fs::read(root.join(path)).ok()?;
                let text = String::from_utf8_lossy(&text);
                let outline = outline_of(path, &text);
                let own = |test: bool| outline.symbols.iter().filter(move |s| s.is_test == test && !matches!(s.kind.as_str(), "file" | "module"));
                let defines: BTreeSet<String> = own(false).map(|s| s.name.clone()).collect();
                let kept: String = text.lines().filter(|l| !l.trim_start().starts_with("//") && !listing(l, path)).collect::<Vec<_>>().join("\n");
                let mentions = kept.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).filter(|w| w.len() >= 2 && !defines.contains(*w)).map(str::to_string).collect();
                let module = path.rsplit_once('.').map(|(p, _)| p).unwrap_or(path).replace('/', "::");
                Some((path.clone(), Node { defines, mentions, stem: stem(path), tests: own(true).map(|s| format!("{module}::{}", s.qualified())).collect() }))
            })
            .collect();
        Uses { nodes, partial }
    }

    /// The files that some files use, directly or through others, with the
    /// files themselves.
    fn reach(&self, from: &BTreeSet<String>) -> BTreeSet<String> {
        let mut out = from.clone();
        let mut queue: Vec<String> = from.iter().cloned().collect();
        while let Some(path) = queue.pop() {
            let Some(node) = self.nodes.get(&path) else { continue };
            for (other, o) in &self.nodes {
                if out.contains(other) {
                    continue;
                }
                let used = !o.stem.is_empty() && node.mentions.contains(&o.stem) || o.defines.iter().any(|d| node.mentions.contains(d));
                if used {
                    out.insert(other.clone());
                    queue.push(other.clone());
                }
            }
        }
        out
    }

    /// The test sources that a failed check ran, or why they are not known.
    fn sources(&self, check: &Check) -> Result<BTreeSet<String>, String> {
        let scope = &check.scope;
        if check.purpose != Purpose::Test {
            return Err(format!("a failed {} can affect the whole project", check.purpose.as_str()));
        }
        if !check.ran {
            return Err("its output does not show that its tests ran, so the failure can be in the build".into());
        }
        if scope.workspace || scope.targets.is_empty() && scope.filters.is_empty() {
            return Err("it runs the tests of the whole project".into());
        }
        if self.partial {
            return Err("the project has too many files to compare".into());
        }
        let inside = |path: &&String| scope.dir.is_empty() || path.starts_with(&format!("{}/", scope.dir));
        let mut out = BTreeSet::new();
        if scope.runner == "cargo" {
            let named: Vec<&str> = scope.targets.iter().filter_map(|t| t.strip_prefix("--test ")).collect();
            if !scope.targets.is_empty() && named.len() != scope.targets.len() {
                return Err("its targets do not name one test source".into());
            }
            for name in &named {
                let ends = [format!("tests/{name}.rs"), format!("tests/{name}/main.rs")];
                let found: Vec<&String> = self.nodes.keys().filter(inside).filter(|p| ends.iter().any(|e| *p == e || p.ends_with(&format!("/{e}")))).collect();
                match found.as_slice() {
                    [one] => out.insert((*one).clone()),
                    _ => return Err(format!("the source of the test {name} is not known")),
                };
            }
            if named.is_empty() {
                // A filter runs each test whose path has it.
                for (path, node) in self.nodes.iter().filter(|(p, _)| inside(p)) {
                    if node.tests.iter().any(|t| scope.filters.iter().any(|f| t.contains(f.as_str()))) {
                        out.insert(path.clone());
                    }
                }
            }
        } else {
            for filter in &scope.filters {
                let path = filter.split("::").next().unwrap_or(filter);
                let path = if scope.dir.is_empty() { path.to_string() } else { format!("{}/{path}", scope.dir) };
                if self.nodes.contains_key(&path) && is_test(&path) {
                    out.insert(path);
                } else if !path.contains(['/', '.']) && scope.filters.len() > 1 {
                    // A selection inside a named file only makes it smaller.
                } else {
                    return Err(format!("`{filter}` names no test source"));
                }
            }
        }
        if out.is_empty() { Err("its test sources are not known".into()) } else { Ok(out) }
    }
}

/// Opens again each claim that a failed check can affect. The reason names
/// the check and what it shares.
// piton: ImplementationLifecycle.independence
pub fn block(settled: &mut Settled, failures: &[&Check], profiles: &Profiles, uses: impl FnOnce() -> Uses) {
    if failures.is_empty() || settled.closed.is_empty() {
        return;
    }
    let uses = uses();
    let reached: Vec<(&Check, Result<BTreeSet<String>, String>)> = failures.iter().map(|c| (*c, uses.sources(c).map(|s| uses.reach(&s)))).collect();
    let blocks = |key: &String| -> Option<String> {
        let files: BTreeSet<String> = settled.rests.get(key).into_iter().flatten().cloned().collect();
        let mine = uses.reach(&files);
        reached.iter().find_map(|(check, inputs)| {
            let why = match inputs {
                Err(why) => why.clone(),
                Ok(inputs) => {
                    if let Some(other) = files.iter().find(|f| !uses.nodes.contains_key(*f)) {
                        format!("what uses {other} is not known")
                    } else if files.is_empty() {
                        "the files of the claim are not known".to_string()
                    } else {
                        let shared: Vec<&String> = inputs.intersection(&mine).collect();
                        if shared.is_empty() {
                            return None;
                        }
                        format!("the failed test and the claim both use {}", shared.iter().take(3).map(|s| s.as_str()).collect::<Vec<_>>().join(", "))
                    }
                }
            };
            Some(format!("blocked by the failed check `{}` ({}): {why}", check.command, check.rid))
        })
    };
    let mut reasons: BTreeMap<String, String> = settled.closed.iter().filter_map(|k| Some((k.clone(), blocks(k)?))).collect();
    // A declaration that refers to one that stays open waits for it.
    let open: BTreeSet<String> = settled.open.iter().map(|(k, _)| k.clone()).chain(reasons.keys().cloned()).collect();
    for key in &settled.closed {
        if !reasons.contains_key(key) {
            if let Some(needed) = profiles.uses(key).into_iter().find(|u| open.contains(u)) {
                reasons.insert(key.clone(), format!("it refers to {}, which stays open while `{}` fails", short(&needed), failures[0].command));
            }
        }
    }
    settled.closed.retain(|k| !reasons.contains_key(k));
    settled.open.extend(reasons);
    settled.open.sort();
}
