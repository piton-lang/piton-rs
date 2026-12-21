//! Changes to the user configuration file.
//!
//! The settings view and the "allow from now on" answer change the user
//! file. A change keeps the comments and the order of the file. It edits
//! the TOML document, not a copy that serde wrote. Before the new text
//! replaces the file, it must parse as a user configuration. The write
//! goes through a staging file, so a failure never leaves half a file.
//! The file keeps mode 0600 on Unix.

use std::path::Path;

use toml_edit::{value, Array, DocumentMut, Item, Table, Value};

/// A value for a setting.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Text(String),
    Number(f64),
    Integer(i64),
    Bool(bool),
    List(Vec<String>),
    /// Remove the key, so the default applies again.
    Unset,
}

fn load(path: &Path) -> Result<DocumentMut, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    text.parse::<DocumentMut>().map_err(|error| format!("{} is not valid TOML: {error}", path.display()))
}

fn store(path: &Path, document: &DocumentMut) -> Result<(), String> {
    let text = document.to_string();
    // The new text must be a valid user configuration.
    toml::from_str::<crate::config::UserFile>(&text).map_err(|error| format!("the change makes the configuration invalid: {error}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let staging = path.with_extension(format!("toml.piton-{}", std::process::id()));
    std::fs::write(&staging, &text).map_err(|error| format!("cannot write {}: {error}", staging.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&staging, path).map_err(|error| {
        let _ = std::fs::remove_file(&staging);
        format!("cannot replace {}: {error}", path.display())
    })
}

/// The table at `keys`, made if it is not there.
fn table<'a>(document: &'a mut DocumentMut, keys: &[&str]) -> Result<&'a mut Table, String> {
    let mut current = document.as_table_mut();
    for key in keys {
        let entry = current.entry(key).or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        });
        current = entry.as_table_mut().ok_or_else(|| format!("`{key}` in the configuration is not a table"))?;
    }
    Ok(current)
}

/// Puts a value at a key. The comments around an existing value stay.
fn put(table: &mut Table, key: &str, item: Item) {
    match (table.get_mut(key).and_then(Item::as_value_mut), item) {
        (Some(current), Item::Value(mut new)) => {
            *new.decor_mut() = current.decor().clone();
            *current = new;
        }
        (_, item) => {
            table.insert(key, item);
        }
    }
}

/// Sets a setting, such as `limits.keep_turns` or `appearance.theme`.
pub fn set(path: &Path, key: &str, setting: Setting) -> Result<(), String> {
    let mut document = load(path)?;
    let parts: Vec<&str> = key.split('.').collect();
    let (last, parents) = parts.split_last().ok_or("an empty key")?;
    let table = table(&mut document, parents)?;
    match setting {
        Setting::Unset => {
            table.remove(last);
        }
        Setting::Text(text) => put(table, last, value(text)),
        Setting::Number(number) => put(table, last, value(number)),
        Setting::Integer(number) => put(table, last, value(number)),
        Setting::Bool(flag) => put(table, last, value(flag)),
        Setting::List(items) => {
            let mut array = Array::new();
            for item in items {
                array.push(item);
            }
            put(table, last, Item::Value(Value::Array(array)));
        }
    }
    store(path, &document)
}

/// Adds a text to a list setting, such as `permissions.allow_commands`,
/// if it is not there.
pub fn add_to_list(path: &Path, key: &str, item: &str) -> Result<bool, String> {
    let mut document = load(path)?;
    let parts: Vec<&str> = key.split('.').collect();
    let (last, parents) = parts.split_last().ok_or("an empty key")?;
    let table = table(&mut document, parents)?;
    let entry = table.entry(last).or_insert_with(|| Item::Value(Value::Array(Array::new())));
    let array = entry.as_array_mut().ok_or_else(|| format!("`{key}` in the configuration is not a list"))?;
    if array.iter().any(|v| v.as_str() == Some(item)) {
        return Ok(false);
    }
    array.push(item);
    store(path, &document)?;
    Ok(true)
}

