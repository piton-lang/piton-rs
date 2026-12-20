//! The text and Markdown forms of query results. The CLI, the MCP server
//! and Piton Chat print the same forms.

use piton_compile::slice::Entity;
use piton_core::{AnchorId, MixedItem, Value};
use piton_query::diff::{Kind, SpecDiff, Status};
use piton_query::impact::Impact;
use piton_query::provenance::short;
use piton_query::{Decl, Model, Origin, PropertyInfo, Summary};
use serde_json::json;

use crate::associations::Association;
use crate::doc::{Doc, Format};

/// A value as readable text: strings as they are, lists as items, maps as
/// `key: value` lines. An embedded anchor shows as `{Name}`, a reference
/// as `@{Name}`.
pub fn value_text(model: &Model<'_>, value: &Value) -> String {
    let mut out = String::new();
    write_value(model, value, 0, &mut out);
    out.trim_end().to_string()
}

fn write_value(model: &Model<'_>, value: &Value, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    match value {
        Value::Null => out.push_str("null\n"),
        Value::Bool(flag) => out.push_str(&format!("{flag}\n")),
        Value::Number(number) => out.push_str(&format!("{}\n", piton_core::value::format_number(*number))),
        Value::Str(text) => {
            let text = text.render_plain(model.compilation);
            let mut lines = text.lines();
            out.push_str(lines.next().unwrap_or(""));
            out.push('\n');
            for line in lines {
                out.push_str(&format!("{pad}{line}\n"));
            }
        }
        Value::List(items) => {
            if items.is_empty() {
                out.push_str("[]\n");
                return;
            }
            out.push('\n');
            for item in items {
                out.push_str(&format!("{pad}- "));
                write_value(model, item, indent + 1, out);
            }
        }
        Value::Dict(map) => {
            out.push('\n');
            for (key, item) in map {
                out.push_str(&format!("{pad}{key}: "));
                write_value(model, item, indent + 1, out);
            }
        }
        Value::Mixed(mixed) => {
            out.push('\n');
            for item in &mixed.items {
                match item {
                    MixedItem::Text(text) => {
                        out.push_str(&pad);
                        write_value(model, &Value::Str(text.clone()), indent, out);
                    }
                    MixedItem::List(items) => {
                        for item in items {
                            out.push_str(&format!("{pad}- "));
                            write_value(model, item, indent + 1, out);
                        }
                    }
                    MixedItem::Entry(key, item) => {
                        out.push_str(&format!("{pad}{key}: "));
                        write_value(model, item, indent + 1, out);
                    }
                    MixedItem::Value(item) => {
                        out.push_str(&pad);
                        write_value(model, item, indent, out);
                    }
                }
            }
        }
        Value::Anchor(anchor) => out.push_str(&format!("{{{}}}\n", model.name(Decl::Anchor(*anchor)))),
        Value::Reference(target) => out.push_str(&format!("@{{{}}}\n", target.display(model.compilation))),
    }
}

/// The origin of a property in a few words.
pub fn origin_text(info: &PropertyInfo) -> String {
    let at = info.location.as_ref().map(|l| format!(", {l}")).unwrap_or_default();
    match &info.origin {
        Origin::Declared => format!("declared here{at}"),
        Origin::Override { overrides } => format!(
            "overrides {}{at}",
            overrides.iter().map(|k| short(k)).collect::<Vec<_>>().join(", ")
        ),
        Origin::Implements { requirement } => format!("implements requirement of {}{at}", short(requirement)),
        Origin::Inherited { from } => format!("inherited from {}{at}", short(from)),
        Origin::Required { from } => format!("required by {}, no value", short(from)),
    }
}

