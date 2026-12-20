//! The flow of values and control in a Rust project.
//!
//! piton: ImportAnalysis.slices
//!
//! The model parses each Rust file and resolves calls through modules,
//! imports, re-exports, implementations and the types that the source
//! states. Each edge says how sure it is. An export of rust-analyzer can
//! replace these results, see [`crate::scip`].
//!
//! A slice follows values and conditions backward from an outcome, or
//! forward from an input. It is bounded, and it names each boundary that it
//! did not cross. A missing edge is never proof that no relation exists:
//! macros, build flags, callbacks and generated code stay unknown.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tree_sitter::{Node, Parser, Tree};

use crate::scip::Semantic;

/// The most steps of one slice.
const STEPS: usize = 60;
/// The most function boundaries that a slice crosses in one direction.
const DEPTH: usize = 4;

/// How sure the target of a call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    /// The modules and the types of the source, or a semantic index, name it.
    Resolved,
    /// Only one function of the project has the name. Its receiver is unknown.
    ByName,
    /// Several functions fit, such as the implementations of a trait.
    Ambiguous,
    /// The target is outside the project.
    External,
    Unresolved,
}

/// The target of a call.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub certainty: Certainty,
    pub targets: Vec<usize>,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Function {
    pub file: String,
    pub name: String,
    /// The type of its `impl` block or its trait, as a full path.
    pub owner: Option<String>,
    /// The trait that its `impl` block implements.
    pub implements: Option<String>,
    pub module: String,
    pub line: usize,
    pub end_line: usize,
    pub is_test: bool,
    pub public: bool,
    changes_self: bool,
    params: Vec<(String, String)>,
    result: String,
    start: usize,
    end: usize,
}

impl Function {
    /// `Type::name`, or the name.
    pub fn label(&self) -> String {
        match &self.owner {
            Some(owner) => format!("{}::{}", last(owner), self.name),
            None => self.name.clone(),
        }
    }
}

struct File {
    text: String,
    tree: Tree,
}

#[derive(Default)]
struct Module {
    /// The imports: the local name and the path that it stands for.
    uses: Vec<(String, String)>,
    globs: Vec<String>,
}

/// One place of a slice and the reason that it is there.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Step {
    pub file: String,
    pub line: usize,
    pub end_line: usize,
    pub text: String,
    pub why: String,
    pub within: String,
    /// An observable outcome: an error, a result, a write or an event.
    pub outcome: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Slice {
    pub steps: Vec<Step>,
    /// What the slice could not follow.
    pub boundaries: Vec<String>,
    pub truncated: bool,
    /// The method that gave the edges.
    pub method: String,
}

impl Slice {
    pub fn holds(&self, text: &str) -> bool {
        self.steps.iter().any(|s| s.text.contains(text))
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for s in &self.steps {
            let outcome = s.outcome.as_ref().map(|o| format!(" [{o}]")).unwrap_or_default();
            out.push_str(&format!("{}:{} in {}{outcome} ({})\n    {}\n", s.file, s.line, s.within, s.why, s.text));
        }
        if !self.boundaries.is_empty() {
            out.push_str("Not followed (unknown, not absent):\n");
            out.extend(self.boundaries.iter().map(|b| format!("- {b}\n")));
        }
        if self.truncated {
            out.push_str("The slice stopped at its limit. Ask for a place in it to go on.\n");
        }
        out.push_str(&format!("Method: {}\n", self.method));
        out
    }
}

/// An observable outcome in a function.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Behaviour {
    /// error, effect, state or exit.
    pub kind: String,
    pub file: String,
    pub line: usize,
    pub within: String,
    pub text: String,
}

/// A type that the source states, and the module where it stands.
#[derive(Debug, Clone)]
struct Type {
    text: String,
    module: String,
}

/// The names of calls that can have an effect outside the function. They are
/// hints for the survey, and no proof of an effect.
const EFFECTS: &[&str] = &[
    "write", "write_all", "writeln", "create", "create_dir_all", "create_new", "append", "flush", "execute", "commit", "insert", "insert_one", "insert_all", "update", "upsert", "delete", "remove", "remove_file", "rename", "save", "store", "persist", "send",
    "emit", "publish", "notify", "dispatch", "post", "put", "patch", "enqueue", "log", "print", "println", "eprintln", "record", "exec", "run", "spawn", "to_csv", "dump", "set_item", "push_event",
];

pub fn is_effect(name: &str) -> bool {
    EFFECTS.contains(&name)
}

