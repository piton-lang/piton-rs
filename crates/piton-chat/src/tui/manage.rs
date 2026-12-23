//! Providers, keys and models: `/providers`, `/models`, the first run, and
//! the setup of a model that has no key.
//!
//! The views read a copy of the configuration that the application keeps,
//! not the agent. Thus they work during a turn. Each change goes to the
//! user file through [`piton_chat_core::settings`], and then the configuration loads
//! again. The agent gets the new configuration when no turn runs, so a
//! change never touches a request in progress.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};

use super::overlay::{Busy, Confirm, Entry, Extra, Field, FieldKind, Form, Outcome, Overlay, Picker, Purpose};
use super::{App, Done};
use piton_chat_core::config::{Config, ModelConfig, Pricing, ProviderConfig};
use piton_chat_core::credentials::{self, Target};
use piton_chat_core::probe::Discovered;
use piton_chat_core::settings::{self, Setting};

/// A guided sequence of steps.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Flow {
    #[default]
    None,
    /// The first run: a provider, a key, a test and a model.
    Onboarding,
    /// A new provider from `/providers`.
    AddProvider,
    /// The setup of the key of a model that the user chose in `/model`.
    Resolve(String),
}

/// The result of the last connection test of a provider.
#[derive(Debug, Clone)]
pub enum ProbeState {
    Testing,
    Connected(usize),
    Failed(String),
}

#[derive(Default)]
pub struct Manage {
    pub flow: Flow,
    pub status: BTreeMap<String, ProbeState>,
    pub discovered: BTreeMap<String, Vec<Discovered>>,
    generation: u64,
    /// The probe whose result opens the next step: its number, and true
    /// when the next step is the list of models.
    waiting: Option<(u64, bool)>,
    /// A key that waits for the confirmation of the credential file.
    pending_key: Option<(String, String)>,
    /// A configuration change that waits for the end of the turn.
    pub pending_reload: bool,
    /// The model that the open model form edits.
    pub form_base: Option<ModelConfig>,
}

/// The presets of a new provider: the built-in providers, the clouds and
/// servers that need an address of the user, and a custom one.
fn presets() -> Vec<(&'static str, &'static str)> {
    vec![
        ("anthropic", "Claude models · API key from console.anthropic.com"),
        ("openai", "GPT models · API key from platform.openai.com"),
        ("deepseek", "DeepSeek models · API key from platform.deepseek.com"),
        ("gemini", "Gemini models · API key from aistudio.google.com"),
        ("xai", "Grok models · API key from console.x.ai"),
        ("moonshot", "Kimi models · API key from platform.moonshot.ai"),
        ("zai", "GLM models · API key from z.ai"),
        ("minimax", "MiniMax models · API key from platform.minimax.io"),
        ("mistral", "Mistral models · API key from console.mistral.ai"),
        ("qwen", "Qwen models · API key from Alibaba Cloud Model Studio"),
        ("groq", "Open models, served fast · API key from console.groq.com"),
        ("cerebras", "Open models, served fast · API key from cloud.cerebras.ai"),
        ("openrouter", "Many providers through one key · openrouter.ai"),
        ("bedrock", "Claude on Amazon Bedrock · a Bedrock API key"),
        ("foundry", "Claude on Microsoft Foundry · the key of a deployment"),
        ("ollama", "Local models on this computer · no key"),
        ("local", "LM Studio, llama.cpp or vLLM on this computer · no key"),
        ("custom", "Another server with the OpenAI or the Anthropic API"),
    ]
}

/// The word in the Foundry endpoint that the user replaces.
const RESOURCE: &str = "RESOURCE";