/// A list of declarations.
pub fn summaries(items: &[Summary], format: Format, total: usize) -> String {
    if format == Format::Json {
        return pretty(&json!({"declarations": items, "total": total, "shown": items.len()}));
    }
    let mut doc = Doc::new(format);
    for item in items {
        let mut line = doc.code(&item.key);
        let mut tags = vec![item.keyword.clone()];
        if item.is_abstract {
            tags.insert(0, "abstract".into());
        }
        if !item.bases.is_empty() {
            tags.push(format!("extends {}", item.bases.join(", ")));
        }
        line.push_str(&format!(" ({})", tags.join(", ")));
        if let Some(location) = &item.location {
            line.push_str(&format!(" line {}", location.line));
        }
        if let Some(description) = &item.description {
            line.push_str(&format!(": {description}"));
        }
        doc.item(&line);
    }
    if total > items.len() {
        doc.blank();
        doc.line(&format!("[{} of {total} shown; narrow with a path or a kind, or raise --limit]", items.len()));
    }
    if items.is_empty() {
        doc.line("No declarations match.");
    }
    doc.finish()
}

/// Options for [`declaration`].
#[derive(Debug, Clone, Copy)]
pub struct Show {
    /// Resolved properties with provenance. Else only the properties that
    /// the declaration writes itself.
    pub resolved: bool,
    pub explain: bool,
    pub compiled: bool,
}

/// One declaration, or one property.
pub fn declaration(
    model: &Model<'_>,
    entity: &Entity,
    show: Show,
    associations: &[Association],
    format: Format,
) -> String {
    let decl = Decl::of(entity);
    let summary = model.summary(decl);
    let property = match entity {
        Entity::Property(_, name) => Some(name.as_str()),
        _ => None,
    };
    if format == Format::Json {
        let mut out = json!({ "declaration": summary });
        if let Decl::Anchor(anchor) = decl {
            let infos: Vec<PropertyInfo> = match property {
                Some(name) => model.property(anchor, name).into_iter().collect(),
                None => model.properties(anchor),
            };
            let infos: Vec<PropertyInfo> =
                infos.into_iter().filter(|info| show.resolved || info.owner == summary.key).collect();
            out["properties"] = json!(infos);
            out["fingerprints"] = json!({
                "declared": model.declared_fingerprint(decl),
                "resolved": model.resolved_fingerprint(decl),
                "dependencies": model.dependency_fingerprint(decl),
            });
            if show.explain {
                out["explanation"] = json!(model.explain(anchor, property));
            }
            if show.compiled {
                out["compiled"] = json!(model.compiled_markdown(anchor));
            }
        } else if let Decl::Variable(variable) = decl {
            let value = model.compilation.store().variable(variable).value.clone().unwrap_or(Value::Null);
            out["value"] = piton_query::canon::value(model, &value);
        }
        if !associations.is_empty() {
            out["associations"] = json!(associations);
        }
        return pretty(&out);
    }
    let mut doc = Doc::new(format);
    let title = match property {
        Some(name) => format!("{}.{name}", summary.name),
        None => summary.name.clone(),
    };
    doc.heading(1, &title);
    let mut header = vec![];
    if summary.is_abstract {
        header.push("abstract".to_string());
    }
    header.push(summary.keyword.clone());
    if !summary.bases.is_empty() {
        header.push(format!("extends {}", summary.bases.join(", ")));
    }
    if summary.exported {
        header.push("exported".into());
    }
    doc.line(&format!("{} · {}", header.join(" · "), doc.code(&summary.key)));
    if let Some(location) = &summary.location {
        doc.line(&format!("Declared at {location}."));
    }
    match decl {
        Decl::Anchor(anchor) => {
            doc.line(&format!(
                "Fingerprint: resolved {}, declared {}.",
                model.resolved_fingerprint(decl),
                model.declared_fingerprint(decl)
            ));
            doc.blank();
            let infos: Vec<PropertyInfo> = match property {
                Some(name) => model.property(anchor, name).into_iter().collect(),
                None => model.properties(anchor),
            };
            let shown: Vec<&PropertyInfo> =
                infos.iter().filter(|info| show.resolved || info.owner == summary.key).collect();
            let hidden = infos.len() - shown.len();
            doc.heading(2, if show.resolved { "Resolved properties" } else { "Declared properties" });
            if shown.is_empty() {
                doc.line("None.");
            }
            for info in shown {
                property_item(model, anchor, info, &mut doc);
            }
            if hidden > 0 {
                doc.line(&format!("[{hidden} inherited properties not shown; ask for the resolved form to see them]"));
            }
            if show.explain {
                doc.heading(2, "Why it resolves this way");
                for line in model.explain(anchor, property).lines() {
                    doc.line(line);
                }
            }
            if show.compiled {
                doc.heading(2, "Compiled Markdown");
                doc.block("markdown", &model.compiled_markdown(anchor));
            }
        }
        Decl::Variable(variable) => {
            let value = model.compilation.store().variable(variable).value.clone().unwrap_or(Value::Null);
            doc.heading(2, "Value");
            doc.block("", &value_text(model, &value));
        }
    }
    if !associations.is_empty() {
        doc.heading(2, "Associated artifacts");
        association_items(associations, &mut doc);
    }
    doc.finish()
}

