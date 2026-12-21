//! A map for each module from source offsets to the items that they name.
//!
//! Almost all editor features ask the same question.
//! The question is: what is at this position, and where else is it?
//! One index gives the answer to both. It uses the resolved program, not the
//! raw syntax. Thus a hover on a keyword finds the anchor that the keyword
//! aliases.

use std::collections::HashMap;
use std::path::PathBuf;

use piton_compile::{Compilation, ModuleId, Symbol};
use piton_core::{AnchorId, Span};
use piton_syntax::ast::{self, BlockItem, Expr, ExprKind, Item, ProseSegment, ValueNode};

/// What a span in the source refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Anchor(AnchorId),
    Variable(piton_compile::VariableId),
    /// A property of an anchor. The anchor that declares it identifies it.
    Property(AnchorId, String),
    /// A key inside the dictionary of a property. It holds the anchor, then the
    /// path down from the property. Thus `config: a: 1` is
    /// `(Anchor, [config, a])`. It is always different from the properties of
    /// the anchor.
    Key(AnchorId, Vec<String>),
    /// A keyword that the user defined, and the anchor that it aliases.
    Keyword(String, Option<AnchorId>),
    /// A module path in a `use` or `from` declaration.
    Module(PathBuf),
    /// A name that did not resolve. Rename and completion can still use it.
    Unresolved(String),
}

/// The position of the type name in a constraint. The text `extends Base[]`
/// surrounds the name. Only the name is a reference.
fn type_name_span(source: &str, constraint: &ast::TypeConstraint, name: &str) -> Span {
    let text = source.get(constraint.span.start..constraint.span.end).unwrap_or("");
    let mut at = 0;
    if constraint.extends {
        let rest = text.strip_prefix("extends").unwrap_or(text);
        at = text.len() - rest.trim_start().len();
    }
    let start = constraint.span.start + at;
    Span::new(start, start + name.len())
}

/// Tells if an occurrence declares the item or only mentions it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Definition,
    Reference,
}

/// One named occurrence in the source.
#[derive(Debug, Clone)]
pub struct Occurrence {
    pub span: Span,
    pub target: Target,
    pub role: Role,
    /// The text as the source has it. Rename replaces this text.
    pub text: String,
}

/// All occurrences in one module, and the structural ranges to fold.
#[derive(Debug, Default)]
pub struct ModuleIndex {
    pub occurrences: Vec<Occurrence>,
    /// Declaration spans. Fold and selection ranges use them.
    pub structures: Vec<(Span, String)>,
}

impl ModuleIndex {
    /// The innermost occurrence that covers `offset`. An editor puts the
    /// cursor after a name when the user double-clicks it or types it. Thus
    /// a name that ends at `offset` also counts when no occurrence covers it.
    pub fn at(&self, offset: usize) -> Option<&Occurrence> {
        let innermost = |covers: &dyn Fn(&Occurrence) -> bool| {
            self.occurrences
                .iter()
                .filter(|occurrence| covers(occurrence))
                .min_by_key(|occurrence| occurrence.span.len())
        };
        innermost(&|occurrence| occurrence.span.contains(offset)).or_else(|| {
            innermost(&|occurrence| {
                occurrence.span.end == offset
                    && !occurrence.span.is_empty()
                    && occurrence
                        .text
                        .chars()
                        .last()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
            })
        })
    }
}

/// The index for each module that the server loaded.
// piton: Lsp.features.workspaceIndexing
#[derive(Debug, Default)]
pub struct Index {
    /// Shared, so that a later index can keep the modules that an edit did
    /// not change. See [`Index::build_after`].
    modules: HashMap<ModuleId, std::sync::Arc<ModuleIndex>>,
}

impl Index {
    pub fn get(&self, module: ModuleId) -> Option<&ModuleIndex> {
        self.modules.get(&module).map(|index| index.as_ref())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ModuleId, &ModuleIndex)> {
        self.modules.iter().map(|(module, index)| (module, index.as_ref()))
    }

    /// All occurrences of `target` in the full program.
    pub fn occurrences_of(&self, target: &Target) -> Vec<(ModuleId, &Occurrence)> {
        self.matching(|candidate| candidate == target)
    }