fn last(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

fn one_line(text: &str) -> String {
    crate::search::clip(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Each node below a node, without the nested functions.
fn walk<'t>(node: Node<'t>, visit: &mut dyn FnMut(Node<'t>)) {
    let mut cursor = node.walk();
    let children: Vec<Node<'t>> = node.named_children(&mut cursor).collect();
    for child in children {
        if matches!(child.kind(), "function_item" | "impl_item" | "mod_item") {
            continue;
        }
        visit(child);
        walk(child, visit);
    }
}

fn below<'t>(node: Node<'t>, kinds: &[&str]) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    if kinds.contains(&node.kind()) {
        out.push(node);
    }
    walk(node, &mut |n| {
        if kinds.contains(&n.kind()) {
            out.push(n);
        }
    });
    out
}

/// The Rust files of a project with their functions, types and edges.
pub struct Project {
    pub root: PathBuf,
    files: BTreeMap<String, File>,
    pub functions: Vec<Function>,
    paths: HashMap<String, usize>,
    by_name: HashMap<String, Vec<usize>>,
    /// The fields of each struct by the path of the type.
    types: HashMap<String, Vec<(String, String)>>,
    type_module: HashMap<String, String>,
    traits: HashSet<String>,
    modules: HashMap<String, Module>,
    constants: HashMap<String, (String, usize, String)>,
    crates: BTreeSet<String>,
    semantic: Option<Semantic>,
    calls: std::sync::OnceLock<Vec<Vec<(usize, usize, Edge)>>>,
    callers: std::sync::OnceLock<HashMap<usize, Vec<(usize, usize, usize, Certainty)>>>,
}

impl Project {
    /// Reads the Rust files. The paths are relative to the root.
    pub fn read(root: &Path, files: &[String], semantic: Option<Semantic>) -> Project {
        let mut project = Project {
            root: root.to_path_buf(),
            files: BTreeMap::new(),
            functions: Vec::new(),
            paths: HashMap::new(),
            by_name: HashMap::new(),
            types: HashMap::new(),
            type_module: HashMap::new(),
            traits: HashSet::new(),
            modules: HashMap::new(),
            constants: HashMap::new(),
            crates: BTreeSet::new(),
            semantic,
            calls: Default::default(),
            callers: Default::default(),
        };
        let mut parser = Parser::new();
        let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
        if parser.set_language(&language).is_err() {
            return project;
        }
        let mut parsed = Vec::new();
        for file in files.iter().filter(|f| f.ends_with(".rs")) {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
            let Some(tree) = parser.parse(&text, None) else { continue };
            let module = module_of(root, file);
            project.crates.insert(module.split("::").next().unwrap_or("").to_string());
            parsed.push((file.clone(), module, File { text, tree }));
        }
        // The types and the imports come first, because a block of methods
        // can stand before its type.
        for (_, module, file) in &parsed {
            project.declare(file.tree.root_node(), &file.text, module);
        }
        for (name, module, file) in &parsed {
            project.define(file.tree.root_node(), &file.text, name, module, None, None);
        }
        project.files = parsed.into_iter().map(|(name, _, file)| (name, file)).collect();
        for (index, f) in project.functions.iter().enumerate() {
            project.by_name.entry(f.name.clone()).or_default().push(index);
        }
        project
    }

    pub fn method(&self) -> String {
        match &self.semantic {
            Some(_) => "rust-analyzer index, with modules and stated types for the rest".into(),
            None => "modules, imports and stated types; no compiler index (macros, inferred types and build flags stay unknown)".into(),
        }
    }

    fn declare(&mut self, node: Node<'_>, text: &str, module: &str) {
        let of = |n: Node<'_>| text[n.byte_range()].to_string();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor).collect::<Vec<_>>() {
            let name = child.child_by_field_name("name").map(of);
            match (child.kind(), name) {
                ("mod_item", Some(name)) => {
                    if let Some(body) = child.child_by_field_name("body") {
                        self.declare(body, text, &format!("{module}::{name}"));
                    }
                }
                ("struct_item" | "enum_item" | "union_item" | "type_item", Some(name)) => {
                    let path = format!("{module}::{name}");
                    let fields = below(child, &["field_declaration"]).into_iter().filter_map(|f| Some((of(f.child_by_field_name("name")?), of(f.child_by_field_name("type")?)))).collect();
                    self.type_module.insert(path.clone(), module.to_string());
                    self.types.insert(path, fields);
                }
                ("trait_item", Some(name)) => {
                    let path = format!("{module}::{name}");
                    self.type_module.insert(path.clone(), module.to_string());
                    self.types.insert(path.clone(), Vec::new());
                    self.traits.insert(path);
                }
                ("use_declaration", _) => {
                    if let Some(argument) = child.child_by_field_name("argument") {
                        let entry = self.modules.entry(module.to_string()).or_default();
                        imports(argument, text, "", entry);
                    }
                }
                _ => {}
            }
        }
    }

    fn define(&mut self, node: Node<'_>, text: &str, file: &str, module: &str, owner: Option<String>, implements: Option<String>) {
        let of = |n: Node<'_>| text[n.byte_range()].to_string();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor).collect::<Vec<_>>() {
            let name = child.child_by_field_name("name").map(of);
            let body = child.child_by_field_name("body");
            match child.kind() {
                "mod_item" => {
                    if let (Some(name), Some(body)) = (name, body) {
                        self.define(body, text, file, &format!("{module}::{name}"), None, None);
                    }
                }
                "impl_item" => {
                    let ty = child.child_by_field_name("type").map(of).unwrap_or_default();
                    let owner = self.type_path(&Type { text: ty.clone(), module: module.into() }).unwrap_or_else(|| format!("?::{}", last(&head(&ty))));
                    let implements = child.child_by_field_name("trait").map(of).map(|t| self.type_path(&Type { text: t.clone(), module: module.into() }).unwrap_or(t));
                    if let Some(body) = body {
                        self.define(body, text, file, module, Some(owner), implements);
                    }
                }
                "trait_item" => {
                    if let (Some(name), Some(body)) = (name, body) {
                        self.define(body, text, file, module, Some(format!("{module}::{name}")), None);
                    }
                }
                "const_item" | "static_item" => {
                    if let Some(name) = name {
                        let scope = owner.clone().unwrap_or_else(|| module.to_string());
                        self.constants.insert(format!("{scope}::{name}"), (file.to_string(), child.start_position().row + 1, one_line(&of(child))));
                    }
                }
                "function_item" | "function_signature_item" => {
                    let Some(name) = name else { continue };
                    let mut params = Vec::new();
                    let mut changes_self = false;
                    if let Some(list) = child.child_by_field_name("parameters") {
                        let mut c = list.walk();
                        for p in list.named_children(&mut c) {
                            if p.kind() == "self_parameter" {
                                changes_self = of(p).contains("mut");
                                params.push(("self".to_string(), owner.clone().unwrap_or_default()));
                            } else if let Some(pattern) = p.child_by_field_name("pattern") {
                                params.push((of(pattern).trim_start_matches("mut ").to_string(), p.child_by_field_name("type").map(of).unwrap_or_default()));
                            }
                        }
                    }
                    let scope = owner.clone().unwrap_or_else(|| module.to_string());
                    let index = self.functions.len();
                    self.paths.entry(format!("{scope}::{name}")).or_insert(index);
                    self.functions.push(Function {
                        file: file.to_string(),
                        name,
                        owner: owner.clone(),
                        implements: implements.clone(),
                        module: module.to_string(),
                        line: child.start_position().row + 1,
                        end_line: child.end_position().row + 1,
                        is_test: tested(child, text) || module.split("::").any(|m| m == "tests") || file.starts_with("tests/") || file.contains("/tests/"),
                        public: of(child).starts_with("pub"),
                        changes_self,
                        params,
                        result: child.child_by_field_name("return_type").map(of).unwrap_or_default(),
                        start: child.start_byte(),
                        end: child.end_byte(),
                    });
                }
                _ => {}
            }
        }
    }

    // --- names ------------------------------------------------------------

    /// The full path of a name in a module, if the project declares it.
    fn path(&self, name: &str, module: &str, known: &dyn Fn(&str) -> bool, depth: usize) -> Option<String> {
        if depth == 0 {
            return None;
        }
        let name = name.trim_start_matches("::");
        let (first, rest) = name.split_once("::").map(|(a, b)| (a, Some(b))).unwrap_or((name, None));
        let join = |base: &str| rest.map(|r| format!("{base}::{r}")).unwrap_or_else(|| base.to_string());
        let found = |path: String| -> Option<String> {
            if known(&path) {
                return Some(path);
            }
            // A re-export: the module of the path imports the name.
            let (scope, name) = path.rsplit_once("::")?;
            let target = self.modules.get(scope)?;
            for (alias, to) in &target.uses {
                if alias == name {
                    return self.path(to, scope, known, depth - 1);
                }
            }
            target.globs.iter().find_map(|g| self.path(&format!("{g}::{name}"), scope, known, depth - 1))
        };
        match first {
            "crate" => return found(join(module.split("::").next().unwrap_or(module))),
            "self" => return found(join(module)),
            "super" => {
                let parent = module.rsplit_once("::").map(|(p, _)| p)?;
                return match rest {
                    Some(rest) if rest.starts_with("super") => self.path(rest, parent, known, depth - 1),
                    _ => found(join(parent)),
                };
            }
            _ => {}
        }
        if let Some(own) = found(join(&format!("{module}::{first}"))) {
            return Some(own);
        }
        if let Some(here) = self.modules.get(module) {
            for (alias, to) in &here.uses {
                if alias == first && to != first {
                    if let Some(path) = self.path(&join(to), module, known, depth - 1) {
                        return Some(path);
                    }
                }
            }
            for glob in &here.globs {
                if glob != "super" || first != "super" {
                    if let Some(path) = self.path(&format!("{glob}::{name}"), module, known, depth - 1) {
                        return Some(path);
                    }
                }
            }
        }
        self.crates.contains(first).then(|| found(name.to_string())).flatten()
    }

    fn type_path(&self, ty: &Type) -> Option<String> {
        let name = head(&ty.text);
        if self.types.contains_key(&name) {
            return Some(name);
        }
        self.path(&name, &ty.module, &|p| self.types.contains_key(p), 8)
    }

    fn node_text(&self, f: &Function, node: Node<'_>) -> String {
        self.files[&f.file].text[node.byte_range()].to_string()
    }

    fn node(&self, f: &Function) -> Option<Node<'_>> {
        self.files.get(&f.file)?.tree.root_node().descendant_for_byte_range(f.start, f.end.saturating_sub(1)).map(|mut n| {
            while !n.kind().starts_with("function") {
                match n.parent() {
                    Some(p) => n = p,
                    None => break,
                }
            }
            n
        })
    }

    /// The type of an expression, where the source states it.
    fn type_of(&self, index: usize, node: Node<'_>, depth: usize) -> Option<Type> {
        let f = &self.functions[index];
        if depth == 0 {
            return None;
        }
        let child = |name: &str| node.child_by_field_name(name);
        match node.kind() {
            "self" => f.owner.clone().map(|text| Type { text, module: f.module.clone() }),
            "identifier" => self.type_of_name(index, &self.node_text(f, node), node.start_byte(), depth),
            "reference_expression" | "parenthesized_expression" | "await_expression" | "unary_expression" => self.type_of(index, child("value").or_else(|| node.named_child(node.named_child_count().saturating_sub(1) as _))?, depth - 1),
            "try_expression" => self.type_of(index, node.named_child(0)?, depth - 1).map(element),
            "index_expression" => self.type_of(index, node.named_child(0)?, depth - 1).map(element),
            "struct_expression" => Some(Type { text: self.node_text(f, child("name")?), module: f.module.clone() }),
            "field_expression" => {
                let owner = self.type_path(&self.type_of(index, child("value")?, depth - 1)?)?;
                let name = self.node_text(f, child("field")?);
                let ty = self.types.get(&owner)?.iter().find(|(n, _)| *n == name)?.1.clone();
                Some(Type { text: ty, module: self.type_module.get(&owner)?.clone() })
            }
            "call_expression" => {
                let edge = self.resolve(index, node, depth - 1);
                if let ([target], Certainty::Resolved) = (edge.targets.as_slice(), edge.certainty) {
                    let g = &self.functions[*target];
                    let text = if head(&g.result) == "Self" { g.owner.clone()? } else { g.result.clone() };
                    return Some(Type { text, module: g.module.clone() });
                }
                let function = child("function")?;
                if function.kind() == "field_expression" {
                    let receiver = self.type_of(index, function.child_by_field_name("value")?, depth - 1)?;
                    // Methods of the standard library that keep the value or
                    // give one item of it.
                    return match edge.name.as_str() {
                        "clone" | "as_ref" | "as_mut" | "borrow" | "borrow_mut" | "lock" | "read" | "write" | "iter" | "iter_mut" | "into_iter" | "filter" | "rev" | "to_owned" | "cloned" | "copied" | "values" | "values_mut" | "map_err" | "or_else" | "skip" | "take" => Some(receiver),
                        "unwrap" | "expect" | "unwrap_or_default" | "unwrap_or" | "unwrap_or_else" | "ok_or" | "ok_or_else" | "ok" | "get" | "get_mut" | "first" | "last" | "next" | "pop" | "find" | "remove" | "entry" => Some(element(receiver)),
                        _ => None,
                    };
                }
                None
            }
            _ => None,
        }
    }

    fn type_of_name(&self, index: usize, name: &str, before: usize, depth: usize) -> Option<Type> {
        let f = &self.functions[index];
        let here = |text: String| Type { text, module: f.module.clone() };
        if let Some((node, pattern)) = self.binding(index, name, before) {
            if let Some(ty) = node.child_by_field_name("type") {
                return Some(here(self.node_text(f, ty)));
            }
            let value = node.child_by_field_name("value")?;
            let plain = pattern.kind() == "identifier" || pattern.kind() == "mut_pattern";
            let found = self.type_of(index, value, depth - 1)?;
            return Some(if plain && node.kind() != "for_expression" { found } else { element(found) });
        }
        f.params.iter().find(|(n, _)| n == name).map(|(_, t)| here(t.clone())).filter(|t| !t.text.is_empty())
    }

    /// The statement that binds a name last before a place, and its pattern.
    fn binding(&self, index: usize, name: &str, before: usize) -> Option<(Node<'_>, Node<'_>)> {
        let f = &self.functions[index];
        let body = self.node(f)?.child_by_field_name("body")?;
        let mut best: Option<(Node<'_>, Node<'_>)> = None;
        for node in below(body, &["let_declaration", "let_condition", "for_expression", "match_arm", "closure_expression"]) {
            if node.start_byte() >= before {
                continue;
            }
            // A name of a block ends with its block.
            let scope = match node.kind() {
                "let_declaration" => node.parent(),
                "let_condition" => ancestor(node, &["if_expression", "while_expression", "match_arm"]),
                _ => Some(node),
            };
            if scope.is_some_and(|s| s.end_byte() < before) {
                continue;
            }
            let Some(pattern) = node.child_by_field_name(if node.kind() == "closure_expression" { "parameters" } else { "pattern" }) else { continue };
            // The value of a statement does not see its own name.
            if node.kind() == "let_declaration" && node.end_byte() > before {
                continue;
            }
            if below(pattern, &["identifier", "shorthand_field_identifier"]).iter().any(|n| self.node_text(f, *n) == name) && best.is_none_or(|(b, _)| node.start_byte() >= b.start_byte()) {
                best = Some((node, pattern));
            }
        }
        best
    }

    // --- calls ------------------------------------------------------------

    /// The target of a call expression in a function.
    fn resolve(&self, index: usize, call: Node<'_>, depth: usize) -> Edge {
        let f = &self.functions[index];
        let Some(mut function) = call.child_by_field_name("function") else { return Edge { certainty: Certainty::Unresolved, targets: Vec::new(), name: String::new() } };
        if function.kind() == "generic_function" {
            function = function.child_by_field_name("function").unwrap_or(function);
        }
        let (name_node, receiver) = match function.kind() {
            "field_expression" => (function.child_by_field_name("field"), function.child_by_field_name("value")),
            "scoped_identifier" => (function.child_by_field_name("name"), None),
            _ => (Some(function), None),
        };
        let name = name_node.map(|n| self.node_text(f, n)).unwrap_or_default();
        let edge = |certainty, targets| Edge { certainty, targets, name: name.clone() };
        if let (Some(semantic), Some(n)) = (&self.semantic, name_node) {
            let at = n.start_position();
            match semantic.target(&f.file, at.row, at.column) {
                Some(Some((file, line))) => {
                    if let Some(i) = self.functions.iter().position(|g| g.file == file && g.line <= line + 1 && line + 1 <= g.end_line && g.name == name) {
                        let targets = self.dispatched(i);
                        return edge(if targets.len() > 1 { Certainty::Ambiguous } else { Certainty::Resolved }, targets);
                    }
                }
                Some(None) => return edge(Certainty::External, Vec::new()),
                None => {}
            }
        }
        if let Some(receiver) = receiver {
            if let Some(ty) = self.type_of(index, receiver, depth.min(6)) {
                if let Some(owner) = self.type_path(&ty) {
                    if let Some(i) = self.paths.get(&format!("{owner}::{name}")) {
                        let targets = self.dispatched(*i);
                        return edge(if targets.len() > 1 { Certainty::Ambiguous } else { Certainty::Resolved }, targets);
                    }
                } else if !generic(&ty.text) && !self.by_name.contains_key(&name) {
                    return edge(Certainty::External, Vec::new());
                }
            }
            let methods: Vec<usize> = self.by_name.get(&name).into_iter().flatten().copied().filter(|i| self.functions[*i].params.first().is_some_and(|(n, _)| n == "self") && !self.functions[*i].is_test).collect();
            return match methods.len() {
                0 => edge(Certainty::External, Vec::new()),
                1 => edge(Certainty::ByName, methods),
                _ => edge(Certainty::Ambiguous, methods),
            };
        }
        let mut path = self.node_text(f, function);
        if let (Some(rest), Some(owner)) = (path.strip_prefix("Self::"), &f.owner) {
            path = format!("{owner}::{rest}");
        }
        if let Some(i) = self.paths.get(&path) {
            return edge(Certainty::Resolved, vec![*i]);
        }
        let whole = self.path(&path, &f.module, &|p| self.paths.contains_key(p), 8).or_else(|| {
            let (ty, method) = path.rsplit_once("::")?;
            let owner = self.type_path(&Type { text: ty.to_string(), module: f.module.clone() })?;
            Some(format!("{owner}::{method}"))
        });
        if let Some(i) = whole.and_then(|p| self.paths.get(&p)) {
            return edge(Certainty::Resolved, vec![*i]);
        }
        if name.chars().next().is_some_and(char::is_uppercase) {
            // A constructor of a tuple struct or a variant.
            return edge(Certainty::External, Vec::new());
        }
        if let Some((first, _)) = path.split_once("::") {
            // A path through an import of another crate, or a type that the
            // project does not declare, leads outside.
            let outside = |to: &str| !matches!(to.split("::").next(), Some("crate" | "self" | "super")) && !self.crates.contains(to.split("::").next().unwrap_or(""));
            let import = self.modules.get(&f.module).and_then(|m| m.uses.iter().find(|(alias, _)| alias == first));
            if import.is_some_and(|(_, to)| outside(to)) || matches!(first, "std" | "core" | "alloc") || first.starts_with(char::is_uppercase) && !self.types.keys().any(|t| last(t) == first) {
                return edge(Certainty::External, Vec::new());
            }
        }
        // A local value that holds a function.
        if function.kind() == "identifier" && (self.binding(index, &name, call.start_byte()).is_some() || f.params.iter().any(|(n, _)| *n == name)) {
            return edge(Certainty::Unresolved, Vec::new());
        }
        match self.by_name.get(&name).map(Vec::len) {
            None => edge(Certainty::External, Vec::new()),
            _ => edge(Certainty::Unresolved, Vec::new()),
        }
    }

    /// The implementations that a call of a trait method can reach.
    fn dispatched(&self, index: usize) -> Vec<usize> {
        let f = &self.functions[index];
        let Some(owner) = f.owner.as_ref().filter(|o| self.traits.contains(*o)) else { return vec![index] };
        let found: Vec<usize> = (0..self.functions.len()).filter(|i| self.functions[*i].implements.as_ref() == Some(owner) && self.functions[*i].name == f.name).collect();
        if found.is_empty() {
            vec![index]
        } else {
            found
        }
    }

    /// The calls of a function: the line, the target and the first argument.
    pub fn calls(&self, index: usize) -> Vec<(usize, Edge)> {
        let Some(node) = self.node(&self.functions[index]) else { return Vec::new() };
        below(node, &["call_expression"]).into_iter().map(|c| (c.start_position().row + 1, self.resolve(index, c, 6))).collect()
    }

    /// The calls of all functions: the bytes of each call and its target. One
    /// pass on all processors answers each later question.
    fn all_calls(&self) -> &[Vec<(usize, usize, Edge)>] {
        self.calls.get_or_init(|| {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let workers = std::thread::available_parallelism().map_or(1, usize::from).min(self.functions.len().max(1));
            let mut out: Vec<Vec<(usize, usize, Edge)>> = self.functions.iter().map(|_| Vec::new()).collect();
            let work = || {
                let mut done = Vec::new();
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(f) = self.functions.get(i) else { break };
                    let Some(node) = self.node(f) else { continue };
                    done.push((i, below(node, &["call_expression"]).into_iter().map(|c| (c.start_byte(), c.end_byte(), self.resolve(i, c, 6))).collect()));
                }
                done
            };
            std::thread::scope(|scope| {
                let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
                for thread in threads {
                    match thread.join() {
                        Ok(done) => done.into_iter().for_each(|(i, calls)| out[i] = calls),
                        Err(panic) => std::panic::resume_unwind(panic),
                    }
                }
            });
            out
        })
    }

    /// The call sites of a function: the caller, the bytes of the call and
    /// the certainty.
    pub fn callers(&self, index: usize) -> &[(usize, usize, usize, Certainty)] {
        let all = self.callers.get_or_init(|| {
            let mut out: HashMap<usize, Vec<(usize, usize, usize, Certainty)>> = HashMap::new();
            for (i, calls) in self.all_calls().iter().enumerate() {
                for (start, end, edge) in calls {
                    for target in &edge.targets {
                        out.entry(*target).or_default().push((i, *start, *end, edge.certainty));
                    }
                }
            }
            out
        });
        all.get(&index).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn function_at(&self, file: &str, line: usize) -> Option<usize> {
        (0..self.functions.len()).filter(|i| self.functions[*i].file == file && self.functions[*i].line <= line && line <= self.functions[*i].end_line).min_by_key(|i| self.functions[*i].end_line - self.functions[*i].line)
    }

    /// The functions with a name, `Type::name` or a path.
    pub fn find(&self, name: &str) -> Vec<usize> {
        let method = last(name);
        let owner = name.rsplit_once("::").map(|(o, _)| last(o));
        self.by_name.get(method).into_iter().flatten().copied().filter(|i| owner.is_none_or(|o| self.functions[*i].owner.as_deref().map(last) == Some(o) || last(&self.functions[*i].module) == o)).collect()
    }

    /// How many call sites each certainty has, without the tests.
    pub fn edges(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for i in (0..self.functions.len()).filter(|i| !self.functions[*i].is_test) {
            for (.., edge) in &self.all_calls()[i] {
                let name = serde_json::to_value(edge.certainty).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                *out.entry(name).or_default() += 1;
            }
        }
        out
    }

    /// The outcomes of a node: what an observer can see of it.
    fn outcome(&self, f: &Function, node: Node<'_>) -> Option<&'static str> {
        let text = || self.node_text(f, node);
        match node.kind() {
            "return_expression" => Some(if text().contains("Err(") { "error" } else { "result" }),
            "call_expression" => {
                let function = node.child_by_field_name("function")?;
                let name = self.node_text(f, function.child_by_field_name("field").or_else(|| function.child_by_field_name("name")).unwrap_or(function));
                if name == "Err" {
                    Some("error")
                } else {
                    is_effect(&name).then_some("effect")
                }
            }
            "macro_invocation" => {
                let name = self.node_text(f, node.child_by_field_name("macro")?);
                match last(&name) {
                    "panic" | "unreachable" | "bail" | "ensure" | "todo" => Some("error"),
                    name if is_effect(name) => Some("effect"),
                    _ => None,
                }
            }
            "assignment_expression" | "compound_assignment_expr" => (node.child_by_field_name("left")?.kind() == "field_expression").then_some("state"),
            _ => None,
        }
    }

    /// The observable outcomes of each function that is no test.
    pub fn behaviours(&self) -> Vec<Behaviour> {
        let mut out: Vec<Behaviour> = Vec::new();
        for f in self.functions.iter().filter(|f| !f.is_test) {
            let Some(node) = self.node(f) else { continue };
            for n in below(node, &["call_expression", "macro_invocation", "assignment_expression", "compound_assignment_expr"]) {
                let Some(kind) = self.outcome(f, n) else { continue };
                let line = n.start_position().row + 1;
                if out.last().is_some_and(|b| b.file == f.file && b.line == line) {
                    continue;
                }
                out.push(Behaviour { kind: kind.into(), file: f.file.clone(), line, within: f.label(), text: one_line(&self.node_text(f, n)) });
            }
        }
        out
    }

    // --- slices -------------------------------------------------------------

    fn slicer(&self) -> Slicer<'_> {
        Slicer { project: self, steps: Vec::new(), seen: HashSet::new(), boundaries: BTreeSet::new(), truncated: false, queue: VecDeque::new() }
    }

    /// What controls the statement at a line, and where its values come from.
    pub fn backward(&self, file: &str, line: usize) -> Result<Slice, String> {
        let index = self.function_at(file, line).ok_or_else(|| format!("{file}:{line} is in no Rust function"))?;
        let node = self.statement(index, line).ok_or_else(|| format!("{file}:{line} has no statement"))?;
        let mut s = self.slicer();
        s.step(index, node, "the outcome");
        s.queue.push_back(Work::Uses(index, node, DEPTH, false));
        s.queue.push_back(Work::Controls(index, node, DEPTH, false));
        s.queue.push_back(Work::Entry(index, DEPTH));
        Ok(s.finish())
    }

    /// What a line affects: the values that it binds, the parameters of a
    /// function at its first line, or a field or a constant that it declares.
    pub fn forward(&self, file: &str, line: usize) -> Result<Slice, String> {
        let mut s = self.slicer();
        let Some(index) = self.function_at(file, line) else {
            let name = self.files.get(file).and_then(|f| f.text.lines().nth(line.saturating_sub(1))).map(|l| l.to_string()).ok_or_else(|| format!("{file}:{line} does not exist"))?;
            let word = declared(&name).ok_or_else(|| format!("{file}:{line} declares no field, variant or constant, and is in no function"))?;
            s.queue.push_back(Work::Readers(word, None, DEPTH));
            return Ok(s.finish());
        };
        let f = &self.functions[index];
        if f.line == line {
            let node = self.node(f).ok_or("the function has no source")?;
            s.step_text(index, node, "the input", Some(node.child_by_field_name("body").map(|b| b.start_byte()).unwrap_or(node.end_byte())));
            for (name, _) in f.params.iter().filter(|(n, _)| n != "self") {
                s.queue.push_back(Work::Spread(index, name.clone(), f.start, DEPTH));
            }
        } else {
            let node = self.statement(index, line).ok_or_else(|| format!("{file}:{line} has no statement"))?;
            s.step(index, node, "the start");
            s.queue.push_back(Work::Effects(index, node, DEPTH));
        }
        Ok(s.finish())
    }

    /// The statement or the expression that starts at a line.
    fn statement(&self, index: usize, line: usize) -> Option<Node<'_>> {
        let body = self.node(&self.functions[index])?.child_by_field_name("body")?;
        let mut best: Option<Node<'_>> = None;
        walk(body, &mut |n| {
            if n.start_position().row + 1 == line && n.kind() != "block" && best.is_none_or(|b| n.byte_range().len() > b.byte_range().len()) {
                best = Some(n);
            }
        });
        best.or_else(|| {
            // The line is inside of a statement of several lines.
            let mut inner: Option<Node<'_>> = None;
            walk(body, &mut |n| {
                if n.start_position().row < line && line <= n.end_position().row + 1 && inner.is_none_or(|b| n.byte_range().len() < b.byte_range().len()) {
                    inner = Some(n);
                }
            });
            inner
        })
    }
}