fn property_item(model: &Model<'_>, anchor: AnchorId, info: &PropertyInfo, doc: &mut Doc) {
    let value = model
        .compilation
        .store()
        .anchor(anchor)
        .properties
        .get(&info.name)
        .map(|value| value_text(model, value))
        .unwrap_or_default();
    let constraint = if info.constraints.is_empty() { String::new() } else { format!(" :: {}", info.constraints.join(" | ")) };
    let head = format!("{}{constraint} — {}", doc.bold(&info.name), origin_text(info));
    if value.contains('\n') || value.len() > 100 {
        doc.item(&head);
        doc.block("", &value);
    } else if value.is_empty() {
        doc.item(&head);
    } else {
        doc.item(&format!("{head}\n{value}"));
    }
}

pub fn association_items(associations: &[Association], doc: &mut Doc) {
    for association in associations {
        let mut state = Vec::new();
        if !association.exists {
            state.push("missing".to_string());
        } else if association.is_directory {
            state.push("directory".to_string());
        }
        match (association.symbol_found, association.symbol_lines) {
            (Some(true), Some((first, last))) => state.push(format!("lines {first}-{last}")),
            (Some(false), _) => state.push("symbol not found".into()),
            _ => {}
        }
        if association.inherited {
            state.push(format!("from {}", short(&association.declared_by)));
        }
        let state = if state.is_empty() { String::new() } else { format!(" ({})", state.join(", ")) };
        doc.item(&format!("{}: {}{state}", association.kind, doc.code(&association.target)));
    }
}

/// Edges from a walk: dependencies or dependents.
pub fn reached(title: &str, items: &[piton_query::graph::Reached], format: Format, limit: usize) -> String {
    if format == Format::Json {
        let shown: Vec<_> = items.iter().take(limit).collect();
        return pretty(&json!({"items": shown, "total": items.len()}));
    }
    let mut doc = Doc::new(format);
    doc.heading(1, title);
    if items.is_empty() {
        doc.line("None.");
    }
    for item in items.iter().take(limit) {
        let path = item.path.join(" → ");
        doc.item(&format!("{} (depth {}): {path}", doc.code(&item.key), item.depth));
    }
    if items.len() > limit {
        doc.line(&format!("[{} more not shown; raise --limit or lower --depth]", items.len() - limit));
    }
    doc.finish()
}