/// The settings that a preset starts from, and what the user checks in them.
fn template(preset: &str) -> (ProviderConfig, &'static str) {
    let entry = |protocol: &str, url: &str, env: &str| ProviderConfig { protocol: protocol.into(), base_url: url.into(), api_key_env: env.into(), headers: BTreeMap::new(), kind: None };
    match preset {
        "bedrock" => (
            entry("anthropic", "https://bedrock-mantle.us-east-1.api.aws/anthropic", "AWS_BEARER_TOKEN_BEDROCK"),
            "Check the endpoint: it names the AWS region, here us-east-1.",
        ),
        "foundry" => (
            entry("anthropic", "https://RESOURCE.services.ai.azure.com/anthropic", "ANTHROPIC_FOUNDRY_API_KEY"),
            "Write the name of your resource in place of RESOURCE. A model id is the name of its deployment.",
        ),
        "local" => (entry("openai", "http://localhost:1234/v1", ""), "The usual port of LM Studio is 1234, of llama.cpp 8080 and of vLLM 8000."),
        _ => match piton_chat_core::config::builtin_providers().remove(preset) {
            Some(provider) => (provider, ""),
            None => (entry("openai", "http://localhost:8080/v1", ""), ""),
        },
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn local(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or("");
    matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "0.0.0.0")
}

fn tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1000 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

fn number(values: &BTreeMap<String, String>, key: &str) -> Option<f64> {
    values.get(key).filter(|v| !v.is_empty()).and_then(|v| v.parse().ok())
}

/// One line about a model: id, context, reasoning and price. A value that
/// nobody knows shows as unknown.
pub fn model_detail(model: &ModelConfig) -> String {
    let mut parts = vec![model.id.clone()];
    if model.unknown.iter().any(|u| u == "context_window") {
        parts.push("context unknown".into());
    } else {
        parts.push(format!("{} context", tokens(model.context_window)));
    }
    if !model.reasoning.efforts.is_empty() {
        parts.push(format!("reasoning {}", model.reasoning.efforts.join("/")));
    }
    parts.push(match &model.pricing {
        Some(p) => format!("${}/${} per M", p.input, p.output),
        None => "price unknown".into(),
    });
    parts.join(" · ")
}

impl App {
    /// Reads the configuration again. The agent gets it now, or after the
    /// turn when a turn runs.
    pub(super) async fn apply_config(&mut self) {
        let root = piton_compile::paths::canonicalize(&self.shared.options.root).unwrap_or_else(|_| self.shared.options.root.clone());
        let overrides = piton_chat_core::config::Overrides { profile: Some(self.shared.config.harness.name.clone()) };
        match Config::load_with(&root, &overrides) {
            Ok(config) => self.shared.config = config,
            Err(error) => {
                self.error(format!("  The configuration has a problem, so nothing changed for this session: {error}"));
                return;
            }
        }
        if self.turn.busy.is_some() {
            // piton: Chat.interface
            // Limits and permissions apply at the next step of the
            // turn; the rest when the turn ends.
            self.shared.queue_change(piton_chat_core::live::Change::Settings(Box::new(self.shared.config.clone())));
            if !self.screens.manage.pending_reload {
                self.info("  Limits and permissions apply at the next step; other settings when this turn ends.");
            }
            self.screens.manage.pending_reload = true;
            return;
        }
        self.reload_agent().await;
    }

    /// Gives the agent the configuration of the user file, and keeps the
    /// session and the conversation.
    pub(super) async fn reload_agent(&mut self) {
        self.screens.manage.pending_reload = false;
        let (session, model, mode) = {
            let agent = self.agent.lock().await;
            (agent.session.as_ref().map(|s| s.id.clone()), agent.model_name.clone(), agent.policy.mode)
        };
        let mut options = self.shared.options.clone();
        options.profile = Some(self.shared.config.harness.name.clone());
        options.resume = session;
        options.model = Some(model).filter(|m| self.shared.config.models.contains_key(m));
        options.mode = Some(mode);
        options.force = true;
        self.replace_agent(options, true, true).await;
    }

    /// Starts the first run when no model can work.
    pub(super) fn maybe_onboard(&mut self, model_provider: &str) {
        if self.shared.options.demo || self.shared.config.has_credential(model_provider) {
            return;
        }
        self.screens.manage.flow = Flow::Onboarding;
        self.open_presets("Welcome to Piton Chat · choose a provider");
    }

    pub(super) fn open_presets(&mut self, title: &str) {
        let state = |name: &str| if self.shared.config.needs_key(name) && self.shared.config.has_credential(name) { " · key set" } else { "" };
        let mut entries: Vec<Entry> = presets()
            .into_iter()
            .map(|(name, detail)| Entry { key: name.into(), label: name.into(), detail: format!("{detail}{}", state(name)), group: "Presets".into(), ..Entry::default() })
            .collect();
        // In the first run, a provider that the user added before is a
        // choice too. Otherwise the list gives new providers only.
        if self.screens.manage.flow == Flow::Onboarding {
            let builtin = piton_chat_core::config::builtin_providers();
            for (name, provider) in self.shared.config.providers.iter().filter(|(n, _)| !builtin.contains_key(*n)) {
                entries.push(Entry { key: name.clone(), label: name.clone(), detail: format!("{}{}", provider.base_url, state(name)), group: "Your providers".into(), ..Entry::default() });
            }
        }
        let mut picker = Picker::new(title, Purpose::ProviderPreset, entries);
        picker.hint = if self.screens.manage.flow == Flow::Onboarding { "Esc skips the setup".into() } else { String::new() };
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    pub(super) fn open_providers(&mut self) {
        let config = &self.shared.config;
        let mut entries = vec![Entry { key: "@add".into(), label: "+ Add a provider".into(), detail: "a preset or a custom endpoint".into(), group: "Actions".into(), ..Entry::default() }];
        for name in config.providers.keys() {
            let key = if !config.needs_key(name) {
                "no key needed".to_string()
            } else {
                match config.credential(name) {
                    Some(found) => format!("key {} ({})", credentials::masked(&found.key), found.source.label()),
                    None => "no key: k adds one".to_string(),
                }
            };
            let mark = match self.screens.manage.status.get(name) {
                Some(ProbeState::Testing) => "…",
                Some(ProbeState::Connected(_)) => "✓",
                Some(ProbeState::Failed(_)) => "✗",
                None if config.has_credential(name) => "●",
                None => "○",
            };
            let state = match self.screens.manage.status.get(name) {
                Some(ProbeState::Testing) => "testing".to_string(),
                Some(ProbeState::Connected(n)) => format!("connected · {n} models"),
                Some(ProbeState::Failed(error)) => format!("failed: {error}"),
                None if !config.needs_key(name) => "no key needed · Enter edits".to_string(),
                None if config.has_credential(name) => format!("{key} · t tests"),
                None => "not set up · k adds a key".to_string(),
            };
            entries.push(Entry {
                key: name.clone(),
                label: format!("{mark} {name}"),
                detail: state,
                group: "Providers".into(),
                ..Entry::default()
            });
        }
        let mut picker = Picker::new("Model", Purpose::Providers, entries);
        picker.tabs = vec!["Models", "Providers"];
        picker.tab = 1;
        picker.selected = 1.min(picker.entries.len() - 1);
        picker.extras = vec![
            Extra { key: 'a', name: "add" },
            Extra { key: 'k', name: "key" },
            Extra { key: 't', name: "test" },
            Extra { key: 'm', name: "models" },
            Extra { key: 'x', name: "remove key" },
            Extra { key: 'd', name: "remove" },
        ];
        picker.hint = "Enter edits a provider · t lists its models; it sends no prompt".into();
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    /// True when the user file has the entry at `key`.
    fn user_has(&self, key: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(&self.shared.config.user_path) else { return false };
        let Ok(value) = text.parse::<toml::Table>() else { return false };
        let mut current = toml::Value::Table(value);
        for part in key.split('.') {
            match current.get(part) {
                Some(next) => current = next.clone(),
                None => return false,
            }
        }
        true
    }

    fn open_provider_form(&mut self, name: Option<&str>, preset: Option<&str>) {
        let existing = name.and_then(|n| self.shared.config.providers.get(n)).cloned();
        let (template, check) = existing.map(|provider| (provider, "")).unwrap_or_else(|| template(preset.unwrap_or("custom")));
        let needs = template.api_key_env.is_empty() && !name.is_some_and(|n| self.shared.config.needs_key(n));
        let headers = template.headers.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("; ");
        let mut fields = Vec::new();
        if name.is_none() {
            let suggested = match preset {
                Some("custom") | None => String::new(),
                Some(p) if self.shared.config.providers.contains_key(p) && self.screens.manage.flow == Flow::None => format!("{p}-2"),
                Some(p) => p.to_string(),
            };
            fields.push(Field::text("name", "Name", suggested, "The name in the model list: letters, digits, - and _.").required());
        }
        fields.push(
            Field::text("protocol", "Protocol", template.protocol.clone(), "OpenAI chat API: most providers and local servers. Responses API: OpenAI and xAI. Anthropic: the Messages API.").kind(FieldKind::Choice(vec![
                ("openai".into(), "OpenAI chat API".into()),
                ("openai-responses".into(), "OpenAI Responses API".into()),
                ("anthropic".into(), "Anthropic Messages API".into()),
            ])),
        );
        fields.push(Field::text("base_url", "Endpoint", template.base_url.clone(), "The base URL. OpenAI-compatible servers usually end in /v1.").required());
        fields.push(
            Field::text("key", "Key", if needs { "none" } else { "required" }, "A local server such as Ollama needs no key.").kind(FieldKind::Choice(vec![
                ("required".into(), "required".into()),
                ("none".into(), "no key (local server)".into()),
            ])),
        );
        fields.push(Field::text("api_key_env", "Key variable", template.api_key_env.clone(), "An environment variable that can hold the key. Optional: /providers can store the key."));
        fields.push(Field::text("headers", "Extra headers", headers, "Name: value; Other: value. Not for keys: the key step keeps those safe."));
        let title = match name {
            Some(n) => format!("Provider {n}"),
            None => "New provider".into(),
        };
        let mut form = Form::new(title, Purpose::ProviderForm(name.map(str::to_string)), fields);
        form.intro = check.into();
        if name.is_some() {
            form.intro = "A change of the endpoint removes the stored key, because a key goes only to the endpoint that it was stored for.".into();
        }
        self.dialogs.overlay = Some(Overlay::Form(form));
    }

    async fn save_provider(&mut self, original: Option<String>, values: BTreeMap<String, String>) {
        let name = original.clone().unwrap_or_else(|| values["name"].clone());
        let fail = |app: &mut App, key: &str, text: String| {
            if let Some(Overlay::Form(form)) = &mut app.dialogs.overlay {
                form.fail(Some(key), text);
            }
        };
        if !valid_name(&name) {
            return fail(self, "name", "use letters, digits, - and _ only".into());
        }
        if original.is_none() && self.shared.config.providers.contains_key(&name) && self.screens.manage.flow == Flow::None {
            return fail(self, "name", format!("a provider {name} exists; choose it in the list to edit it"));
        }
        let url = values["base_url"].trim_end_matches('/').to_string();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return fail(self, "base_url", "the endpoint must start with https:// or http://".into());
        }
        if url.contains(RESOURCE) {
            return fail(self, "base_url", format!("write the name of your Foundry resource in place of {RESOURCE}"));
        }
        let keyed = values["key"] == "required";
        if keyed && url.starts_with("http://") && !local(&url) {
            return fail(self, "base_url", "a key must not go over plain http to another computer; use https".into());
        }
        let mut headers = serde_json::Map::new();
        for part in values["headers"].split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let Some((key, value)) = part.split_once(':') else {
                return fail(self, "headers", format!("`{part}` is not `Name: value`"));
            };
            if key.trim().eq_ignore_ascii_case("authorization") || key.trim().to_ascii_lowercase().contains("key") {
                return fail(self, "headers", "keys go in the key step, not in a header".into());
            }
            headers.insert(key.trim().to_string(), json!(value.trim()));
        }
        let mut env = values["api_key_env"].clone();
        if keyed && env.is_empty() {
            env = format!("{}_API_KEY", name.to_ascii_uppercase().replace('-', "_"));
        }
        if !keyed {
            env.clear();
        }
        let old = self.shared.config.providers.get(&name).cloned();
        let kind = old.as_ref().and_then(|p| p.kind.clone());
        let fields = [
            ("protocol", json!(values["protocol"])),
            ("base_url", json!(url)),
            ("api_key_env", json!(env)),
            ("headers", if headers.is_empty() { Value::Null } else { Value::Object(headers) }),
            ("kind", kind.map(Value::String).unwrap_or(Value::Null)),
        ];
        let path = self.shared.config.user_path.clone();
        if let Err(error) = settings::replace_table(&path, &format!("providers.{name}"), &fields) {
            return fail(self, "name", error);
        }
        // A key belongs to its endpoint. A new endpoint needs the key again.
        if old.as_ref().is_some_and(|old| old.base_url.trim_end_matches('/') != url) {
            let _ = credentials::remove(&name);
            let _ = settings::remove(&path, &format!("credentials.{name}"));
            self.screens.manage.status.remove(&name);
        }
        self.dialogs.overlay = None;
        self.apply_config().await;
        self.info(format!("  Saved provider {name}."));
        if self.shared.config.needs_key(&name) && !self.shared.config.has_credential(&name) {
            self.open_key_form(&name);
        } else if self.screens.manage.flow != Flow::None {
            self.start_probe(&name, true);
        } else {
            self.open_providers();
        }
    }

    pub(super) fn open_key_form(&mut self, name: &str) {
        let Some(provider) = self.shared.config.providers.get(name).cloned() else { return };
        let env_set = !provider.api_key_env.is_empty() && std::env::var_os(&provider.api_key_env).is_some_and(|v| !v.is_empty());
        let mut stores = Vec::new();
        if credentials::keyring_available() {
            stores.push(("keyring".to_string(), "system keyring (encrypted, recommended)".to_string()));
        }
        stores.push(("session".into(), "this session only (in memory)".into()));
        stores.push(("file".into(), "credential file (plain text, asks first)".into()));
        if env_set {
            stores.push(("env".into(), format!("use {} (already set)", provider.api_key_env)));
        }
        let current = self.shared.config.credential(name);
        let default = match (&current, env_set) {
            (Some(found), _) if found.source == credentials::Source::File => "file",
            (Some(found), _) if found.source == credentials::Source::Session => "session",
            (_, true) if !self.shared.config.credential_stores.contains_key(name) => "env",
            _ if credentials::keyring_available() => "keyring",
            _ => "session",
        };
        let fields = vec![
            Field::text("key", "API key", "", &format!("Paste or type it. It goes only to {} and never shows in logs or sessions.", provider.base_url)).kind(FieldKind::Masked),
            Field::text("store", "Keep it in", default, "←→ chooses where the key stays.").kind(FieldKind::Choice(stores)),
        ];
        let mut form = Form::new(format!("Key for {name}"), Purpose::KeyForm(name.to_string()), fields);
        let mut intro = String::new();
        if let Some(found) = &current {
            intro.push_str(&format!("Current key: {} from the {}. A new key replaces it.\n", credentials::masked(&found.key), found.source.label()));
        }
        if !credentials::keyring_available() {
            intro.push_str("No system keyring answers here, so the key can stay for this session or in a file.\n");
        }
        intro.push_str(&format!("Endpoint: {}", provider.base_url));
        form.intro = intro;
        self.dialogs.overlay = Some(Overlay::Form(form));
    }

    async fn save_key(&mut self, name: String, values: BTreeMap<String, String>) {
        let Some(provider) = self.shared.config.providers.get(&name).cloned() else { return };
        let key = values["key"].clone();
        let store = values["store"].as_str();
        let fail = |app: &mut App, text: String| {
            if let Some(Overlay::Form(form)) = &mut app.dialogs.overlay {
                form.fail(Some("key"), text);
            }
        };
        if store != "env" && key.is_empty() {
            return fail(self, "enter the key, or choose the environment variable".into());
        }
        if key.chars().any(char::is_whitespace) {
            return fail(self, "a key has no spaces".into());
        }
        let path = self.shared.config.user_path.clone();
        let mut warned = None;
        let result = match store {
            "env" => {
                let _ = credentials::remove(&name);
                settings::remove(&path, &format!("credentials.{name}")).map(|_| ())
            }
            "session" => credentials::save(&name, &provider, &key, Target::Session),
            "keyring" => credentials::replace(&name, &provider, &key, Target::Keyring).and_then(|warning| {
                warned = warning;
                settings::set(&path, &format!("credentials.{name}"), Setting::Text("keyring".into()))
            }),
            "file" => {
                self.screens.manage.pending_key = Some((name.clone(), key));
                self.dialogs.overlay = Some(Overlay::Confirm(Confirm {
                    title: "Keep the key in a file?".into(),
                    text: format!(
                        "The key goes in {} as plain text. Only your user can read the file, but any program that runs as you can read it, and a backup can copy it. Use it when no keyring is available.",
                        credentials::file_path().display()
                    ),
                    purpose: Purpose::FileStore(name),
                }));
                return;
            }
            _ => Ok(()),
        };
        match result {
            Err(error) => fail(self, error),
            Ok(()) => {
                self.dialogs.overlay = None;
                self.key_saved(&name, store).await;
                if let Some(warning) = warned {
                    self.say(format!("  {warning}"), super::Level::Warning);
                }
            }
        }
    }

    async fn key_saved(&mut self, name: &str, store: &str) {
        let place = match store {
            "keyring" => "the system keyring",
            "file" => "the credential file",
            "env" => "the environment variable",
            _ => "this session",
        };
        self.screens.manage.status.remove(name);
        self.apply_config().await;
        self.info(format!("  The key of {name} is in {place}. Testing the connection."));
        self.start_probe(name, self.screens.manage.flow != Flow::None);
    }

    /// Tests a provider in the background. With `next`, the result opens
    /// the next step of the flow.
    pub(super) fn start_probe(&mut self, name: &str, next: bool) {
        let Some(provider) = self.shared.config.providers.get(name).cloned() else { return };
        let key = self.shared.config.credential(name);
        self.screens.manage.generation += 1;
        let generation = self.screens.manage.generation;
        self.screens.manage.status.insert(name.to_string(), ProbeState::Testing);
        self.screens.manage.waiting = Some((generation, next));
        self.dialogs.overlay = Some(Overlay::Busy(Busy {
            title: format!("Testing {name}"),
            text: format!("Asking {}…", piton_chat_core::probe::test_url(&provider)),
            since: Instant::now(),
        }));
        let done = self.channels.done.clone();
        let name = name.to_string();
        tokio::spawn(async move {
            let result = piton_chat_core::probe::list_models(&provider, key.as_ref()).await;
            let _ = done.send(Done::Probe(generation, name, result));
        });
    }

    /// The end of a connection test.
    pub(super) fn probe_done(&mut self, generation: u64, name: String, result: Result<Vec<Discovered>, String>) {
        self.screens.manage.status.insert(
            name.clone(),
            match &result {
                Ok(models) => ProbeState::Connected(models.len()),
                Err(error) => ProbeState::Failed(error.clone()),
            },
        );
        if let Ok(models) = &result {
            self.screens.manage.discovered.insert(name.clone(), models.clone());
        }
        let waited = matches!(self.screens.manage.waiting, Some((g, _)) if g == generation);
        let showing = matches!(self.dialogs.overlay, Some(Overlay::Busy(_)));
        if !waited || !showing {
            // The user closed the progress view. Only a visible provider
            // list changes.
            if matches!(&self.dialogs.overlay, Some(Overlay::Picker(p)) if p.purpose == Purpose::Providers) {
                self.open_providers();
            }
            if let Err(error) = &result {
                self.error(format!("  {name}: {error}"));
            }
            return;
        }
        let next = self.screens.manage.waiting.take().is_some_and(|(_, next)| next);
        match result {
            Ok(models) => {
                let foundry = self.shared.config.providers.get(&name).is_some_and(ProviderConfig::is_foundry);
                self.info(if foundry {
                    format!("  {name} is connected. It has no model list: a model id is the name of your deployment.")
                } else {
                    format!("  {name} is connected; it lists {} models.", models.len())
                });
                if let Flow::Resolve(model) = self.screens.manage.flow.clone() {
                    self.screens.manage.flow = Flow::None;
                    self.dialogs.overlay = None;
                    self.requests.command = Some(format!("/model {model}"));
                } else if next {
                    self.open_discovered(&name);
                } else {
                    self.open_providers();
                }
            }
            Err(error) => {
                if self.screens.manage.flow == Flow::None && !next {
                    self.open_providers();
                    return;
                }
                let entries = vec![
                    Entry { key: "retry".into(), label: "Try again".into(), ..Entry::default() },
                    Entry { key: "key".into(), label: "Enter the key again".into(), ..Entry::default() },
                    Entry { key: "edit".into(), label: "Change the endpoint".into(), ..Entry::default() },
                    Entry { key: "continue".into(), label: "Continue without a test".into(), detail: "choose a model; the first message shows if it works".into(), ..Entry::default() },
                ];
                let mut picker = Picker::new(format!("{name}: {error}"), Purpose::ProbeFailed(name), entries);
                picker.hint = "the connection test failed".into();
                self.dialogs.overlay = Some(Overlay::Picker(picker));
            }
        }
    }

    /// The models of a provider: the configured ones and the ones that
    /// the provider lists.
    fn open_discovered(&mut self, provider: &str) {
        let mut entries = vec![Entry { key: "@manual".into(), label: "+ Enter a model id".into(), detail: "for a model that the list does not show".into(), group: "Actions".into(), ..Entry::default() }];
        let configured: Vec<(&String, &ModelConfig)> = self.shared.config.models.iter().filter(|(_, m)| m.provider == provider).collect();
        for (name, model) in &configured {
            entries.push(Entry {
                key: format!("={name}"),
                label: name.to_string(),
                detail: model_detail(model),
                group: "Configured".into(),
                current: **name == self.shared.config.model,
                ..Entry::default()
            });
        }
        let onboarding = self.screens.manage.flow != Flow::None;
        for model in self.screens.manage.discovered.get(provider).cloned().unwrap_or_default() {
            let known = configured.iter().find(|(_, m)| m.id == model.id).map(|(n, _)| n.to_string());
            let mut detail = vec![model.name.clone().unwrap_or_default()];
            detail.push(model.context.map(|c| format!("{} context", tokens(c))).unwrap_or_else(|| "context unknown".into()));
            detail.push(model.pricing.map(|p| format!("${}/${} per M", p.input, p.output)).unwrap_or_else(|| "price unknown".into()));
            entries.push(Entry {
                key: model.id.clone(),
                label: model.id.clone(),
                detail: detail.into_iter().filter(|d| !d.is_empty()).collect::<Vec<_>>().join(" · "),
                group: format!("Listed by {provider}"),
                // A configured model is not added again; its settings stay.
                disabled: known.filter(|_| !onboarding).map(|n| format!("configured as {n}")),
                ..Entry::default()
            });
        }
        let mut picker = Picker::new(format!("Models of {provider}"), Purpose::Discovered(provider.to_string()), entries);
        // The first model is the usual choice, not the manual entry.
        picker.selected = if picker.entries.len() > 1 { 1 } else { 0 };
        picker.hint = if onboarding { "Enter chooses the model to start with".into() } else { "Enter adds a model".into() };
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    pub(super) fn open_models(&mut self) {
        let config = &self.shared.config;
        let mut entries = vec![
            Entry { key: "@add".into(), label: "+ Add a model".into(), detail: "a model id of a configured provider".into(), group: "Actions".into(), ..Entry::default() },
            Entry { key: "@providers".into(), label: "⚙ Providers and keys".into(), detail: "/providers".into(), group: "Actions".into(), ..Entry::default() },
        ];
        for provider in config.providers.keys() {
            let state = if config.has_credential(provider) { "ready" } else { "no key" };
            let group = format!("{provider} · {state}");
            let mut any = false;
            for (name, model) in config.models.iter().filter(|(_, m)| &m.provider == provider) {
                any = true;
                let origin = match (piton_chat_core::config::builtin_models().contains_key(name), self.user_has(&format!("models.{name}"))) {
                    (true, true) => " · built in, changed",
                    (true, false) => " · built in",
                    _ => "",
                };
                let default = if *name == config.model { " ★" } else { "" };
                entries.push(Entry { key: name.clone(), label: format!("{name}{default}"), detail: format!("{}{origin}", model_detail(model)), group: group.clone(), ..Entry::default() });
            }
            if !any {
                entries.push(Entry { key: format!("@discover:{provider}"), label: format!("find the models of {provider}…"), group, ..Entry::default() });
            }
        }
        let mut picker = Picker::new("Models", Purpose::Models, entries);
        picker.selected = 2.min(picker.entries.len() - 1);
        picker.extras = vec![
            Extra { key: 'a', name: "add" },
            Extra { key: 'f', name: "find" },
            Extra { key: 's', name: "default" },
            Extra { key: 'p', name: "profile default" },
            Extra { key: 'd', name: "remove" },
        ];
        picker.hint = "Enter edits · ★ default".into();
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    fn open_model_form(&mut self, name: Option<&str>, provider: Option<&str>, discovered: Option<&Discovered>) {
        let existing = name.and_then(|n| self.shared.config.models.get(n)).cloned();
        let mut model = existing.clone().unwrap_or_default();
        if let Some(provider) = provider {
            model.provider = provider.to_string();
        }
        if existing.is_none() && model.provider.is_empty() {
            model.provider = self.shared.config.providers.keys().next().cloned().unwrap_or_default();
        }
        let mut unknown: Vec<String> = model.unknown.clone();
        if let Some(found) = discovered {
            model.id = found.id.clone();
            unknown = vec!["context_window".into(), "max_output".into()];
            if let Some(context) = found.context {
                model.context_window = context;
                unknown.retain(|u| u != "context_window");
            }
            if let Some(output) = found.max_output {
                model.max_output = output;
                unknown.retain(|u| u != "max_output");
            }
            model.pricing = found.pricing;
            model.pricing_source = found.pricing.map(|_| format!("the model list of {}", model.provider));
            model.description = found.name.clone();
        } else if existing.is_none() {
            unknown = vec!["context_window".into(), "max_output".into()];
        }
        let shown = |field: &str, value: String| if unknown.iter().any(|u| u == field) { String::new() } else { value };
        let opt = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        let price = model.pricing;
        let suggested = name.map(str::to_string).unwrap_or_else(|| {
            let id = model.id.rsplit('/').next().unwrap_or(&model.id).to_string();
            id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect()
        });
        let providers: Vec<(String, String)> = self.shared.config.providers.keys().map(|p| (p.clone(), p.clone())).collect();
        let can_disable = match model.reasoning.can_disable {
            Some(true) => "true",
            Some(false) => "false",
            None => "",
        };
        let fields = vec![
            Field::text("name", "Name", suggested, "The name in /model: letters, digits, - and _.").required(),
            Field::text("provider", "Provider", model.provider.clone(), "←→ chooses the provider.").kind(FieldKind::Choice(providers)),
            Field::text("id", "Model id", model.id.clone(), "The id that the provider expects, such as deepseek-flash.").required(),
            Field::text("context_window", "Context window", shown("context_window", model.context_window.to_string()), "Tokens. Empty if unknown: compaction then assumes 128000.").kind(FieldKind::Number),
            Field::text("max_output", "Max output", shown("max_output", model.max_output.to_string()), "Tokens for one answer. Empty if unknown: 16000 is sent.").kind(FieldKind::Number),
            Field::text("efforts", "Reasoning efforts", model.reasoning.efforts.join(", "), "The efforts that the model accepts, such as low, medium, high. Empty if none."),
            Field::text("effort", "Default effort", model.reasoning.effort.clone().unwrap_or_default(), "Empty for the provider default.").empty("provider default"),
            Field::text("can_disable", "Reasoning can be off", can_disable, "Whether the model accepts reasoning off.").kind(FieldKind::Choice(vec![
                ("".into(), "unknown".into()),
                ("true".into(), "yes".into()),
                ("false".into(), "no".into()),
            ])),
            Field::text("temperature", "Temperature", opt(model.temperature), "Empty: not sent. Reasoning models often ignore it.").kind(FieldKind::Number).empty("not sent"),
            Field::text("top_p", "Top p", opt(model.top_p), "Empty: not sent.").kind(FieldKind::Number).empty("not sent"),
            Field::text("price_input", "Input price", opt(price.map(|p| p.input)), "US dollars per million tokens. Empty if unknown: the cost then shows as unknown.").kind(FieldKind::Number),
            Field::text("price_output", "Output price", opt(price.map(|p| p.output)), "US dollars per million output tokens.").kind(FieldKind::Number),
            Field::text("cache_read", "Cache read price", opt(price.and_then(|p| p.cache_read)), "Per million cached input tokens. Empty: the input price.").kind(FieldKind::Number).empty("same as input"),
            Field::text("cache_write", "Cache write price", opt(price.and_then(|p| p.cache_write)), "Per million tokens written to the cache. Empty if unknown.").kind(FieldKind::Number),
            Field::text("description", "Description", model.description.clone().unwrap_or_default(), "A note for the model picker."),
            Field::text("options", "Extra fields", if model.options.is_empty() { String::new() } else { Value::Object(model.options.clone()).to_string() }, "Request fields as a JSON object, such as {\"seed\": 1}. Empty for none."),
        ];
        let title = match name {
            Some(n) => format!("Model {n}"),
            None => "New model".into(),
        };
        let mut form = Form::new(title, Purpose::ModelForm(name.map(str::to_string)), fields);
        if discovered.is_some() {
            form.intro = "From the model list of the provider. Empty fields are unknown; fill them in if you know them.".into();
        }
        self.screens.manage.form_base = Some(model);
        self.dialogs.overlay = Some(Overlay::Form(form));
    }

    async fn save_model(&mut self, original: Option<String>, values: BTreeMap<String, String>) {
        let fail = |app: &mut App, key: &str, text: String| {
            if let Some(Overlay::Form(form)) = &mut app.dialogs.overlay {
                form.fail(Some(key), text);
            }
        };
        let name = values["name"].clone();
        if !valid_name(&name) {
            return fail(self, "name", "use letters, digits, - and _ only".into());
        }
        if original.as_deref() != Some(name.as_str()) && self.shared.config.models.contains_key(&name) && !piton_chat_core::config::builtin_models().contains_key(&name) {
            return fail(self, "name", format!("a model {name} exists"));
        }
        let mut model = self.screens.manage.form_base.clone().unwrap_or_default();
        model.provider = values["provider"].clone();
        model.id = values["id"].clone();
        let mut unknown = Vec::new();
        match number(&values, "context_window") {
            Some(v) if v >= 1000.0 => model.context_window = v as u64,
            Some(_) => return fail(self, "context_window", "a context window has at least 1000 tokens".into()),
            None => unknown.push("context_window".to_string()),
        }
        match number(&values, "max_output") {
            Some(v) if v >= 1.0 => model.max_output = v as u32,
            Some(_) => return fail(self, "max_output", "the output limit must be positive".into()),
            None => unknown.push("max_output".to_string()),
        }
        model.unknown = unknown;
        model.reasoning.efforts = values["efforts"].split(',').map(str::trim).filter(|e| !e.is_empty()).map(str::to_string).collect();
        model.reasoning.effort = Some(values["effort"].clone()).filter(|e| !e.is_empty());
        if let Some(effort) = &model.reasoning.effort {
            if !model.reasoning.efforts.is_empty() && !model.reasoning.efforts.contains(effort) {
                return fail(self, "effort", format!("{effort} is not one of the efforts"));
            }
        }
        model.reasoning.can_disable = match values["can_disable"].as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        model.temperature = number(&values, "temperature");
        if model.temperature.is_some_and(|t| !(0.0..=2.0).contains(&t)) {
            return fail(self, "temperature", "the temperature is from 0 to 2".into());
        }
        model.top_p = number(&values, "top_p");
        if model.top_p.is_some_and(|t| !(0.0..=1.0).contains(&t)) {
            return fail(self, "top_p", "top p is from 0 to 1".into());
        }
        let old_price = model.pricing;
        model.pricing = match (number(&values, "price_input"), number(&values, "price_output")) {
            (Some(input), Some(output)) => Some(Pricing { input, output, cache_read: number(&values, "cache_read"), cache_write: number(&values, "cache_write") }),
            (None, None) => None,
            (None, _) => return fail(self, "price_input", "give both prices, or neither".into()),
            (_, None) => return fail(self, "price_output", "give both prices, or neither".into()),
        };
        if model.pricing.is_none() {
            model.pricing_source = None;
        } else if model.pricing != old_price {
            model.pricing_source = Some("entered by the user".into());
        }
        model.description = Some(values["description"].clone()).filter(|d| !d.is_empty());
        model.options = if values["options"].is_empty() {
            serde_json::Map::new()
        } else {
            match serde_json::from_str::<Value>(&values["options"]) {
                Ok(Value::Object(map)) => map,
                _ => return fail(self, "options", "this is not a JSON object".into()),
            }
        };
        // The model is written whole. A field that is unknown is left out of
        // the file, so the file never holds an assumed value.
        let mut object = match serde_json::to_value(&model) {
            Ok(Value::Object(object)) => object,
            _ => return fail(self, "name", "the model cannot be written".into()),
        };
        for field in &model.unknown {
            object.remove(field);
        }
        object.retain(|_, v| !(v.is_null() || v.as_object().is_some_and(|o| o.is_empty()) || v.as_array().is_some_and(|a| a.is_empty())));
        if let Some(Value::Object(reasoning)) = object.get_mut("reasoning") {
            reasoning.retain(|_, v| !v.is_null());
        }
        let fields: Vec<(&str, Value)> = object.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let path = self.shared.config.user_path.clone();
        if let Err(error) = settings::replace_table(&path, &format!("models.{name}"), &fields) {
            return fail(self, "name", error);
        }
        if let Some(old) = original.filter(|o| *o != name) {
            let _ = settings::remove(&path, &format!("models.{old}"));
            if self.shared.config.model == old {
                let _ = settings::set(&path, "model", Setting::Text(name.clone()));
            }
        }
        self.dialogs.overlay = None;
        self.screens.manage.form_base = None;
        self.apply_config().await;
        self.info(format!("  Saved model {name}."));
        self.model_chosen(&name).await;
    }

    /// After a model was saved or chosen in a flow.
    async fn model_chosen(&mut self, name: &str) {
        match std::mem::take(&mut self.screens.manage.flow) {
            Flow::Onboarding => {
                let path = self.shared.config.user_path.clone();
                if let Err(error) = settings::set(&path, "model", Setting::Text(name.to_string())) {
                    self.error(format!("  {error}"));
                }
                self.apply_config().await;
                self.requests.command = Some(format!("/model {name}"));
                let accent = self.look.theme.accent;
                self.notice(format!("  Ready. {name} is the default model; type a message to start. /providers and /models change the setup."), accent);
            }
            Flow::AddProvider => {
                self.requests.command = Some(format!("/model {name}"));
                self.open_models();
            }
            Flow::Resolve(_) => self.requests.command = Some(format!("/model {name}")),
            Flow::None => self.open_models(),
        }
    }

    /// Handles the outcomes of the management overlays. Returns the outcome
    /// when it belongs to another overlay.
    pub(super) async fn manage_outcome(&mut self, outcome: Outcome) -> Option<Outcome> {
        match outcome {
            Outcome::Close => {
                self.screens.manage.pending_key = None;
                self.screens.manage.form_base = None;
                let busy = matches!(self.dialogs.overlay, Some(Overlay::Busy(_)));
                // piton: Workstation.views
                // A step of the providers or the models goes back to its list.
                let purpose = match &self.dialogs.overlay {
                    Some(Overlay::Form(form)) => Some(form.purpose.clone()),
                    Some(Overlay::Picker(picker)) => Some(picker.purpose.clone()),
                    Some(Overlay::Confirm(confirm)) => Some(confirm.purpose.clone()),
                    _ => None,
                };
                self.dialogs.overlay = None;
                if matches!(self.screens.manage.flow, Flow::None | Flow::AddProvider) {
                    match purpose {
                        Some(Purpose::ProviderForm(_) | Purpose::KeyForm(_) | Purpose::ProviderPreset | Purpose::RemoveKey(_) | Purpose::RemoveProvider(_) | Purpose::FileStore(_)) => {
                            self.screens.manage.flow = Flow::None;
                            self.open_providers();
                            return None;
                        }
                        Some(Purpose::ModelForm(_) | Purpose::Discovered(_) | Purpose::RemoveModel(_) | Purpose::ProfileDefault(_)) => {
                            self.screens.manage.flow = Flow::None;
                            self.open_models();
                            return None;
                        }
                        _ => {}
                    }
                }
                if busy {
                    self.info("  The test goes on; /providers shows its result.");
                } else if self.screens.manage.flow == Flow::Onboarding {
                    self.screens.manage.flow = Flow::None;
                    self.info("  Setup skipped. /providers sets up a provider at any time; /model shows the models.");
                } else {
                    self.screens.manage.flow = Flow::None;
                }
                None
            }
            Outcome::Chosen(Purpose::Providers, key) => {
                if key == "@add" {
                    if self.screens.manage.flow == Flow::None {
                        self.screens.manage.flow = Flow::AddProvider;
                    }
                    self.open_presets("New provider · choose a preset");
                } else {
                    self.open_provider_form(Some(&key), None);
                }
                None
            }
            Outcome::Extra(Purpose::Providers, action, key) => {
                let name = key.as_str();
                let real = self.shared.config.providers.contains_key(name);
                match action {
                    'a' => {
                        self.screens.manage.flow = Flow::AddProvider;
                        self.open_presets("New provider · choose a preset");
                    }
                    'k' if real => {
                        if self.shared.config.needs_key(name) || self.shared.config.providers[name].api_key_env.is_empty() {
                            self.open_key_form(name);
                        }
                    }
                    't' if real => self.start_probe(name, false),
                    'm' => self.open_models(),
                    'x' if real => {
                        self.dialogs.overlay = Some(Overlay::Confirm(Confirm {
                            title: "Remove the key".into(),
                            text: format!("Remove the stored key of {name} from the session, the keyring and the credential file? An environment variable stays as it is."),
                            purpose: Purpose::RemoveKey(name.to_string()),
                        }));
                    }
                    'd' if real => {
                        let builtin = piton_chat_core::config::builtin_providers().contains_key(name);
                        if builtin && !self.user_has(&format!("providers.{name}")) {
                            self.info(format!("  {name} is built in, so it stays. x removes its key."));
                            return None;
                        }
                        let text = if builtin {
                            format!("Reset {name} to its built-in settings and remove its stored key?")
                        } else {
                            format!("Remove provider {name} and its stored key? Its models stay in the list, but they cannot run.")
                        };
                        self.dialogs.overlay = Some(Overlay::Confirm(Confirm { title: "Remove the provider".into(), text, purpose: Purpose::RemoveProvider(name.to_string()) }));
                    }
                    _ => {}
                }
                None
            }
            Outcome::Chosen(Purpose::ProviderPreset, preset) => {
                let existing = self.shared.config.providers.contains_key(&preset) && self.screens.manage.flow == Flow::Onboarding && preset != "custom";
                if existing {
                    self.open_provider_form(Some(&preset), None);
                } else {
                    self.open_provider_form(None, Some(&preset));
                }
                None
            }
            Outcome::Saved(Purpose::ProviderForm(original), values) => {
                self.save_provider(original, values).await;
                None
            }
            Outcome::Saved(Purpose::KeyForm(name), values) => {
                self.save_key(name, values).await;
                None
            }
            Outcome::Saved(Purpose::Judge(back), values) => {
                self.save_judge(back, values);
                None
            }
            Outcome::Saved(Purpose::WebKey(name), values) => {
                self.save_web_key(name, values);
                None
            }
            Outcome::Confirmed(Purpose::FileStore(name)) => {
                self.dialogs.overlay = None;
                let Some((pending, key)) = self.screens.manage.pending_key.take().filter(|(p, _)| *p == name) else { return None };
                let path = self.shared.config.user_path.clone();
                let provider = self.shared.config.providers.get(&pending).cloned();
                let result = match provider {
                    Some(provider) => credentials::replace(&name, &provider, &key, Target::File)
                        .and_then(|warning| settings::set(&path, &format!("credentials.{name}"), Setting::Text("file".into())).map(|_| warning)),
                    None => Err(format!("no provider {name}")),
                };
                match result {
                    Ok(warning) => {
                        self.key_saved(&name, "file").await;
                        if let Some(warning) = warning {
                            self.say(format!("  {warning}"), super::Level::Warning);
                        }
                    }
                    Err(error) => self.error(format!("  The key was not saved: {error}")),
                }
                None
            }
            Outcome::Confirmed(Purpose::RemoveKey(name)) => {
                self.dialogs.overlay = None;
                let path = self.shared.config.user_path.clone();
                let result = credentials::remove(&name).and_then(|_| settings::remove(&path, &format!("credentials.{name}")).map(|_| ()));
                self.screens.manage.status.remove(&name);
                match result {
                    Ok(()) => self.info(format!("  Removed the stored key of {name}.")),
                    Err(error) => self.error(format!("  {error}")),
                }
                self.apply_config().await;
                self.open_providers();
                None
            }
            Outcome::Confirmed(Purpose::RemoveProvider(name)) => {
                self.dialogs.overlay = None;
                let path = self.shared.config.user_path.clone();
                let _ = credentials::remove(&name);
                let _ = settings::remove(&path, &format!("credentials.{name}"));
                match settings::remove(&path, &format!("providers.{name}")) {
                    Ok(_) => self.info(format!("  Removed provider {name}.")),
                    Err(error) => self.error(format!("  {error}")),
                }
                self.screens.manage.status.remove(&name);
                self.apply_config().await;
                self.open_providers();
                None
            }
            Outcome::Chosen(Purpose::ProbeFailed(name), action) => {
                match action.as_str() {
                    "retry" => self.start_probe(&name, true),
                    "key" => self.open_key_form(&name),
                    "edit" => self.open_provider_form(Some(&name), None),
                    _ => {
                        if let Flow::Resolve(model) = self.screens.manage.flow.clone() {
                            self.screens.manage.flow = Flow::None;
                            self.dialogs.overlay = None;
                            self.requests.command = Some(format!("/model {model}"));
                        } else {
                            self.open_discovered(&name);
                        }
                    }
                }
                None
            }
            Outcome::Chosen(Purpose::Discovered(provider), key) => {
                if key == "@manual" {
                    self.open_model_form(None, Some(&provider), None);
                } else if let Some(name) = key.strip_prefix('=') {
                    let name = name.to_string();
                    if self.screens.manage.flow == Flow::None {
                        self.open_model_form(Some(&name), None, None);
                    } else {
                        self.dialogs.overlay = None;
                        self.model_chosen(&name).await;
                    }
                } else if let Some(found) = self.screens.manage.discovered.get(&provider).and_then(|list| list.iter().find(|m| m.id == key)).cloned() {
                    let existing = self.shared.config.models.iter().find(|(_, m)| m.provider == provider && m.id == key).map(|(n, _)| n.clone());
                    match existing {
                        Some(name) => {
                            self.dialogs.overlay = None;
                            self.model_chosen(&name).await;
                        }
                        None => self.open_model_form(None, Some(&provider), Some(&found)),
                    }
                }
                None
            }
            Outcome::Saved(Purpose::ModelForm(original), values) => {
                self.save_model(original, values).await;
                None
            }
            Outcome::Chosen(Purpose::Models, key) => {
                match key.as_str() {
                    "@add" => self.open_model_form(None, None, None),
                    "@providers" => self.open_providers(),
                    other => match other.strip_prefix("@discover:") {
                        Some(provider) => {
                            let provider = provider.to_string();
                            self.discover(&provider);
                        }
                        None => self.open_model_form(Some(other), None, None),
                    },
                }
                None
            }
            Outcome::Extra(Purpose::Models, action, key) => {
                let model = self.shared.config.models.get(&key).cloned();
                let path = self.shared.config.user_path.clone();
                match (action, model) {
                    ('a', _) => self.open_model_form(None, None, None),
                    ('f', Some(model)) => self.discover(&model.provider),
                    ('f', None) => {
                        if let Some(provider) = key.strip_prefix("@discover:") {
                            let provider = provider.to_string();
                            self.discover(&provider);
                        }
                    }
                    ('s', Some(_)) => {
                        match settings::set(&path, "model", Setting::Text(key.clone())) {
                            Ok(()) => self.info(format!("  {key} is the default model of new sessions.")),
                            Err(error) => self.error(format!("  {error}")),
                        }
                        self.apply_config().await;
                        self.open_models();
                    }
                    ('p', Some(_)) => {
                        let entries: Vec<Entry> = self
                            .shared
                            .config
                            .user_profiles
                            .iter()
                            .map(|(name, profile)| Entry {
                                key: name.clone(),
                                label: name.clone(),
                                detail: profile.model.clone().map(|m| format!("now {m}")).unwrap_or_else(|| "no model of its own".into()),
                                ..Entry::default()
                            })
                            .collect();
                        if entries.is_empty() {
                            self.info("  No profile of your own exists. Built-in profiles use the default model (s).");
                        } else {
                            self.dialogs.overlay = Some(Overlay::Picker(Picker::new(format!("Profile that uses {key}"), Purpose::ProfileDefault(key), entries)));
                        }
                    }
                    ('d', Some(_)) => {
                        let builtin = piton_chat_core::config::builtin_models().contains_key(&key);
                        if builtin && !self.user_has(&format!("models.{key}")) {
                            self.info(format!("  {key} is built in, so it stays."));
                            return None;
                        }
                        let text = if builtin { format!("Reset {key} to its built-in settings?") } else { format!("Remove model {key}?") };
                        self.dialogs.overlay = Some(Overlay::Confirm(Confirm { title: "Remove the model".into(), text, purpose: Purpose::RemoveModel(key) }));
                    }
                    _ => {}
                }
                None
            }
            Outcome::Confirmed(Purpose::RemoveModel(name)) => {
                self.dialogs.overlay = None;
                let path = self.shared.config.user_path.clone();
                match settings::remove(&path, &format!("models.{name}")) {
                    Ok(_) => self.info(format!("  Removed your settings of model {name}.")),
                    Err(error) => self.error(format!("  {error}")),
                }
                self.apply_config().await;
                self.open_models();
                None
            }
            Outcome::Chosen(Purpose::ProfileDefault(model), profile) => {
                self.dialogs.overlay = None;
                let path = self.shared.config.user_path.clone();
                match settings::set(&path, &format!("profiles.{profile}.model"), Setting::Text(model.clone())) {
                    Ok(()) => self.info(format!("  Profile {profile} uses {model}.")),
                    Err(error) => self.error(format!("  {error}")),
                }
                self.apply_config().await;
                None
            }
            other => Some(other),
        }
    }

    /// Lists the models of a provider, from the cache or with a test.
    fn discover(&mut self, provider: &str) {
        if self.screens.manage.discovered.contains_key(provider) {
            self.open_discovered(provider);
        } else {
            self.start_probe(provider, true);
        }
    }

    /// A model of the `/model` picker whose provider has no key.
    pub(super) fn resolve_model(&mut self, name: &str) {
        let Some(model) = self.shared.config.models.get(name).cloned() else { return };
        self.screens.manage.flow = Flow::Resolve(name.to_string());
        self.info(format!("  {name} needs a key for provider {}.", model.provider));
        self.open_key_form(&model.provider);
    }
}