fn ancestor<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut at = node.parent();
    while let Some(n) = at {
        if kinds.contains(&n.kind()) {
            return Some(n);
        }
        at = n.parent();
    }
    None
}

/// The name that a line of a declaration gives.
fn declared(line: &str) -> Option<String> {
    let line = line.trim().trim_start_matches("pub ").trim_start_matches("const ").trim_start_matches("static ");
    let name: String = line.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (name.len() > 1 && line[name.len()..].trim_start().starts_with([':', ',', '(', '{', '='])).then_some(name)
}

/// One item of a type that holds or wraps others: the last generic argument,
/// and for a result the first one.
fn element(ty: Type) -> Type {
    let text = plain(&ty.text);
    let Some((outer, inner)) = text.split_once('<') else { return ty };
    let inner = inner.trim_end().trim_end_matches('>');
    let mut parts = vec![String::new()];
    let mut depth = 0;
    for c in inner.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(p) = parts.last_mut() {
            p.push(c);
        }
    }
    let part = if last(outer) == "Result" { parts.first() } else { parts.iter().rfind(|p| !p.trim().is_empty()) };
    Type { text: part.map(|p| p.trim().to_string()).unwrap_or_default(), module: ty.module }
}

/// A type without references, lifetimes and markers.
fn plain(text: &str) -> String {
    let mut text = text.trim();
    loop {
        let before = text;
        for prefix in ["->", "&", "mut ", "dyn ", "impl "] {
            text = text.strip_prefix(prefix).unwrap_or(text).trim_start();
        }
        if let Some(rest) = text.strip_prefix('\'') {
            text = rest.split_once(' ').map(|(_, r)| r).unwrap_or(rest);
        }
        if text == before {
            return text.to_string();
        }
    }
}