/// A structural diff, with its impact when one is given.
pub fn diff(diff: &SpecDiff, impact: Option<&Impact>, from: &str, to: &str, format: Format, detail: bool) -> String {
    if format == Format::Json {
        return pretty(&json!({"from": from, "to": to, "diff": diff, "impact": impact}));
    }
    let mut doc = Doc::new(format);
    doc.heading(1, &format!("Specification changes: {from} → {to}"));
    if diff.is_empty() {
        doc.line(&format!("No semantic changes ({} declarations compared).", diff.unchanged));
    } else {
        doc.line(&format!(
            "{} added, {} removed, {} modified, {} affected through other declarations; {} unchanged.",
            diff.count(Status::Added),
            diff.count(Status::Removed),
            diff.count(Status::Modified),
            diff.count(Status::Affected),
            diff.unchanged
        ));
    }
    for status in [Status::Modified, Status::Added, Status::Removed, Status::Affected] {
        let changes: Vec<_> = diff.changes.iter().filter(|c| c.status == status).collect();
        if changes.is_empty() {
            continue;
        }
        doc.heading(2, &title_case(status.as_str()));
        for change in changes {
            let mut line = doc.code(&change.key);
            if let Some(other) = &change.possible_rename {
                line.push_str(&format!(" — same content as {} (possibly renamed; identity is not assumed)", doc.code(other)));
            }
            doc.item(&line);
            for header in &change.header {
                doc.item_at(1, &format!("{} changed: {} → {}", header.field, header.before, header.after));
            }
            for property in &change.declared {
                doc.item_at(1, &property_change(property, detail, false));
            }
            if change.status == Status::Affected || detail {
                for property in &change.resolved {
                    if change.status == Status::Modified && property.from.is_none() {
                        continue;
                    }
                    doc.item_at(1, &format!("resolved {}", property_change(property, detail, true)));
                }
            }
            for relation in &change.relations_added {
                doc.item_at(1, &format!("new dependency: {relation}"));
            }
            for relation in &change.relations_removed {
                doc.item_at(1, &format!("dependency removed: {relation}"));
            }
        }
    }
    if let Some(impact) = impact {
        let indirect: Vec<_> = impact.affected.iter().filter(|a| !a.direct).collect();
        doc.heading(2, "Impact");
        if indirect.is_empty() {
            doc.line("No other declaration depends on the changed declarations.");
        }
        for affected in indirect {
            let state = if affected.resolved_changed {
                if affected.changed_properties.is_empty() {
                    "resolved value changed".to_string()
                } else {
                    format!("resolved properties changed: {}", affected.changed_properties.join(", "))
                }
            } else {
                "resolved value unchanged; relationship only".to_string()
            };
            doc.item(&format!("{}: {state}", doc.code(&affected.key)));
            doc.item_at(1, &format!("because {}", affected.because.join(", which ")));
        }
        if !impact.uncertain.is_empty() {
            doc.heading(3, "Uncertain relationships");
            for problem in &impact.uncertain {
                doc.item(problem);
            }
        }
        doc.blank();
        doc.line("Impact follows declared relationships only (inheritance, constraints, reads, references, embeds). Relationships stated only in prose are not visible to it.");
    }
    doc.finish()
}

fn property_change(change: &piton_query::diff::PropertyChange, detail: bool, resolved: bool) -> String {
    let verb = match change.kind {
        Kind::Added => "added",
        Kind::Removed => "removed",
        Kind::Changed => "changed",
    };
    let mut out = format!("`{}` {verb} ({})", change.name, change.aspect);
    if let Some(from) = &change.from {
        out.push_str(&format!(" via {}", short(from)));
    } else if resolved {
        out.push_str(" here");
    }
    if detail {
        if let Some(before) = &change.before {
            out.push_str(&format!("\nbefore: {}", compact(before)));
        }
        if let Some(after) = &change.after {
            out.push_str(&format!("\nafter:  {}", compact(after)));
        }
    }
    out
}

/// A canonical value as one short line.
pub fn compact(value: &serde_json::Value) -> String {
    let text = match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Object(map) if map.len() == 1 && map.contains_key("value") => compact(&map["value"]),
        serde_json::Value::Object(map) if map.len() == 1 && map.contains_key("prose") => compact(&map["prose"]),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    if text.chars().count() > 400 {
        format!("{}…", text.chars().take(400).collect::<String>())
    } else {
        text
    }
}

pub fn title_case(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default() + "\n"
}
