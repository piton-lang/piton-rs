//! Canonical forms of declarations and values, and their fingerprints.
//!
//! A canonical form is JSON. It ignores what the language ignores: spaces,
//! line wraps in prose, comments and the source location. It keeps all that
//! changes the meaning. A changed word of prose is a change.
//!
//! The declared form comes from the syntax tree of the declaration. The
//! resolved form comes from the evaluated properties. An embedded anchor
//! counts by its key and its own resolved fingerprint. A reference counts
//! by its target only, because a reference is a link, not content.

use piton_compile::store::VariableId;
use piton_core::{AnchorId, MixedItem, Value};
use piton_syntax::ast::{self, BlockItem, Expr, ExprKind, ProseLine, ProseSegment, ValueNode};
use serde_json::{json, Map, Value as Json};

use crate::{Decl, Model};

/// A short, stable fingerprint of a canonical form: 16 hexadecimal digits
/// of its SHA-256.
pub fn fingerprint(canonical: &Json) -> String {
    let text = serde_json::to_string(canonical).unwrap_or_default();
    piton_compile::digest::sha256_hex(text.as_bytes())[..16].to_string()
}

/// The declared form of a declaration: its header and the properties that
/// it writes itself, in source order.
pub fn declared(model: &Model<'_>, decl: Decl) -> Json {
    let compilation = model.compilation;
    let store = compilation.store();
    match decl {
        Decl::Anchor(anchor) => {
            let def = store.anchor(anchor);
            let module = compilation.graph().get(def.module);
            let Some(ast::Item::Anchor(node)) = module.ast().items.get(def.item) else {
                return json!({});
            };
            json!({
                "header": header(node),
                "properties": properties(&node.body),
            })
        }
        Decl::Variable(variable) => declared_variable(model, variable),
    }
}

fn declared_variable(model: &Model<'_>, variable: VariableId) -> Json {
    let compilation = model.compilation;
    let def = compilation.store().variable(variable);
    let module = compilation.graph().get(def.module);
    let Some(ast::Item::Variable(node)) = module.ast().items.get(def.item) else {
        return json!({});
    };
    json!({
        "header": {"exported": node.exported},
        "constraints": node.constraints.iter().map(piton_compile::eval::constraint_label).collect::<Vec<_>>(),
        "value": value_node(&node.value),
    })
}

/// The header of an anchor: what the line with its name says.
pub fn header(node: &ast::AnchorDecl) -> Json {
    json!({
        "keyword": node.keyword,
        "abstract": node.is_abstract,
        "exported": node.exported,
        "alias": node.alias.as_ref().map(|alias| alias.value.clone()),
        "extends": node.extends.iter().map(|base| base.value.clone()).collect::<Vec<_>>(),
    })
}

/// The properties that a block writes, by name, in source order. Each has
/// its constraints and its canonical value.
pub fn properties(block: &ast::Block) -> Json {
    let mut out = Map::new();
    for property in block.properties() {
        out.insert(property.name.clone(), property_form(property));
    }
    Json::Object(out)
}

fn property_form(property: &ast::Property) -> Json {
    let mut out = Map::new();
    if !property.constraints.is_empty() {
        out.insert(
            "constraints".into(),
            property.constraints.iter().map(piton_compile::eval::constraint_label).collect::<Vec<_>>().into(),
        );
    }
    if property.value.declared {
        out.insert("value".into(), value_node(&property.value));
    }
    Json::Object(out)
}

/// The canonical form of a value as the source writes it. The result is a
/// list of parts. Each part names its kind: `prose`, `item`, `merge`,
/// `property`, `escape` or `list`. Prose lines in one paragraph join with
/// one space, as the compiler joins them.
pub fn value_node(node: &ValueNode) -> Json {
    let mut parts: Vec<Json> = Vec::new();
    if let Some(line) = &node.inline {
        if !line.is_blank() {
            parts.push(json!({"prose": line_text(line)}));
        }
    }
    if let Some(items) = &node.inline_list {
        parts.push(json!({"list": items.iter().map(value_node).collect::<Vec<_>>()}));
    }
    if let Some(block) = &node.block {
        for (index, item) in block.items.iter().enumerate() {
            // The compiler joins the text after the colon and the first
            // paragraph below it with one space. The form does the same.
            if let (0, BlockItem::Prose(paragraph), Some(Json::Object(last))) = (index, item, parts.last_mut()) {
                if paragraph.lines.first().is_some_and(|line| !line.is_blank()) {
                    if let Some(Json::String(text)) = last.get_mut("prose") {
                        for line in paragraph.lines.iter().filter(|line| !line.is_blank()) {
                            text.push(' ');
                            text.push_str(&line_text(line));
                        }
                        continue;
                    }
                }
            }
            match item {
                BlockItem::Property(property) => {
                    parts.push(json!({"property": {property.name.clone(): property_form(property)}}))
                }
                BlockItem::ListItem(item) => parts.push(json!({"item": value_node(&item.value)})),
                BlockItem::Merge(merge) => {
                    let op = match merge.op {
                        ast::MergeOp::Merge => "+",
                        ast::MergeOp::Concat => "++",
                    };
                    parts.push(json!({"merge": format!("{op} {}", line_text(&merge.value))}))
                }
                BlockItem::Prose(paragraph) => {
                    let text: Vec<String> = paragraph
                        .lines
                        .iter()
                        .filter(|line| !line.is_blank())
                        .map(line_text)
                        .collect();
                    if !text.is_empty() {
                        parts.push(json!({"prose": text.join(" ")}));
                    }
                }
                BlockItem::Escape(block) => parts.push(json!({"escape": block.lines.join("\n")})),
                BlockItem::Pass(_) => parts.push(json!({"pass": true})),
            }
        }
    }
    // One part alone is that part. Thus `a: x` and the same value in a
    // block of one line have the same form.
    match parts.len() {
        1 => parts.pop().unwrap_or(Json::Null),
        _ => json!({ "parts": parts }),
    }
}