/// The named type of a type, through the usual owners of one value.
fn head(text: &str) -> String {
    let text = plain(text);
    let (outer, rest) = match text.split_once('<') {
        Some((outer, rest)) => (outer.trim().to_string(), Some(rest)),
        None => (text.split([' ', '+']).next().unwrap_or("").to_string(), None),
    };
    if let Some(rest) = rest.filter(|_| matches!(last(&outer), "Box" | "Arc" | "Rc" | "RefCell" | "Mutex" | "RwLock" | "Cell" | "Cow" | "MutexGuard")) {
        return head(rest.trim_end().trim_end_matches('>'));
    }
    outer
}

fn generic(text: &str) -> bool {
    let name = head(text);
    name.is_empty() || (name.len() == 1 && name.chars().all(char::is_uppercase)) || name == "Self"
}

fn tested(node: Node<'_>, text: &str) -> bool {
    let mut before = node.prev_sibling();
    while let Some(n) = before.filter(|n| matches!(n.kind(), "attribute_item" | "line_comment")) {
        if n.kind() == "attribute_item" && text[n.byte_range()].contains("test") {
            return true;
        }
        before = n.prev_sibling();
    }
    false
}

fn imports(node: Node<'_>, text: &str, base: &str, out: &mut Module) {
    let of = |n: Node<'_>| text[n.byte_range()].to_string();
    let join = |rest: &str| if base.is_empty() { rest.to_string() } else { format!("{base}::{rest}") };
    match node.kind() {
        "use_as_clause" => {
            if let (Some(path), Some(alias)) = (node.child_by_field_name("path"), node.child_by_field_name("alias")) {
                out.uses.push((of(alias), join(&of(path))));
            }
        }
        "use_wildcard" => out.globs.push(join(of(node).trim_end_matches("*").trim_end_matches("::"))),
        "scoped_use_list" => {
            let path = node.child_by_field_name("path").map(of).unwrap_or_default();
            if let Some(list) = node.child_by_field_name("list") {
                imports(list, text, &join(&path), out);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                imports(child, text, base, out);
            }
        }
        "self" => out.uses.push((last(base).to_string(), base.to_string())),
        _ => {
            let path = join(&of(node));
            out.uses.push((last(&path).to_string(), path.clone()));
        }
    }
}

