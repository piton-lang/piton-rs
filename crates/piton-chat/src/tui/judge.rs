//! `/judge`: the decision model for imports and for the requests of the user.
//!
//! A change goes to the user file and applies at once. Then one harmless text
//! goes to the service, so the user reads whether it works.

// piton: DecisionModel.interface

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::overlay::{Field, FieldKind, Form, Overlay, Purpose};
use super::{App, Background};
use piton_chat_core::credentials::{self, Target};
use piton_chat_core::import::judge::{JudgeConfig, CREDENTIAL, HOSTED, OPENROUTER};
use piton_chat_core::settings::{self, Setting};

const OFF: &str = "off";
const OTHER: &str = "other";

/// The choice of the dialog that a configuration stands for.
fn service(config: &JudgeConfig) -> &'static str {
    match config.address().as_deref() {
        None => OFF,
        Some(HOSTED) => HOSTED,
        Some(OPENROUTER) => OPENROUTER,
        Some(_) => OTHER,
    }
}

/// The dialog. `key` tells which key is in use, with only its end.
fn form(config: &JudgeConfig, key: Option<String>, stores: Vec<(String, String)>, back: Option<PathBuf>) -> Form {
    let services = [(OFF, "Off"), (OPENROUTER, "Jev through OpenRouter"), (HOSTED, "Jev from TypeSafe"), (OTHER, "Another server, such as a local Kev")];
    let chosen = service(config);
    let fields = vec![
        Field::text("service", "Service", chosen, "←→ chooses the service.").kind(FieldKind::Choice(services.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect())),
        Field::text("key", "API key", "", "It goes only to the service, and never shows in logs or sessions.").kind(FieldKind::Masked).empty(if key.is_some() { "empty keeps the key in use" } else { "a local server needs none" }),
        Field::text("store", "Keep it in", stores[0].0.clone(), "←→ chooses where a new key stays.").kind(FieldKind::Choice(stores)),
        Field::text("url", "Address", if chosen == OTHER { config.address().unwrap_or_default() } else { String::new() }, "Only for another server, such as http://localhost:8000.").empty("known for a hosted service"),
        Field::text("model", "Model", config.model.clone().unwrap_or_default(), "Empty uses the newest one of the service.").empty("the default of the service"),
    ];
    let mut form = Form::new("Decision model", Purpose::Judge(back), fields);
    form.intro = format!(
        "A decision model is a small model that only advises. It writes no text.\nYour requests: it tells the author which of your requirements the specification seems to miss. Your messages and the specification go to the service.\nImports: it sorts the texts of the code that the specification does not have. These texts, their lines of code and passages of the specification go to the service.\n{}",
        key.map(|k| format!("Key in use: {k}.")).unwrap_or_else(|| "OPENROUTER_API_KEY or TYPESAFE_API_KEY in the environment also works.".into())
    );
    form
}

/// The configuration that the values of the dialog ask for, or the field with
/// a problem and the reason.
fn wanted(values: &BTreeMap<String, String>, before: &JudgeConfig) -> Result<Option<JudgeConfig>, (&'static str, String)> {
    let value = |key: &str| values.get(key).map(String::as_str).unwrap_or("").trim().to_string();
    let url = match value("service").as_str() {
        OFF => return Ok(None),
        OTHER => {
            let url = value("url").trim_end_matches('/').to_string();
            if !url::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some()) {
                return Err(("url", "enter an http or https address".into()));
            }
            url
        }
        known => known.to_string(),
    };
    if value("key").chars().any(char::is_whitespace) {
        return Err(("key", "enter the key without spaces".into()));
    }
    // The variable of the user belongs to the address that it was set for.
    let api_key_env = before.api_key_env.clone().filter(|_| before.address().as_deref() == Some(url.as_str()));
    let model = Some(value("model")).filter(|m| !m.is_empty() && (before.address().as_deref() == Some(url.as_str()) || before.model.as_deref() != Some(m.as_str())));
    Ok(Some(JudgeConfig { url: Some(url), model, api_key_env }))
}

impl App {
    pub(super) fn judge_command(&mut self, rest: &str) {
        match rest {
            "" => self.open_judge(None),
            "test" => self.test_judge(),
            "off" => self.store_judge(None),
            "key remove" => {
                let path = self.shared.config.user_path.clone();
                match credentials::remove(CREDENTIAL).and_then(|_| settings::remove(&path, &format!("credentials.{CREDENTIAL}"))) {
                    Ok(_) => {
                        self.reload_web();
                        self.info("  Removed the stored key of the decision model.");
                    }
                    Err(error) => self.error(format!("  {error}")),
                }
            }
            _ => self.error("  Use /judge, /judge test, /judge off or /judge key remove."),
        }
    }

    /// Opens the dialog. `back` is the project whose import preview opened it.
    pub(super) fn open_judge(&mut self, back: Option<PathBuf>) {
        let mut stores = Vec::new();
        if credentials::keyring_available() {
            stores.push(("keyring".to_string(), "system keyring (encrypted, recommended)".to_string()));
        }
        stores.push(("session".into(), "this session only (in memory)".into()));
        stores.push(("file".into(), "credential file (plain text)".into()));
        let key = self.shared.config.judge_key().map(|k| format!("{} ({})", credentials::masked(&k.key), k.source.label()));
        self.dialogs.overlay = Some(Overlay::Form(form(&self.shared.config.judge, key, stores, back)));
    }