    /// All occurrences that satisfy `predicate`.
    pub fn matching<F>(&self, predicate: F) -> Vec<(ModuleId, &Occurrence)>
    where
        F: Fn(&Target) -> bool,
    {
        let mut out = Vec::new();
        for (module, index) in &self.modules {
            for occurrence in &index.occurrences {
                if predicate(&occurrence.target) {
                    out.push((*module, occurrence));
                }
            }
        }
        out
    }

    /// Builds the index for a compiled program.
    pub fn build(compilation: &Compilation) -> Index {
        Index::build_after(compilation, None)
    }

    /// The same as [`Index::build`]. When the compilation took values from
    /// the compilation of `previous`, each module that the edit did not
    /// affect keeps its index from `previous`. Such a module has the same
    /// text, ids and names, so its index is the same.
    pub fn build_after(compilation: &Compilation, previous: Option<&Index>) -> Index {
        let mut modules = HashMap::new();
        for module in compilation.graph().iter() {
            let kept = match (previous, &compilation.affected) {
                (Some(previous), Some(affected)) if !affected.contains(&module.id) => {
                    previous.modules.get(&module.id).cloned()
                }
                _ => None,
            };
            if let Some(index) = kept {
                modules.insert(module.id, index);
                continue;
            }
            let mut index = ModuleIndex::default();
            let mut builder = Builder {
                compilation,
                module: module.id,
                index: &mut index,
            };
            builder.walk_file(module.ast());
            modules.insert(module.id, std::sync::Arc::new(index));
        }
        Index { modules }
    }
}

struct Builder<'a> {
    compilation: &'a Compilation,
    module: ModuleId,
    index: &'a mut ModuleIndex,
}