/// The module path of a file: the crate name, then the folders of its
/// source root.
fn module_of(root: &Path, file: &str) -> String {
    let path = Path::new(file);
    let manifest = path.ancestors().skip(1).find(|d| root.join(d).join("Cargo.toml").is_file()).unwrap_or(Path::new(""));
    let text = std::fs::read_to_string(root.join(manifest).join("Cargo.toml")).unwrap_or_default();
    let package = text.split("[package]").nth(1).unwrap_or("").lines().find_map(|l| l.trim().strip_prefix("name").and_then(|r| r.trim_start().strip_prefix('=')).map(|v| v.trim().trim_matches('"').replace('-', "_")));
    let name = package.unwrap_or_else(|| "crate_root".into());
    let rest = path.strip_prefix(manifest).unwrap_or(path).with_extension("");
    let parts: Vec<String> = rest.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    match parts.as_slice() {
        ["src", "bin", bin, more @ ..] => [&[*bin][..], more].concat().into_iter().filter(|p| *p != "main" && *p != "mod").collect::<Vec<_>>().join("::"),
        // A library and a program of one package share the source folder.
        ["src", "lib"] => name,
        ["src", "main"] if root.join(manifest).join("src/lib.rs").is_file() => format!("{name}_main"),
        ["src", "main"] => name,
        ["src", inner @ ..] => std::iter::once(name.as_str()).chain(inner.iter().copied().filter(|p| *p != "mod")).collect::<Vec<_>>().join("::"),
        other => other.iter().copied().filter(|p| *p != "mod").collect::<Vec<_>>().join("::"),
    }
}