    pub(super) fn save_judge(&mut self, back: Option<PathBuf>, values: BTreeMap<String, String>) {
        let config = match wanted(&values, &self.shared.config.judge) {
            Ok(config) => config,
            Err((field, why)) => return self.dialogs.fail_form(field, why),
        };
        let key = values.get("key").map(String::as_str).unwrap_or("").to_string();
        if let Some(config) = &config {
            let store = self.shared.config.credential_stores.get(CREDENTIAL).copied();
            if key.is_empty() && config.hosted() && config.key(store).is_none() {
                return self.dialogs.fail_form("key", "this service needs a key".into());
            }
            if !key.is_empty() {
                let (target, name) = match values.get("store").map(String::as_str) {
                    Some("keyring") => (Target::Keyring, Some("keyring")),
                    Some("file") => (Target::File, Some("file")),
                    _ => (Target::Session, None),
                };
                let path = self.shared.config.user_path.clone();
                let saved = credentials::replace(CREDENTIAL, &config.credential(), &key, target).and_then(|warning| match name {
                    Some(name) => settings::set(&path, &format!("credentials.{CREDENTIAL}"), Setting::Text(name.into())).map(|_| warning),
                    None => Ok(warning),
                });
                match saved {
                    Err(error) => return self.dialogs.fail_form("store", format!("the key was not saved: {error}")),
                    Ok(Some(warning)) => self.say(format!("  {warning}"), super::Level::Warning),
                    Ok(None) => {}
                }
            }
        }
        let on = config.is_some();
        self.dialogs.overlay = None;
        self.store_judge(config);
        if on {
            self.test_judge();
        }
        if let Some(root) = back {
            self.preview_import(root);
        }
    }

    /// Writes the configuration and gives it to the running session.
    fn store_judge(&mut self, config: Option<JudgeConfig>) {
        let path = self.shared.config.user_path.clone();
        let result = match &config {
            Some(c) => settings::replace_table(&path, "judge", &[("url", c.url.clone().into()), ("model", c.model.clone().into()), ("api_key_env", c.api_key_env.clone().into())]),
            None => settings::remove(&path, "judge").map(|_| ()),
        };
        match result {
            Ok(()) => {
                self.reload_web();
                self.info(match config.and_then(|c| c.url) {
                    Some(url) => format!("  The decision model at {url} is on for your requests and for imports."),
                    None => "  The decision model is off. A stored key stays; /judge key remove deletes it.".into(),
                });
            }
            Err(error) => self.error(format!("  The setting was not saved: {error}")),
        }
    }

    /// Sends one text that says nothing about the project.
    fn test_judge(&mut self) {
        let Some(judge) = self.shared.ctx.import.judge.lock().unwrap().clone() else {
            return self.info("  No decision model is set. /judge sets one.");
        };
        let sender = self.channels.background.clone();
        tokio::spawn(async move {
            let result = judge.test().await.map_err(|why| format!("  The decision model at {} did not answer: {why}. Piton Chat works without it.", judge.url));
            let _ = sender.send(Background::Text("Decision model".into(), result));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(items: &[(&str, &str)]) -> BTreeMap<String, String> {
        items.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn the_dialog_gives_a_configuration() {
        let before = JudgeConfig { url: Some(format!("{OPENROUTER}/")), model: Some("mine".into()), api_key_env: Some("MY_KEY".into()) };
        assert_eq!((service(&before), service(&JudgeConfig::default())), (OPENROUTER, OFF));
        assert_eq!(wanted(&values(&[("service", OFF)]), &before).unwrap(), None);
        let same = wanted(&values(&[("service", OPENROUTER), ("model", "mine")]), &before).unwrap().unwrap();
        assert_eq!((same.model.as_deref(), same.api_key_env.as_deref()), (Some("mine"), Some("MY_KEY")));
        // The model and the key variable do not follow to another service.
        let moved = wanted(&values(&[("service", HOSTED), ("model", "mine")]), &before).unwrap().unwrap();
        assert_eq!((moved.model, moved.api_key_env), (None, None));
        assert_eq!(wanted(&values(&[("service", OTHER), ("url", "localhost")]), &before).unwrap_err().0, "url");
        assert_eq!(wanted(&values(&[("service", OTHER), ("url", "http://localhost:8000/")]), &before).unwrap().unwrap().url.as_deref(), Some("http://localhost:8000"));
        assert_eq!(wanted(&values(&[("service", HOSTED), ("key", "a b")]), &before).unwrap_err().0, "key");
        let shown = form(&before, Some("••••3f9a".into()), vec![("session".into(), "session".into())], None);
        assert!(shown.intro.contains("••••3f9a") && shown.fields.iter().find(|f| f.key == "key").unwrap().value.is_empty());
    }
}
