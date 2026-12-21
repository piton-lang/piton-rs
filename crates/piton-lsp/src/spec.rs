//! Requests for semantic queries. They use the same query core as
//! `piton query` and the MCP server, on the compilation of the editor. Thus
//! they also see buffers that the user did not save.
//!
//! Each request takes either `target` (a name or a key) or `uri` and
//! `position` (the name at the cursor):
//!
//! - `piton/query` gives Markdown: the resolved properties with provenance,
//!   and the explanation when `explain` is true;
//! - `piton/related` gives the dependencies or dependents with locations;
//! - `piton/associations` gives the associated files of a declaration, or
//!   with only `uri` of a source file, the declarations that name it.

use piton_compile::slice::Entity;
use piton_dev::{associations, doc::Format, render};
use piton_query::{Decl, Lookup, Model};
use serde_json::{json, Value};
use tower_lsp::lsp_types::{Position, Url};

use crate::convert::{path_to_url, span_to_range, url_to_path};
use piton_query::index::Target;
use crate::world::World;

fn entity(world: &World, model: &Model<'_>, params: &Value) -> Result<Entity, String> {
    if let Some(target) = params.get("target").and_then(Value::as_str) {
        return match model.lookup(target) {
            Lookup::Found(entity) => Ok(entity),
            Lookup::Ambiguous(found) => Err(format!(
                "`{target}` is ambiguous: {}",
                found.iter().map(|e| model.entity_key(e)).collect::<Vec<_>>().join(", ")
            )),
            Lookup::NotFound(_) => Err(format!("no declaration `{target}`")),
        };
    }
    let uri: Url = params
        .get("uri")
        .and_then(Value::as_str)
        .and_then(|text| Url::parse(text).ok())
        .ok_or("give `target`, or `uri` and `position`")?;
    let position: Position = params
        .get("position")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .ok_or("give `position` with `uri`")?;
    match crate::features::target_at(world, &uri, position) {
        Some(Target::Anchor(anchor)) => Ok(Entity::Anchor(anchor)),
        Some(Target::Property(anchor, name)) => Ok(Entity::Property(anchor, name)),
        Some(Target::Key(anchor, path)) => Ok(Entity::Property(anchor, path[0].clone())),
        Some(Target::Variable(variable)) => Ok(Entity::Variable(variable)),
        Some(Target::Keyword(_, Some(anchor))) => Ok(Entity::Anchor(anchor)),
        _ => Err("no declaration at this position".into()),
    }
}

/// The location of a declaration as an LSP location.
fn location(world: &World, model: &Model<'_>, decl: Decl) -> Value {
    let compilation = model.compilation;
    let (module, span) = match decl {
        Decl::Anchor(anchor) => {
            let def = compilation.store().anchor(anchor);
            (def.module, def.name_span)
        }
        Decl::Variable(variable) => {
            let def = compilation.store().variable(variable);
            (def.module, def.name_span)
        }
    };
    let path = &compilation.graph().get(module).path;
    let text = world.source(path).unwrap_or_else(|| compilation.graph().get(module).source.to_string());
    match path_to_url(path) {
        Some(uri) => json!({"uri": uri, "range": span_to_range(&text, span)}),
        None => Value::Null,
    }
}

fn failed(message: String) -> Value {
    json!({"error": message})
}

// piton: Lsp.features.specificationQueries
// piton: Lsp.features.provenanceInspection
pub fn query(world: &World, params: &Value) -> Value {
    let Some(compilation) = world.compilation.as_ref() else {
        return failed("the project did not compile yet".into());
    };
    let model = world.model(compilation);
    let entity = match entity(world, &model, params) {
        Ok(entity) => entity,
        Err(message) => return failed(message),
    };
    let show = render::Show {
        resolved: params.get("resolved").and_then(Value::as_bool).unwrap_or(true),
        explain: params.get("explain").and_then(Value::as_bool).unwrap_or(false),
        compiled: false,
    };
    let found = match Decl::of(&entity) {
        Decl::Anchor(anchor) => associations::of_anchor(&model, anchor, &world.root, None),
        _ => Vec::new(),
    };
    json!({
        "key": model.entity_key(&entity),
        "markdown": render::declaration(&model, &entity, show, &found, Format::Markdown),
        "location": location(world, &model, Decl::of(&entity)),
    })
}

// piton: Lsp.features.specificationQueries
pub fn related(world: &World, params: &Value) -> Value {
    let Some(compilation) = world.compilation.as_ref() else {
        return failed("the project did not compile yet".into());
    };
    let model = world.model(compilation);
    let entity = match entity(world, &model, params) {
        Ok(entity) => entity,
        Err(message) => return failed(message),
    };
    let reverse = params.get("direction").and_then(Value::as_str) != Some("dependencies");
    let depth = params.get("depth").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let items: Vec<Value> = model
        .graph()
        .walk(&model, Decl::of(&entity), depth, None, reverse)
        .into_iter()
        .map(|reached| {
            let location = model.decl_by_key(&reached.key).map(|decl| location(world, &model, decl)).unwrap_or(Value::Null);
            json!({"key": reached.key, "name": reached.name, "depth": reached.depth, "path": reached.path, "location": location})
        })
        .collect();
    json!({"key": model.entity_key(&entity), "items": items})
}

// piton: Lsp.features.specificationQueries
// piton: Associations.navigation
pub fn associations(world: &World, params: &Value) -> Value {
    let Some(compilation) = world.compilation.as_ref() else {
        return failed("the project did not compile yet".into());
    };
    let model = world.model(compilation);
    let root = &world.root;
    // Only a URI of a file that is not Piton: the declarations that name it.
    let source_file = params.get("position").is_none() && params.get("target").is_none();
    if source_file {
        let Some(path) = params.get("uri").and_then(Value::as_str).and_then(|t| Url::parse(t).ok()).and_then(|u| url_to_path(&u)) else {
            return failed("give `uri`".into());
        };
        let relative = piton_source::relative(root, &path);
        let items: Vec<Value> = associations::of_file(&model, root, &relative)
            .into_iter()
            .map(|(key, association)| {
                let location = model.decl_by_key(&key).map(|decl| location(world, &model, decl)).unwrap_or(Value::Null);
                json!({"key": key, "association": association, "location": location})
            })
            .collect();
        return json!({"file": relative, "declarations": items});
    }
    let entity = match entity(world, &model, params) {
        Ok(entity) => entity,
        Err(message) => return failed(message),
    };
    let Decl::Anchor(anchor) = Decl::of(&entity) else {
        return json!({"key": model.entity_key(&entity), "associations": []});
    };
    let index = piton_source::index::Index::new(root);
    let items: Vec<Value> = associations::of_anchor(&model, anchor, root, Some(&index))
        .into_iter()
        .map(|association| {
            let path = root.join(&association.path);
            let line = association.symbol_lines.map(|(first, _)| first.saturating_sub(1)).unwrap_or(0) as u32;
            let uri = path_to_url(&path);
            json!({
                "association": association,
                "uri": uri,
                "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 0}},
            })
        })
        .collect();
    json!({"key": model.entity_key(&entity), "associations": items})
}
