//! `/web`: the settings, the keys, the test and the cache of web research.
//!
//! A change goes to the user file, and then the settings of the running
//! session change in place, so the cache stays.

// piton: WebResearch.interface

use std::collections::BTreeMap;

use super::overlay::{Field, FieldKind, Form, Overlay, Purpose};
use super::{views, App, Background};
use piton_chat_core::credentials::{self, Target};
use piton_chat_core::settings::{self, Setting};
use piton_chat_core::web::{store, Mode, Provider, Selection};

const HELP: &str = "/web · /web mode off|ask|auto · /web provider auto|none|tinyfish|exa|tavily|brave|searxng · /web priority a,b,… · /web fallback on|off · /web paid on|off · /web endpoint PROVIDER URL|default · /web key PROVIDER [remove] · /web results N · /web test [PROVIDER] · /web clear";

fn on_off(value: &str) -> Option<bool> {
    match value {
        "on" | "yes" | "true" => Some(true),
        "off" | "no" | "false" => Some(false),
        _ => None,
    }
}

impl App {
    pub(super) async fn web_command(&mut self, rest: &str) {
        let (action, value) = rest.split_once(' ').map(|(a, v)| (a, v.trim())).unwrap_or((rest, ""));
        match action {
            "" | "status" | "providers" => self.dialogs.overlay = Some(views::markdown("Web research", &self.web_status(), &self.look.theme)),
            "mode" => match Mode::parse(value) {
                Some(mode) => self.write_web("web.mode", Setting::Text(mode.as_str().into()), &format!("Web research is {} now.", mode.as_str())),
                None => self.error("  Use /web mode off, ask or auto."),
            },
            "provider" => match Selection::parse(value).filter(|_| !value.is_empty()) {
                Some(selection) => {
                    let note = match selection {
                        Selection::Auto => "Searches use the first available provider of the priority list now, and fail over.".to_string(),
                        Selection::None => "Web search is off now; web_fetch and docs still work.".to_string(),
                        Selection::One(provider) => {
                            let mut note = format!("Searches use {} only now{}.", provider.as_str(), if self.shared.ctx.web.settings().fallback { ", then the others" } else { "" });
                            if provider.paid(self.shared.ctx.web.settings().key(provider).is_some()) {
                                note.push_str(" It can charge for searches: you authorized it by selecting it.");
                            }
                            if let Err(problem) = self.shared.ctx.web.settings().route(provider) {
                                note.push_str(&format!(" {problem}."));
                            }
                            note
                        }
                    };
                    self.write_web("web.provider", Setting::Text(selection.as_str().into()), &note);
                }
                None => self.error("  Use /web provider auto, none, tinyfish, exa, tavily, brave or searxng."),
            },
            "priority" => {
                let names: Vec<&str> = value.split([',', ' ']).map(str::trim).filter(|n| !n.is_empty()).collect();
                let providers: Option<Vec<Provider>> = names.iter().map(|n| Provider::parse(n)).collect();
                match providers {
                    Some(list) if !list.is_empty() => {
                        let text: Vec<&str> = list.iter().map(|p| p.as_str()).collect();
                        self.write_web("web.priority", Setting::List(text.iter().map(|s| s.to_string()).collect()), &format!("Automatic selection tries {} now.", text.join(", ")));
                    }
                    _ => self.error("  Use /web priority tinyfish,exa,tavily,brave,searxng (any order, any subset)."),
                }
            }
            "fallback" => match on_off(value) {
                Some(on) => self.write_web("web.fallback", Setting::Bool(on), if on { "A selected provider fails over to the priority list now." } else { "A selected provider stays pinned now." }),
                None => self.error("  Use /web fallback on or off."),
            },
            "paid" => match on_off(value) {
                Some(on) => self.write_web(
                    "web.paid",
                    Setting::Bool(on),
                    if on { "Automatic selection can use providers that charge now, when they have a key. Their estimated cost shows in /usage." } else { "Automatic selection uses free providers only now." },
                ),
                None => self.error("  Use /web paid on or off."),
            },
            "endpoint" => {
                let (name, url) = value.split_once(' ').map(|(n, u)| (n, u.trim())).unwrap_or((value, ""));
                let Some(provider) = Provider::parse(name) else {
                    self.error("  Use /web endpoint PROVIDER URL, such as /web endpoint searxng http://localhost:8888.");
                    return;
                };
                let key = format!("web.endpoints.{}", provider.as_str());
                if url.is_empty() || url == "default" {
                    self.write_web(&key, Setting::Unset, &format!("{} uses its default endpoint now.", provider.as_str()));
                } else if url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
                    self.write_web(&key, Setting::Text(url.into()), &format!("The {} endpoint is {url} now. A key stored for another endpoint does not apply to it.", provider.as_str()));
                } else {
                    self.error("  The endpoint must be an http or https URL.");
                }
            }
            "results" => match value.parse::<i64>() {
                Ok(count) if (1..=20).contains(&count) => self.write_web("web.results", Setting::Integer(count), &format!("Searches give {count} results by default now.")),
                _ => self.error("  Use a count from 1 to 20."),
            },
            "key" => {
                let (name, remove) = value.split_once(' ').map(|(n, r)| (n, r.trim() == "remove")).unwrap_or((value, false));
                let provider = match Provider::parse(name) {
                    Some(provider) if provider.key_env().is_some() => provider,
                    _ => {
                        self.error("  Use /web key tinyfish, exa, tavily or brave (add remove to delete it).");
                        return;
                    }
                };
                if remove {
                    let name = provider.credential_name();
                    let path = self.shared.config.user_path.clone();
                    let result = credentials::remove(&name).and_then(|_| settings::remove(&path, &format!("credentials.{name}")).map(|_| ()));
                    match result {
                        Ok(()) => {
                            self.reload_web();
                            self.info(format!("  Removed the stored {} key.", provider.as_str()));
                        }
                        Err(error) => self.error(format!("  {error}")),
                    }
                } else {
                    self.open_web_key_form(provider);
                }
            }
            "test" => {
                let provider = if value.is_empty() {
                    None
                } else {
                    match Provider::parse(value) {
                        Some(provider) => Some(provider),
                        None => {
                            self.error("  Use /web test, or /web test PROVIDER.");
                            return;
                        }
                    }
                };
                let web = self.shared.ctx.web.clone();
                let tx = self.channels.background.clone();
                self.info("  Sending one test search…");
                tokio::spawn(async move {
                    let result = web.test(provider).await;
                    let _ = tx.send(Background::Text("Web search test".into(), result));
                });
            }
            "clear" => {
                let count = self.shared.ctx.web.clear();
                self.info(format!("  Removed {count} cached pages and searches from memory and disk."));
            }
            _ => self.error(format!("  {HELP}")),
        }
    }

    /// The status of web research, as Markdown.
    fn web_status(&self) -> String {
        let settings = self.shared.ctx.web.settings();
        let mut text = format!(
            "**Mode** {} · **provider** {}{} · **priority** {} · **paid providers in auto** {}\n\n",
            settings.mode.as_str(),
            settings.selection.as_str(),
            match settings.selection {
                Selection::One(_) if settings.fallback => " (with fallback)",
                Selection::One(_) => " (pinned)",
                _ => "",
            },
            settings.priority.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(" → "),
            if settings.paid { "on" } else { "off" },
        );
        text.push_str("| Provider | Key | Cost of a search | State |\n| --- | --- | --- | --- |\n");
        for state in self.shared.ctx.web.providers() {
            let key = match (state.provider.key_env(), &state.key) {
                (None, _) => "not needed".to_string(),
                (Some(_), Some(key)) => key.clone(),
                (Some(env), None) if state.provider.keyless_endpoint().is_some() => format!("none, keyless ({env} optional)"),
                (Some(env), None) => format!("none ({env})"),
            };
            let cost = match state.cost {
                Some(0.0) => "free".to_string(),
                Some(cost) => format!("about ${cost:.3}{}", if settings.costs.contains_key(&state.provider) { " (configured)" } else { "" }),
                None => "unknown (depends on the plan)".into(),
            };
            let mut status = match (&state.cooldown, &state.problem) {
                (Some(cooldown), _) => format!("waits {} ({})", store::wait_text(cooldown.until), cooldown.reason),
                (None, Some(problem)) => problem.clone(),
                (None, None) => "ready".into(),
            };
            if state.current {
                status.push_str(" · in use");
            }
            text.push_str(&format!("| {}{} | {key} | {cost} | {status} |\n", state.provider.as_str(), if state.paid { " (paid)" } else { "" }, ));
        }
        let (pages, searches, entries, bytes) = self.shared.ctx.web.cached();
        let usage = self.shared.ctx.web.usage().text().map(|u| u.trim_start_matches("web: ").to_string()).unwrap_or_else(|| "no research yet".into());
        text.push_str(&format!(
            "\n**Cache** {pages} pages and {searches} searches in memory; {entries} entries, {:.1} MB of {} MB on disk{}. Documents stay fresh {} h (versioned URLs 30 days), searches {} min.\n\n",
            bytes as f64 / 1_048_576.0,
            settings.cache_bytes / 1_048_576,
            self.shared.ctx.web.cache_dir().map(|d| format!(" in {}", d.display())).unwrap_or_default(),
            settings.document_ttl.as_secs() / 3600,
            settings.search_ttl.as_secs() / 60,
        ));
        text.push_str(&format!("**This session** {usage}\n\n"));
        text.push_str("web_fetch, web_find and docs need no provider; web_fetch reaches only public addresses. TinyFish searches without a key through its MCP server (not in its public documentation; OpenCode uses it too).\n\n");
        for provider in Provider::ALL {
            text.push_str(&format!("- **{}**: {}\n", provider.as_str(), provider.signup()));
        }
        text.push('\n');
        text.push_str(HELP);
        text
    }

    /// Writes one web setting to the user file and applies it to the session.
    fn write_web(&mut self, key: &str, setting: Setting, note: &str) {
        let path = self.shared.config.user_path.clone();
        match settings::set(&path, key, setting) {
            Ok(()) => {
                self.reload_web();
                self.info(format!("  {note}"));
            }
            Err(error) => self.error(format!("  The setting was not saved: {error}")),
        }
    }

    /// Loads the configuration again and gives the web settings and the
    /// decision model to the running session. The agent itself does not restart.
    pub(super) fn reload_web(&mut self) {
        let root = piton_compile::paths::canonicalize(&self.shared.options.root).unwrap_or_else(|_| self.shared.options.root.clone());
        let overrides = piton_chat_core::config::Overrides { profile: Some(self.shared.config.harness.name.clone()) };
        match piton_chat_core::config::Config::load_with(&root, &overrides) {
            Ok(config) => {
                self.shared.ctx.web.set_settings(config.web.clone());
                *self.shared.ctx.import.judge.lock().unwrap() = config.judge_in_use();
                self.shared.config.web = config.web;
                self.shared.config.judge = config.judge;
                self.shared.config.credential_stores = config.credential_stores;
            }
            Err(error) => self.error(format!("  The configuration has a problem: {error}")),
        }
    }

    fn open_web_key_form(&mut self, provider: Provider) {
        let settings = self.shared.ctx.web.settings();
        let env = provider.key_env().unwrap_or("");
        let mut stores = Vec::new();
        if credentials::keyring_available() {
            stores.push(("keyring".to_string(), "system keyring (encrypted, recommended)".to_string()));
        }
        stores.push(("session".into(), "this session only (in memory)".into()));
        stores.push(("file".into(), "credential file (plain text)".into()));
        let endpoint = settings.endpoint(provider).unwrap_or_default();
        let fields = vec![
            Field::text("key", "API key", "", &format!("It goes only to {endpoint}, in a header, and never shows in logs or sessions.")).kind(FieldKind::Masked),
            Field::text("store", "Keep it in", stores[0].0.clone(), "←→ chooses where the key stays.").kind(FieldKind::Choice(stores)),
        ];
        let mut form = Form::new(format!("Key for {} search", provider.as_str()), Purpose::WebKey(provider.as_str().into()), fields);
        let mut intro = String::new();
        if let Some(found) = settings.key(provider) {
            intro.push_str(&format!("Current key: {} ({}). A new key replaces it.\n", credentials::masked(&found.key), found.source.label()));
        }
        intro.push_str(&format!("{}\nOr set {env} in the environment.", provider.signup()));
        if provider.paid(true) {
            intro.push_str("\nWith a key this provider can charge; automatic selection uses it only after /web paid on.");
        }
        form.intro = intro;
        self.dialogs.overlay = Some(Overlay::Form(form));
    }

    pub(super) fn save_web_key(&mut self, name: String, values: BTreeMap<String, String>) {
        let Some(provider) = Provider::parse(&name) else { return };
        let settings = self.shared.ctx.web.settings();
        let credential = provider.credential_name();
        let key = values.get("key").cloned().unwrap_or_default();
        if key.is_empty() || key.chars().any(char::is_whitespace) {
            if let Some(Overlay::Form(form)) = &mut self.dialogs.overlay {
                form.fail(Some("key"), "enter the key without spaces");
            }
            return;
        }
        let target = match values.get("store").map(String::as_str) {
            Some("keyring") => Target::Keyring,
            Some("file") => Target::File,
            _ => Target::Session,
        };
        let path = self.shared.config.user_path.clone();
        let result = credentials::replace(&credential, &settings.credential_config(provider), &key, target).and_then(|warning| {
            match target {
                Target::Keyring => settings::set(&path, &format!("credentials.{credential}"), Setting::Text("keyring".into())),
                Target::File => settings::set(&path, &format!("credentials.{credential}"), Setting::Text("file".into())),
                Target::Session => Ok(()),
            }
            .map(|_| warning)
        });
        self.dialogs.overlay = None;
        match result {
            Ok(warning) => {
                self.reload_web();
                self.shared.ctx.web.clear_cooldown(provider);
                self.info(format!("  Saved the {} search key ({}). /web test {} checks it.", provider.as_str(), credentials::masked(&key), provider.as_str()));
                if let Some(warning) = warning {
                    self.say(format!("  {warning}"), super::Level::Warning);
                }
            }
            Err(error) => self.error(format!("  The key was not saved: {error}")),
        }
    }
}
