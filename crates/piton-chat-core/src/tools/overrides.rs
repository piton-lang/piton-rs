//! The text of the tool definitions.
//!
//! A profile can replace the description of a tool or of a parameter. It
//! can also select the reference text, which is the text before the
//! redesign. `reference.json` keeps it. An override changes only text. It
//! cannot add or remove a tool or a parameter, or change a schema. It
//! cannot change what a tool can do. The permissions check each call.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::profile::Harness;
use crate::provider::ToolSpec;

/// The tool descriptions before the redesign, by tool name: the tool
/// description and the parameter descriptions.
const REFERENCE: &str = include_str!("reference.json");

fn reference() -> BTreeMap<String, (String, BTreeMap<String, String>)> {
    serde_json::from_str(REFERENCE).unwrap_or_default()
}

/// Checks the overrides of a profile against the tools.
pub fn validate(registry: &super::Registry, harness: &Harness) -> Result<(), String> {
    let specs = registry.specs();
    let mut problems = Vec::new();
    for name in harness.tool_descriptions.keys() {
        if !specs.iter().any(|s| &s.name == name) {
            problems.push(format!("tool_descriptions names `{name}`, which is not a tool of this session"));
        }
    }
    for key in harness.parameter_descriptions.keys() {
        let Some((tool, parameter)) = key.split_once('.') else {
            problems.push(format!("parameter_descriptions key `{key}` is not `tool.parameter`"));
            continue;
        };
        let Some(spec) = specs.iter().find(|s| s.name == tool) else {
            problems.push(format!("parameter_descriptions names `{tool}`, which is not a tool of this session"));
            continue;
        };
        if spec.schema.get("properties").and_then(|p| p.get(parameter)).is_none() {
            problems.push(format!("parameter_descriptions names `{key}`, but {tool} has no parameter `{parameter}`"));
        }
    }
    for (name, text) in &harness.tool_descriptions {
        if text.trim().is_empty() {
            problems.push(format!("the description of `{name}` is empty"));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("profile {}: {}", harness.name, problems.join("; ")))
    }
}

/// The tool definitions with the text of the profile.
pub fn apply(mut specs: Vec<ToolSpec>, harness: &Harness) -> Vec<ToolSpec> {
    let reference = if harness.reference_tools { Some(reference()) } else { None };
    for spec in &mut specs {
        if let Some((description, parameters)) = reference.as_ref().and_then(|r| r.get(&spec.name)) {
            spec.description = description.clone();
            for (parameter, text) in parameters {
                set_parameter(&mut spec.schema, parameter, text);
            }
        }
        if let Some(text) = harness.tool_descriptions.get(&spec.name) {
            spec.description = text.clone();
        }
        let prefix = format!("{}.", spec.name);
        for (key, text) in &harness.parameter_descriptions {
            if let Some(parameter) = key.strip_prefix(&prefix) {
                set_parameter(&mut spec.schema, parameter, text);
            }
        }
    }
    specs
}

fn set_parameter(schema: &mut Value, parameter: &str, text: &str) {
    if let Some(property) = schema.get_mut("properties").and_then(|p| p.get_mut(parameter)).and_then(Value::as_object_mut) {
        property.insert("description".into(), Value::String(text.to_string()));
    }
}

/// The current text in the reference format, to make `reference.json`.
pub fn snapshot(specs: &[ToolSpec]) -> Value {
    let mut out = serde_json::Map::new();
    for spec in specs {
        let mut parameters = serde_json::Map::new();
        if let Some(properties) = spec.schema.get("properties").and_then(Value::as_object) {
            for (name, property) in properties {
                if let Some(text) = property.get("description").and_then(Value::as_str) {
                    parameters.insert(name.clone(), Value::String(text.to_string()));
                }
            }
        }
        out.insert(spec.name.clone(), serde_json::json!([spec.description, parameters]));
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `reference.json` from the current text when
    /// `PITON_CHAT_WRITE_REFERENCE` is set. Run it only to replace the
    /// reference on purpose.
    #[test]
    fn reference_wording() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ctx = crate::tools::ToolContext::new(&root);
        let registry = crate::tools::Registry::builtin(&ctx);
        if std::env::var_os("PITON_CHAT_WRITE_REFERENCE").is_some() {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tools/reference.json");
            std::fs::write(path, serde_json::to_string_pretty(&snapshot(&registry.specs())).unwrap() + "\n").unwrap();
            return;
        }
        let harness = Harness { reference_tools: true, ..Harness::default() };
        let specs = apply(registry.specs(), &harness);
        let read = specs.iter().find(|s| s.name == "read").unwrap();
        assert!(reference().contains_key("read"));
        assert_eq!(read.description, reference()["read"].0);
        let current = registry.specs();
        assert_eq!(specs.len(), current.len(), "an override never adds or removes a tool");
        for (a, b) in specs.iter().zip(&current) {
            let keys = |s: &ToolSpec| s.schema.get("properties").and_then(Value::as_object).map(|p| p.keys().cloned().collect::<Vec<_>>());
            assert_eq!(keys(a), keys(b), "an override never changes a schema");
            assert_eq!(a.schema.get("required"), b.schema.get("required"));
        }
    }
}