/// One line of prose: words with single spaces, and each expression in its
/// canonical form.
pub fn line_text(line: &ProseLine) -> String {
    let mut out = String::new();
    for segment in &line.segments {
        match segment {
            ProseSegment::Text(text) => out.push_str(text),
            ProseSegment::Literal(text) => {
                out.push_str("\\ ");
                out.push_str(text);
                out.push_str(" \\");
            }
            ProseSegment::Interpolation(interpolation) => {
                out.push_str(interpolation.sigil.prefix());
                out.push_str(&expr(&interpolation.expr));
                out.push('}');
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An expression without its spaces and its source positions.
pub fn expr(node: &Expr) -> String {
    match &node.kind {
        ExprKind::Number(number) => format_number(*number),
        ExprKind::Bool(value) => value.to_string(),
        ExprKind::Null => "null".into(),
        ExprKind::Quoted(text) => format!("{text:?}"),
        ExprKind::Name(name) => name.clone(),
        ExprKind::This => "this".into(),
        ExprKind::SelfRef => "self".into(),
        ExprKind::Super => "super".into(),
        ExprKind::Field(base, field) => format!("{}.{}", expr(base), field.value),
        ExprKind::Unary(_, operand) => format!("!{}", expr(operand)),
        ExprKind::Binary(op, left, right) => format!("{} {} {}", expr(left), op.symbol(), expr(right)),
        ExprKind::Ternary(condition, yes, no) => format!("{} ? {} : {}", expr(condition), expr(yes), expr(no)),
        ExprKind::List(items) => format!("[{}]", items.iter().map(expr).collect::<Vec<_>>().join(", ")),
        ExprKind::Paren(inner) => format!("({})", expr(inner)),
        ExprKind::Nested(sigil, inner) => format!("{}{}}}", sigil.prefix(), expr(inner)),
        ExprKind::Error => "<error>".into(),
    }
}

fn format_number(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

/// The resolved form of an anchor: its keyword, abstract flag and each
/// resolved property.
pub fn resolved(model: &Model<'_>, anchor: AnchorId) -> Json {
    resolved_with(model, anchor, &mut Vec::new())
}

pub(crate) fn resolved_with(model: &Model<'_>, anchor: AnchorId, stack: &mut Vec<AnchorId>) -> Json {
    let def = model.compilation.store().anchor(anchor);
    let mut properties = Map::new();
    for (name, value) in def.properties.iter() {
        properties.insert(name.clone(), value_with(model, value, stack));
    }
    json!({
        "abstract": def.is_abstract,
        "properties": properties,
    })
}

/// The resolved properties of an anchor, each in canonical form.
pub fn resolved_properties(model: &Model<'_>, anchor: AnchorId) -> Map<String, Json> {
    let def = model.compilation.store().anchor(anchor);
    let mut out = Map::new();
    for (name, item) in def.properties.iter() {
        out.insert(name.clone(), value(model, item));
    }
    out
}

/// The canonical form of a resolved value.
pub fn value(model: &Model<'_>, value: &Value) -> Json {
    value_with(model, value, &mut Vec::new())
}

fn value_with(model: &Model<'_>, value: &Value, stack: &mut Vec<AnchorId>) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(flag) => Json::Bool(*flag),
        Value::Number(number) => json!(number),
        Value::Str(text) => Json::String(text_form(model, text)),
        Value::List(items) => Json::Array(items.iter().map(|item| value_with(model, item, stack)).collect()),
        Value::Dict(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                out.insert(key.clone(), value_with(model, item, stack));
            }
            Json::Object(out)
        }
        Value::Mixed(mixed) => {
            let items: Vec<Json> = mixed
                .items
                .iter()
                .map(|item| match item {
                    MixedItem::Text(text) => Json::String(text_form(model, text)),
                    MixedItem::List(items) => {
                        Json::Array(items.iter().map(|item| value_with(model, item, stack)).collect())
                    }
                    MixedItem::Entry(key, item) => json!({ key.clone(): value_with(model, item, stack) }),
                    MixedItem::Value(item) => value_with(model, item, stack),
                })
                .collect();
            json!({ "$mixed": items })
        }
        Value::Anchor(anchor) => json!({
            "$embeds": model.key(Decl::Anchor(*anchor)),
            "fingerprint": model.anchor_fingerprint(*anchor, stack),
        }),
        Value::Reference(target) => {
            let mut key = model.key(Decl::Anchor(target.anchor));
            for part in &target.path {
                key.push('.');
                key.push_str(part);
            }
            json!({ "$ref": key })
        }
    }
}

/// A string with each reference as `@{key}`.
fn text_form(model: &Model<'_>, text: &piton_core::Text) -> String {
    text.render_with(|target| {
        let mut key = model.key(Decl::Anchor(target.anchor));
        for part in &target.path {
            key.push('.');
            key.push_str(part);
        }
        format!("@{{{key}}}")
    })
}