impl Builder<'_> {
    fn push(&mut self, span: Span, target: Target, role: Role, text: impl Into<String>) {
        if span.is_empty() {
            return;
        }
        self.index.occurrences.push(Occurrence {
            span,
            target,
            role,
            text: text.into(),
        });
    }

    fn resolve(&self, name: &str) -> Target {
        match self.compilation.resolution.lookup(self.module, name) {
            Some(Symbol::Anchor(anchor)) => Target::Anchor(anchor),
            Some(Symbol::Variable(variable)) => Target::Variable(variable),
            None => Target::Unresolved(name.to_string()),
        }
    }

    fn walk_file(&mut self, file: &ast::SourceFile) {
        for item in &file.items {
            match item {
                Item::Use(decl) => {
                    self.push(
                        decl.path.span,
                        Target::Module(PathBuf::from(&decl.path.text)),
                        Role::Reference,
                        &decl.path.text,
                    );
                    self.index
                        .structures
                        .push((decl.span, format!("use {}", decl.path.text)));
                }
                Item::From(decl) => {
                    self.push(
                        decl.path.span,
                        Target::Module(PathBuf::from(&decl.path.text)),
                        Role::Reference,
                        &decl.path.text,
                    );
                    for entry in &decl.items {
                        let target = self.resolve(entry.local_name());
                        self.push(entry.name_span, target.clone(), Role::Reference, &entry.name);
                        // The alias is the name that the file uses. It names
                        // the same item, with its own letters.
                        if let Some(alias) = &entry.alias {
                            self.push(alias.span, target, Role::Reference, &alias.value);
                        }
                    }
                    self.index
                        .structures
                        .push((decl.span, format!("from {}", decl.path.text)));
                }
                Item::ReExport(decl) => {
                    let target = self.resolve(&decl.name);
                    self.push(decl.name_span, target, Role::Reference, &decl.name);
                }
                Item::Variable(decl) => {
                    let target = self.resolve(&decl.name);
                    self.push(decl.name_span, target, Role::Definition, &decl.name);
                    self.index.structures.push((decl.span, decl.name.clone()));
                    // `value:: extends Operator[]` references `Operator` in the
                    // same way as a property constraint. Without this
                    // reference, an import of that name looked unused.
                    for constraint in &decl.constraints {
                        if let ast::TypeName::Named(name) = &constraint.name {
                            let target = self.resolve(name);
                            self.push(
                                type_name_span(&self.compilation.graph().get(self.module).source, constraint, name),
                                target,
                                Role::Reference,
                                name,
                            );
                        }
                    }
                    self.walk_value(&decl.value, None, &Place::Unaddressable);
                }
                Item::Anchor(decl) => self.walk_anchor(decl),
            }
        }
    }

    fn walk_anchor(&mut self, decl: &ast::AnchorDecl) {
        let target = self.resolve(&decl.name);
        self.push(decl.name_span, target.clone(), Role::Definition, &decl.name);
        self.index.structures.push((decl.span, decl.name.clone()));

        if decl.keyword != "anchor" {
            let aliased = self
                .compilation
                .resolution
                .scope(self.module)
                .keywords
                .get(&decl.keyword)
                .copied();
            self.push(
                decl.keyword_span,
                Target::Keyword(decl.keyword.clone(), aliased),
                Role::Reference,
                &decl.keyword,
            );
        }
        if let Some(alias) = &decl.alias {
            let anchor = match &target {
                Target::Anchor(anchor) => Some(*anchor),
                _ => None,
            };
            self.push(
                alias.span,
                Target::Keyword(alias.value.clone(), anchor),
                Role::Definition,
                &alias.value,
            );
        }
        for base in &decl.extends {
            let base_target = self.resolve(&base.value);
            self.push(base.span, base_target, Role::Reference, &base.value);
        }

        let owner = match target {
            Target::Anchor(anchor) => Some(anchor),
            _ => None,
        };
        self.walk_block(&decl.body, owner, &Place::Body);
    }

    fn walk_block(&mut self, block: &ast::Block, owner: Option<AnchorId>, place: &Place) {
        for item in &block.items {
            match item {
                BlockItem::Property(property) => {
                    let nested = match (owner, place) {
                        (Some(anchor), Place::Body) => {
                            self.push(
                                property.name_span,
                                Target::Property(anchor, property.name.clone()),
                                Role::Definition,
                                &property.name,
                            );
                            Place::Nested(vec![property.name.clone()])
                        }
                        (Some(anchor), Place::Nested(path)) => {
                            // A key inside the dictionary of a property
                            // belongs to that dictionary, not to the anchor.
                            let mut path = path.clone();
                            path.push(property.name.clone());
                            self.push(
                                property.name_span,
                                Target::Key(anchor, path.clone()),
                                Role::Definition,
                                &property.name,
                            );
                            Place::Nested(path)
                        }
                        _ => Place::Unaddressable,
                    };
                    for constraint in &property.constraints {
                        if let ast::TypeName::Named(name) = &constraint.name {
                            let target = self.resolve(name);
                            self.push(
                                type_name_span(&self.compilation.graph().get(self.module).source, constraint, name),
                                target,
                                Role::Reference,
                                name,
                            );
                        }
                    }
                    self.index
                        .structures
                        .push((property.span, property.name.clone()));
                    self.walk_value(&property.value, owner, &nested);
                }
                // All content below a list item is part of a list. The
                // elements of a list are never addressable.
                BlockItem::ListItem(entry) => {
                    self.walk_value(&entry.value, owner, &Place::Unaddressable)
                }
                BlockItem::Merge(merge) => self.walk_prose(&merge.value, owner),
                BlockItem::Prose(paragraph) => {
                    for line in &paragraph.lines {
                        self.walk_prose(line, owner);
                    }
                }
                BlockItem::Escape(block) => {
                    // Literal content has no symbols for the index, but it folds.
                    self.index
                        .structures
                        .push((block.span, "escape block".to_string()));
                }
                BlockItem::Pass(_) => {}
            }
        }
    }

    fn walk_value(&mut self, value: &ValueNode, owner: Option<AnchorId>, place: &Place) {
        if let Some(line) = &value.inline {
            self.walk_prose(line, owner);
        }
        if let Some(items) = &value.inline_list {
            for item in items {
                self.walk_value(item, owner, &Place::Unaddressable);
            }
        }
        if let Some(block) = &value.block {
            self.walk_block(block, owner, place);
        }
    }

    fn walk_prose(&mut self, line: &ast::ProseLine, owner: Option<AnchorId>) {
        for segment in &line.segments {
            if let ProseSegment::Interpolation(interpolation) = segment {
                self.walk_expr(&interpolation.expr, owner);
            }
        }
    }

    fn walk_expr(&mut self, expr: &Expr, owner: Option<AnchorId>) {
        match &expr.kind {
            ExprKind::Name(name) => {
                let target = self.resolve(name);
                self.push(expr.span, target, Role::Reference, name);
            }
            ExprKind::Field(base, field) => {
                self.walk_expr(base, owner);
                // A field on `this`, `self`, `super` or an anchor names one of
                // its properties. Further down, it names a nested key. Thus
                // go-to-definition operates on it.
                if let Some((anchor, path)) = self.field_target(expr, owner) {
                    let target = if path.len() == 1 {
                        Target::Property(anchor, field.value.clone())
                    } else {
                        Target::Key(anchor, path)
                    };
                    self.push(field.span, target, Role::Reference, &field.value);
                }
            }
            ExprKind::Unary(_, operand) => self.walk_expr(operand, owner),
            ExprKind::Binary(_, lhs, rhs) => {
                self.walk_expr(lhs, owner);
                self.walk_expr(rhs, owner);
            }
            ExprKind::Ternary(condition, consequent, alternative) => {
                self.walk_expr(condition, owner);
                self.walk_expr(consequent, owner);
                self.walk_expr(alternative, owner);
            }
            ExprKind::List(items) => {
                for item in items {
                    self.walk_expr(item, owner);
                }
            }
            ExprKind::Paren(inner) | ExprKind::Nested(_, inner) => self.walk_expr(inner, owner),
            _ => {}
        }
    }

    /// The anchor that a field chain reads from, and the path below it.
    ///
    /// `this.a` is `(this, [a])`, `Card.config.size` is `(Card, [config,
    /// size])`. A property that holds an anchor starts a new chain at that
    /// anchor. The lookup of the next name happens in that anchor.
    fn field_target(&self, expr: &Expr, owner: Option<AnchorId>) -> Option<(AnchorId, Vec<String>)> {
        let ExprKind::Field(base, field) = &expr.kind else {
            return None;
        };
        let (anchor, mut path) = match &base.kind {
            ExprKind::Paren(inner) => return self.field_target(inner, owner),
            ExprKind::Field(..) => self.field_target(base, owner)?,
            _ => (self.field_owner(base, &field.value, owner)?, Vec::new()),
        };
        path.push(field.value.clone());
        let store = self.compilation.store();
        if path.len() == 1 {
            return Some((anchor, path));
        }
        // Start again at an anchor that the prefix holds.
        let mut value = store.anchor(anchor).properties.get(&path[0])?;
        for segment in &path[1..path.len() - 1] {
            value = value.property(segment, self.compilation)?;
        }
        if let piton_core::Value::Anchor(inner) = value {
            return Some((*inner, vec![field.value.clone()]));
        }
        Some((anchor, path))
    }
    /// The anchor that a field access reads from, when it is possible to know.
    ///
    /// `super.x` reads `x` from all that the anchor inherits. The merge is the
    /// same as the merge of inheritance. The right-most base with `x` supplies it.
    fn field_owner(&self, base: &Expr, field: &str, owner: Option<AnchorId>) -> Option<AnchorId> {
        match &base.kind {
            ExprKind::This | ExprKind::SelfRef => owner,
            ExprKind::Super => owner.and_then(|anchor| super_provider(self.compilation, anchor, field)),
            ExprKind::Name(name) => match self.compilation.resolution.lookup(self.module, name) {
                Some(Symbol::Anchor(anchor)) => Some(anchor),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The position of a walk over a block. It is directly in an anchor body, or
/// inside the dictionary of a property (with the path to it). Or it is at a
/// location where no key is addressable from outside, for example a list.
#[derive(Debug, Clone)]
enum Place {
    Body,
    Nested(Vec<String>),
    Unaddressable,
}

/// The base that `super.<name>` reads from. This is the right-most base with a
/// value for the name. If no base has a value, it is the right-most base that
/// declares the name.
pub fn super_provider(compilation: &Compilation, anchor: AnchorId, name: &str) -> Option<AnchorId> {
    let store = compilation.store();
    let bases = &store.anchor(anchor).bases;
    bases
        .iter()
        .rev()
        .find(|base| {
            store
                .anchor(**base)
                .slots
                .get(name)
                .is_some_and(|slot| slot.has_value)
        })
        .or_else(|| {
            bases
                .iter()
                .rev()
                .find(|base| store.anchor(**base).slots.contains_key(name))
        })
        .copied()
}