/// One open question of a slice. The queue answers the near ones first, so
/// a limit cuts the far ones.
enum Work<'p> {
    Uses(usize, Node<'p>, usize, bool),
    ComesFrom(usize, String, usize, usize, bool),
    Results(usize, usize, Certainty),
    Controls(usize, Node<'p>, usize, bool),
    Entry(usize, usize),
    Writers(usize, Node<'p>, usize),
    Effects(usize, Node<'p>, usize),
    Outcomes(usize, usize),
    Readers(String, Option<String>, usize),
    Spread(usize, String, usize, usize),
    GivesBack(usize, Node<'p>, usize),
}

struct Slicer<'p> {
    project: &'p Project,
    steps: Vec<Step>,
    seen: HashSet<String>,
    boundaries: BTreeSet<String>,
    truncated: bool,
    queue: VecDeque<Work<'p>>,
}

impl<'p> Slicer<'p> {
    /// Answers the open questions. `inside` marks a function that the slice
    /// entered from a call: its arguments come from that call only.
    fn work(&mut self) {
        while let Some(work) = self.queue.pop_front() {
            if self.steps.len() >= STEPS {
                self.truncated = true;
                return;
            }
            match work {
                Work::Uses(i, node, depth, inside) => self.uses_now(i, node, depth, inside),
                Work::ComesFrom(i, name, before, depth, inside) => self.comes_from_now(i, &name, before, depth, inside),
                Work::Results(i, depth, certainty) => self.results_now(i, depth, certainty),
                Work::Controls(i, node, depth, inside) => self.controls_now(i, node, depth, inside),
                Work::Entry(i, depth) => self.entry_now(i, depth),
                Work::Writers(i, node, depth) => self.writers_now(i, node, depth),
                Work::Effects(i, node, depth) => self.effects_now(i, node, depth),
                Work::Outcomes(i, depth) => self.outcomes_now(i, depth),
                Work::Readers(name, owner, depth) => self.readers_now(&name, owner.as_deref(), depth),
                Work::Spread(i, name, after, depth) => self.spread_now(i, &name, after, depth),
                Work::GivesBack(i, node, depth) => self.gives_back_now(i, node, depth),
            }
        }
    }

    fn finish(mut self) -> Slice {
        self.work();
        Slice { steps: self.steps, boundaries: self.boundaries.into_iter().take(20).collect(), truncated: self.truncated, method: self.project.method() }
    }

    fn step(&mut self, index: usize, node: Node<'p>, why: &str) -> bool {
        self.step_text(index, node, why, None)
    }

    fn step_text(&mut self, index: usize, node: Node<'p>, why: &str, end: Option<usize>) -> bool {
        let f = &self.project.functions[index];
        let line = node.start_position().row + 1;
        if !self.seen.insert(format!("{}:{line}:{}", f.file, node.end_byte())) {
            return false;
        }
        if self.steps.len() >= STEPS {
            self.truncated = true;
            return false;
        }
        let text = &self.project.files[&f.file].text[node.start_byte()..end.unwrap_or(node.end_byte())];
        let outcome = below(node, &["return_expression", "call_expression", "macro_invocation", "assignment_expression", "compound_assignment_expr"]).into_iter().find_map(|n| self.project.outcome(f, n));
        self.steps.push(Step { file: f.file.clone(), line, end_line: node.end_position().row + 1, text: one_line(text), why: why.into(), within: f.label(), outcome: outcome.map(str::to_string) });
        true
    }

    fn unknown(&mut self, index: usize, node: Node<'p>, edge: &Edge) {
        let f = &self.project.functions[index];
        let names: Vec<String> = edge.targets.iter().take(4).map(|t| format!("{} in {}", self.project.functions[*t].label(), self.project.functions[*t].file)).collect();
        let what = match edge.certainty {
            Certainty::ByName => "one function has this name, and the type of the receiver is unknown".to_string(),
            Certainty::Ambiguous => format!("several targets: {}", names.join(", ")),
            Certainty::Unresolved => "the target is unknown".to_string(),
            _ => return,
        };
        self.boundaries.insert(format!("{}:{} `{}`: {what}", f.file, node.start_position().row + 1, edge.name));
    }

    /// The calls and the names of an expression: where its values come from.
    fn uses_now(&mut self, index: usize, node: Node<'p>, depth: usize, inside: bool) {
        if depth == 0 {
            self.truncated = true;
            return;
        }
        let f = &self.project.functions[index];
        for call in below(node, &["call_expression"]) {
            let edge = self.project.resolve(index, call, 6);
            self.unknown(index, call, &edge);
            for target in edge.targets.iter().take(4) {
                self.queue.push_back(Work::Results(*target, depth - 1, edge.certainty));
            }
        }
        for field in below(node, &["field_expression"]) {
            if field.parent().is_some_and(|p| p.kind() == "call_expression" && p.child_by_field_name("function") == Some(field)) {
                continue;
            }
            self.queue.push_back(Work::Writers(index, field, depth));
        }
        for name in below(node, &["identifier"]) {
            let text = self.project.node_text(f, name);
            let called = name.parent().is_some_and(|p| p.kind() == "call_expression" && p.child_by_field_name("function") == Some(name));
            if !called {
                self.queue.push_back(Work::ComesFrom(index, text.clone(), name.start_byte().min(node.start_byte()), depth, inside));
            }
        }
    }

    /// The statements that give a name its value before a place.
    fn comes_from_now(&mut self, index: usize, name: &str, before: usize, depth: usize, inside: bool) {
        if !self.seen.insert(format!("{index} {name} {before}")) {
            return;
        }
        let f = &self.project.functions[index];
        if name.len() > 1 && name.chars().all(|c| c.is_uppercase() || c.is_numeric() || c == '_') {
            self.constant(index, name);
            return;
        }
        let Some(body) = self.project.node(f).and_then(|n| n.child_by_field_name("body")) else { return };
        // Assignments and changes through a method or a reference.
        for node in below(body, &["assignment_expression", "compound_assignment_expr", "call_expression"]) {
            if node.start_byte() >= before {
                continue;
            }
            let changes = match node.kind() {
                "call_expression" => {
                    let receiver = node.child_by_field_name("function").filter(|n| n.kind() == "field_expression").and_then(|n| n.child_by_field_name("value")).is_some_and(|n| self.project.node_text(f, n) == name);
                    let edge = || self.project.resolve(index, node, 6);
                    let by_method = receiver && edge().targets.iter().any(|t| self.project.functions[*t].changes_self);
                    let by_reference = below(node, &["reference_expression"]).iter().any(|r| self.project.node_text(f, *r).trim_start_matches('&').trim().strip_prefix("mut ").is_some_and(|v| v.trim() == name));
                    by_method || by_reference
                }
                _ => node.child_by_field_name("left").is_some_and(|l| below(l, &["identifier"]).first().is_some_and(|n| self.project.node_text(f, *n) == name)),
            };
            if changes && self.step(index, node, &format!("changes `{name}`")) {
                self.queue.push_back(Work::Uses(index, node, depth - 1, inside));
                self.queue.push_back(Work::Controls(index, node, depth - 1, inside));
            }
        }
        if let Some((node, _)) = self.project.binding(index, name, before) {
            let value = node.child_by_field_name("value");
            let shown = if node.kind() == "let_declaration" { node } else { value.unwrap_or(node) };
            if node.kind() != "closure_expression" && node.kind() != "match_arm" && self.step(index, shown, &format!("gives `{name}`")) {
                if let Some(value) = value {
                    self.queue.push_back(Work::Uses(index, value, depth, inside));
                }
            } else if node.kind() == "match_arm" {
                if let Some(value) = ancestor(node, &["match_expression"]).and_then(|m| m.child_by_field_name("value")) {
                    if self.step(index, value, &format!("gives `{name}` by a pattern")) {
                        self.queue.push_back(Work::Uses(index, value, depth, inside));
                    }
                }
            }
            return;
        }
        // A parameter: the arguments of the callers.
        if let Some(position) = f.params.iter().position(|(n, _)| n == name) {
            if name == "self" || inside || depth < 2 {
                return;
            }
            let method = f.params.first().is_some_and(|(n, _)| n == "self");
            for (caller, start, end, certainty) in self.project.callers(index).iter().take(8).copied().collect::<Vec<_>>() {
                if self.project.functions[caller].is_test {
                    continue;
                }
                let Some(call) = self.call(caller, start, end) else { continue };
                let by_path = call.child_by_field_name("function").is_some_and(|n| n.kind() != "field_expression");
                let position = if method && !by_path { position - 1 } else { position };
                let argument = call.child_by_field_name("arguments").and_then(|a| a.named_child(position as _));
                if self.step(caller, call, &format!("passes `{name}`{}", sure(certainty))) {
                    if let Some(argument) = argument {
                        self.queue.push_back(Work::Uses(caller, argument, depth - 1, false));
                    }
                }
            }
        }
    }

    fn call(&self, index: usize, start: usize, end: usize) -> Option<Node<'p>> {
        let file = self.project.files.get(&self.project.functions[index].file)?;
        let mut node = file.tree.root_node().descendant_for_byte_range(start, end.saturating_sub(1))?;
        while node.kind() != "call_expression" || node.start_byte() != start || node.end_byte() != end {
            node = node.parent()?;
        }
        Some(node)
    }

    fn constant(&mut self, index: usize, name: &str) {
        let f = &self.project.functions[index];
        let known = |p: &str| self.project.constants.contains_key(p);
        let own = f.owner.as_ref().map(|o| format!("{o}::{name}")).filter(|p| known(p));
        let found = own.or_else(|| self.project.path(name, &f.module, &known, 8));
        if let Some((file, line, text)) = found.and_then(|p| self.project.constants.get(&p)).cloned() {
            if self.seen.insert(format!("{file}:{line}:constant")) {
                self.steps.push(Step { file, line, end_line: line, text, why: format!("the value of `{name}`"), within: "constant".into(), outcome: None });
            }
        }
    }

    /// The results of a called function, and what controls each.
    fn results_now(&mut self, index: usize, depth: usize, certainty: Certainty) {
        if depth == 0 || !self.seen.insert(format!("results {index}")) {
            return;
        }
        let Some(body) = self.project.node(&self.project.functions[index]).and_then(|n| n.child_by_field_name("body")) else { return };
        let mut ends = below(body, &["return_expression"]);
        if let Some(tail) = body.named_child((body.named_child_count() as usize).saturating_sub(1) as _).filter(|n| n.kind() != "let_declaration" && !n.kind().ends_with("comment")) {
            ends.push(tail);
        }
        for end in ends {
            if self.step(index, end, &format!("a result of the called `{}`{}", self.project.functions[index].name, sure(certainty))) {
                self.queue.push_back(Work::Uses(index, end, depth, true));
                self.queue.push_back(Work::Controls(index, end, depth, true));
            }
        }
    }

    /// The conditions that must hold for a place to run: the branches around
    /// it and the earlier exits before it.
    fn controls_now(&mut self, index: usize, node: Node<'p>, depth: usize, inside: bool) {
        if depth == 0 {
            return;
        }
        let mut inner = node;
        while let Some(outer) = inner.parent() {
            match outer.kind() {
                "if_expression" | "while_expression" => {
                    if let Some(condition) = outer.child_by_field_name("condition").filter(|c| *c != inner) {
                        let holds = if outer.child_by_field_name("alternative").is_some_and(|a| a == inner) { "must not hold" } else { "must hold" };
                        if self.step(index, condition, holds) {
                            self.queue.push_back(Work::Uses(index, condition, depth, inside));
                        }
                    }
                }
                "match_arm" => {
                    if let Some(pattern) = outer.child_by_field_name("pattern").filter(|p| *p != inner) {
                        self.step(index, pattern, "must match");
                        self.queue.push_back(Work::Uses(index, pattern, depth, inside));
                    }
                    if let Some(value) = ancestor(outer, &["match_expression"]).and_then(|m| m.child_by_field_name("value")) {
                        if self.step(index, value, "the matched value") {
                            self.queue.push_back(Work::Uses(index, value, depth, inside));
                        }
                    }
                }
                "for_expression" => {
                    if let Some(value) = outer.child_by_field_name("value").filter(|v| *v != inner) {
                        if self.step(index, value, "runs for each") {
                            self.queue.push_back(Work::Uses(index, value, depth, inside));
                        }
                    }
                }
                "closure_expression" => {
                    let f = &self.project.functions[index];
                    self.boundaries.insert(format!("{}:{}: the place is in a closure, and the time of its call is unknown", f.file, outer.start_position().row + 1));
                }
                "block" => {
                    let mut cursor = outer.walk();
                    for earlier in outer.named_children(&mut cursor).filter(|n| n.start_byte() < inner.start_byte()).collect::<Vec<_>>() {
                        self.exits(index, earlier, depth, inside);
                    }
                }
                "function_item" => break,
                _ => {}
            }
            inner = outer;
        }
    }

    /// The exits of a statement before a place: they can keep it from running.
    fn exits(&mut self, index: usize, statement: Node<'p>, depth: usize, inside: bool) {
        let closure = |n: Node<'p>| ancestor(n, &["closure_expression", "function_item"]).is_some_and(|a| a.kind() == "closure_expression" && a.start_byte() >= statement.start_byte());
        for exit in below(statement, &["return_expression", "break_expression", "continue_expression"]) {
            if closure(exit) {
                continue;
            }
            match ancestor(exit, &["if_expression", "match_arm"]).filter(|a| a.start_byte() >= statement.start_byte()) {
                Some(a) if a.kind() == "if_expression" => {
                    if let Some(condition) = a.child_by_field_name("condition") {
                        if self.step(index, condition, &format!("an earlier exit: `{}`", one_line(&self.project.node_text(&self.project.functions[index], exit)))) {
                            self.queue.push_back(Work::Uses(index, condition, depth, inside));
                        }
                    }
                }
                _ => {
                    if self.step(index, statement, "an earlier exit") {
                        self.queue.push_back(Work::Uses(index, statement, depth, inside));
                    }
                }
            }
        }
        for attempt in below(statement, &["try_expression"]) {
            if !closure(attempt) && self.step(index, attempt, "an earlier exit when it fails") {
                self.queue.push_back(Work::Uses(index, attempt, depth, inside));
            }
        }
    }

    /// The callers of the function of an outcome, and their conditions.
    fn entry_now(&mut self, index: usize, depth: usize) {
        if depth == 0 || !self.seen.insert(format!("entry {index}")) {
            return;
        }
        for (caller, start, end, certainty) in self.project.callers(index).iter().take(8).copied().collect::<Vec<_>>() {
            if self.project.functions[caller].is_test {
                continue;
            }
            let Some(call) = self.call(caller, start, end) else { continue };
            self.step(caller, call, &format!("calls `{}`{}", self.project.functions[index].name, sure(certainty)));
            self.queue.push_back(Work::Controls(caller, call, depth - 1, false));
            self.queue.push_back(Work::Entry(caller, depth - 1));
        }
    }

    /// The places that write a field.
    fn writers_now(&mut self, index: usize, field: Node<'p>, depth: usize) {
        let f = &self.project.functions[index];
        let Some(name) = field.child_by_field_name("field").map(|n| self.project.node_text(f, n)) else { return };
        let owner = field.child_by_field_name("value").and_then(|v| self.project.type_of(index, v, 6)).and_then(|t| self.project.type_path(&t));
        if !self.seen.insert(format!("writers {owner:?} {name}")) {
            return;
        }
        for (i, node) in self.fields(&name, owner.as_deref(), true) {
            if !self.project.functions[i].is_test && self.step(i, node, &format!("writes `{name}`{}", if owner.is_some() { "" } else { " (by name only)" })) {
                self.queue.push_back(Work::Controls(i, node, depth - 1, false));
            }
        }
    }

    /// The uses of a field in the project, as writes or as reads.
    fn fields(&self, name: &str, owner: Option<&str>, writes: bool) -> Vec<(usize, Node<'p>)> {
        let mut out = Vec::new();
        for (i, f) in self.project.functions.iter().enumerate() {
            let Some(node) = self.project.node(f) else { continue };
            if !self.project.files[&f.file].text[f.start..f.end].contains(name) {
                continue;
            }
            for n in below(node, &["field_expression"]) {
                if n.child_by_field_name("field").map(|x| self.project.node_text(f, x)).as_deref() != Some(name) {
                    continue;
                }
                let written = n.parent().filter(|p| matches!(p.kind(), "assignment_expression" | "compound_assignment_expr") && p.child_by_field_name("left") == Some(n));
                if written.is_some() != writes {
                    continue;
                }
                let this = n.child_by_field_name("value").and_then(|v| self.project.type_of(i, v, 6)).and_then(|t| self.project.type_path(&t));
                if owner.is_some() && this.is_some() && this.as_deref() != owner {
                    continue;
                }
                out.push((i, written.unwrap_or(n)));
            }
        }
        out
    }

    // --- forward ------------------------------------------------------------

    /// What a statement changes: the names that it binds and the fields that
    /// it writes, and the functions that it calls.
    fn effects_now(&mut self, index: usize, node: Node<'p>, depth: usize) {
        let f = &self.project.functions[index];
        for bound in below(node, &["let_declaration"]) {
            if let Some(pattern) = bound.child_by_field_name("pattern") {
                for name in below(pattern, &["identifier", "shorthand_field_identifier"]) {
                    self.queue.push_back(Work::Spread(index, self.project.node_text(f, name), bound.end_byte(), depth));
                }
            }
        }
        for write in below(node, &["assignment_expression", "compound_assignment_expr"]) {
            let Some(left) = write.child_by_field_name("left") else { continue };
            if left.kind() == "field_expression" {
                let owner = left.child_by_field_name("value").and_then(|v| self.project.type_of(index, v, 6)).and_then(|t| self.project.type_path(&t));
                let name = left.child_by_field_name("field").map(|n| self.project.node_text(f, n)).unwrap_or_default();
                self.queue.push_back(Work::Readers(name, owner, depth));
            }
            if let Some(root) = below(left, &["identifier"]).first() {
                self.queue.push_back(Work::Spread(index, self.project.node_text(f, *root), write.end_byte(), depth));
            }
        }
        for call in below(node, &["call_expression"]) {
            let edge = self.project.resolve(index, call, 6);
            self.unknown(index, call, &edge);
            for target in edge.targets.iter().take(4) {
                self.queue.push_back(Work::Outcomes(*target, depth - 1));
            }
        }
        self.queue.push_back(Work::GivesBack(index, node, depth));
    }

    /// The outcomes inside of a called function.
    fn outcomes_now(&mut self, index: usize, depth: usize) {
        if depth == 0 || !self.seen.insert(format!("outcomes {index}")) {
            return;
        }
        let f = &self.project.functions[index];
        let Some(body) = self.project.node(f).and_then(|n| n.child_by_field_name("body")) else { return };
        for node in below(body, &["call_expression", "macro_invocation", "assignment_expression", "compound_assignment_expr"]) {
            if let Some(kind) = self.project.outcome(f, node) {
                self.step(index, node, &format!("{kind} of the called `{}`", f.name));
            }
            if node.kind() == "call_expression" {
                let edge = self.project.resolve(index, node, 6);
                self.unknown(index, node, &edge);
                for target in edge.targets.iter().take(4) {
                    self.queue.push_back(Work::Outcomes(*target, depth - 1));
                }
            }
        }
    }

    fn readers_now(&mut self, name: &str, owner: Option<&str>, depth: usize) {
        if depth == 0 || !self.seen.insert(format!("readers {owner:?} {name}")) {
            return;
        }
        let upper = name.chars().next().is_some_and(char::is_uppercase);
        let mut found = self.fields(name, owner, false);
        if upper {
            for (i, f) in self.project.functions.iter().enumerate() {
                let Some(node) = self.project.node(f) else { continue };
                found.extend(below(node, &["identifier"]).into_iter().filter(|n| self.project.node_text(f, *n) == name).map(|n| (i, n)));
            }
        }
        for (i, node) in found {
            if !self.project.functions[i].is_test {
                self.affected(i, node, &format!("reads `{name}`{}", if owner.is_some() || upper { "" } else { " (by name only)" }), depth);
            }
        }
    }

    /// Follows a name after a place to each use of it.
    fn spread_now(&mut self, index: usize, name: &str, after: usize, depth: usize) {
        if depth == 0 || !self.seen.insert(format!("spread {index} {name} {after}")) {
            return;
        }
        let f = &self.project.functions[index];
        let Some(body) = self.project.node(f).and_then(|n| n.child_by_field_name("body")) else { return };
        for node in below(body, &["identifier"]).into_iter().filter(|n| n.start_byte() >= after && self.project.node_text(f, *n) == name).collect::<Vec<_>>() {
            self.affected(index, node, &format!("uses `{name}`"), depth);
        }
    }

    /// One use of a value: the statement, the branches that it decides, the
    /// functions that get it and the names that take it.
    fn affected(&mut self, index: usize, node: Node<'p>, why: &str, depth: usize) {
        let f = &self.project.functions[index];
        let mut inner = node;
        let mut shown = node;
        while let Some(outer) = inner.parent() {
            match outer.kind() {
                "call_expression" => {
                    let edge = self.project.resolve(index, outer, 6);
                    self.unknown(index, outer, &edge);
                    let position = node_position(outer, node);
                    for target in edge.targets.iter().take(4).copied() {
                        let g = &self.project.functions[target];
                        let method = g.params.first().is_some_and(|(n, _)| n == "self") && outer.child_by_field_name("function").is_some_and(|n| n.kind() == "field_expression");
                        if let Some((name, _)) = position.and_then(|p| g.params.get(p + usize::from(method))) {
                            self.queue.push_back(Work::Spread(target, name.clone(), g.start, depth - 1));
                        } else if position.is_none() {
                            self.queue.push_back(Work::Outcomes(target, depth - 1));
                        }
                    }
                }
                "if_expression" | "while_expression" | "match_expression" if outer.child_by_field_name("condition").or_else(|| outer.child_by_field_name("value")).is_some_and(|c| c.start_byte() <= node.start_byte() && node.end_byte() <= c.end_byte()) => {
                    if let Some(decides) = outer.child_by_field_name("condition").or_else(|| outer.child_by_field_name("value")) {
                        self.step(index, decides, &format!("{why} to decide"));
                    }
                    for n in below(outer, &["return_expression", "call_expression", "macro_invocation", "assignment_expression", "compound_assignment_expr"]) {
                        if let Some(kind) = self.project.outcome(f, n) {
                            self.step(index, n, &format!("{kind} that the condition decides"));
                        }
                    }
                    self.queue.push_back(Work::GivesBack(index, outer, depth));
                    return;
                }
                "let_declaration" | "assignment_expression" | "compound_assignment_expr" | "return_expression" | "expression_statement" => {
                    shown = outer;
                    if outer.kind() != "expression_statement" {
                        break;
                    }
                    break;
                }
                "block" | "function_item" => break,
                _ => {}
            }
            shown = outer;
            inner = outer;
        }
        if self.step(index, shown, why) {
            if matches!(shown.kind(), "let_declaration") || shown.kind().contains("assignment") {
                self.queue.push_back(Work::Effects(index, shown, depth));
            }
            self.queue.push_back(Work::GivesBack(index, shown, depth));
        }
    }

    /// A result goes on to the callers.
    fn gives_back_now(&mut self, index: usize, node: Node<'p>, depth: usize) {
        let f = &self.project.functions[index];
        let Some(body) = self.project.node(f).and_then(|n| n.child_by_field_name("body")) else { return };
        let tail = body.named_child((body.named_child_count() as usize).saturating_sub(1) as _).is_some_and(|t| t.start_byte() <= node.start_byte() && node.end_byte() <= t.end_byte() && t.kind() != "let_declaration");
        if depth < 2 || !(tail || node.kind() == "return_expression" || !below(node, &["return_expression", "try_expression"]).is_empty()) || !self.seen.insert(format!("back {index}")) {
            return;
        }
        for (caller, start, end, certainty) in self.project.callers(index).iter().take(8).copied().collect::<Vec<_>>() {
            if self.project.functions[caller].is_test {
                continue;
            }
            if let Some(call) = self.call(caller, start, end) {
                self.affected(caller, call, &format!("gets the result of `{}`{}", f.name, sure(certainty)), depth - 1);
            }
        }
    }
}

fn node_position(call: Node<'_>, inside: Node<'_>) -> Option<usize> {
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let found = arguments.named_children(&mut cursor).position(|a| a.start_byte() <= inside.start_byte() && inside.end_byte() <= a.end_byte());
    found
}

fn sure(certainty: Certainty) -> &'static str {
    match certainty {
        Certainty::Resolved => "",
        Certainty::ByName => " (by name only)",
        _ => " (one of several possible targets)",
    }
}