/// A JSON value as a TOML value. An object becomes an inline table.
/// `null` has no TOML form.
fn toml_value(json: &serde_json::Value) -> Option<Value> {
    Some(match json {
        serde_json::Value::Null => return None,
        serde_json::Value::Bool(flag) => Value::from(*flag),
        serde_json::Value::Number(number) => match number.as_i64() {
            Some(integer) => Value::from(integer),
            None => Value::from(number.as_f64()?),
        },
        serde_json::Value::String(text) => Value::from(text.as_str()),
        serde_json::Value::Array(items) => {
            let mut array = Array::new();
            for item in items.iter().filter_map(toml_value) {
                array.push(item);
            }
            Value::Array(array)
        }
        serde_json::Value::Object(map) => {
            let mut table = toml_edit::InlineTable::new();
            for (key, item) in map {
                if let Some(item) = toml_value(item) {
                    table.insert(key, item);
                }
            }
            Value::InlineTable(table)
        }
    })
}

/// Replaces the table at `key`, such as `models.coder`, with the fields in
/// their order. A field with a `null` value is left out. The comment above
/// the table stays.
pub fn replace_table(path: &Path, key: &str, fields: &[(&str, serde_json::Value)]) -> Result<(), String> {
    let mut document = load(path)?;
    let parts: Vec<&str> = key.split('.').collect();
    let (last, parents) = parts.split_last().ok_or("an empty key")?;
    let parent = table(&mut document, parents)?;
    let mut new = Table::new();
    if let Some(old) = parent.get(last).and_then(Item::as_table) {
        *new.decor_mut() = old.decor().clone();
    }
    for (name, json) in fields {
        if let Some(item) = toml_value(json) {
            new.insert(name, Item::Value(item));
        }
    }
    parent.insert(last, Item::Table(new));
    store(path, &document)
}

/// Removes the entry at `key`. Returns false when there was none.
pub fn remove(path: &Path, key: &str) -> Result<bool, String> {
    let mut document = load(path)?;
    let parts: Vec<&str> = key.split('.').collect();
    let (last, parents) = parts.split_last().ok_or("an empty key")?;
    let parent = table(&mut document, parents)?;
    if parent.remove(last).is_none() {
        return Ok(false);
    }
    store(path, &document)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_comments_and_validates() {
        let dir = std::env::temp_dir().join(format!("piton-chat-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chat.toml");
        std::fs::write(&path, "# My settings\nmodel = \"opus\" # the usual one\n\n[limits]\n# Many turns.\nkeep_turns = 50\n").unwrap();
        set(&path, "limits.keep_turns", Setting::Integer(80)).unwrap();
        set(&path, "appearance.theme", Setting::Text("light".into())).unwrap();
        let fields = [
            ("provider", serde_json::json!("local")),
            ("id", serde_json::json!("coder-1")),
            ("pricing", serde_json::json!({"input": 0.5, "output": 1.0})),
            ("temperature", serde_json::Value::Null),
        ];
        replace_table(&path, "models.coder", &fields).unwrap();
        let user: crate::config::UserFile = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(user.models["coder"].pricing.map(|p| p.output), Some(1.0));
        assert!(remove(&path, "models.coder").unwrap());
        assert!(!remove(&path, "models.coder").unwrap());
        assert!(add_to_list(&path, "permissions.allow_commands", "cargo test").unwrap());
        assert!(!add_to_list(&path, "permissions.allow_commands", "cargo test").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# My settings") && text.contains("# the usual one") && text.contains("# Many turns."), "{text}");
        assert!(text.contains("keep_turns = 80"), "{text}");
        assert!(text.contains("allow_commands = [\"cargo test\"]"), "{text}");
        let error = set(&path, "limits.keep_turns", Setting::Text("many".into())).unwrap_err();
        assert!(error.contains("invalid"), "{error}");
        assert!(std::fs::read_to_string(&path).unwrap().contains("keep_turns = 80"), "a refused change writes nothing");
    }
}
