//! The models of the session and of the roles, their prompts and the
//! tool definitions of each context.

use super::*;

/// The window of the model, as the provider reports it.
#[derive(Default)]
pub struct Window {
    /// Whether the agent asks the provider for the window of a model.
    pub asks_window: bool,
    /// The models whose window is known or was asked for.
    pub(super) windows: std::collections::BTreeSet<String>,
    /// What the user must know about a window that is too small.
    pub(super) window_note: Option<String>,
}

impl Agent {
    /// Asks a model for the file of a new test. `None` is no usable answer.
    // piton: ChatTesting.writing
    pub async fn place_test(&mut self, question: String, events: &UnboundedSender<AgentEvent>) -> Option<String> {
        let system = self.ctx.library().get("TestPlacement")?.text.clone();
        let (name, model) = self.role_model(crate::guidance::Role::Author);
        let provider = self.role_models.get(crate::guidance::Role::Author.as_str()).map(|r| r.provider.clone()).unwrap_or_else(|| self.provider.clone());
        let settings = crate::inference::resolve(&self.config, &model, &crate::profile::ReasoningChoice { enabled: Some(false), effort: Some("low".into()) });
        let question = crate::secrets::redact(&question, &[]);
        let size = usage::estimate_tokens(&system) + usage::estimate_tokens(&question);
        let request = Request { model: model.id.clone(), system, tools: Vec::new(), messages: vec![Message::user(question)], max_tokens: settings.max_tokens.clamp(256, 2048), params: settings.params, options: settings.options };
        let (started, cancel) = (std::time::Instant::now(), Cancel::new());
        let mut ignore = |_event: crate::provider::Event| {};
        let answer = tokio::time::timeout(crate::selector::TIMEOUT, provider.stream(&request, &cancel, &mut ignore)).await.ok().and_then(Result::ok);
        let reported = answer.as_ref().map(|a| a.usage.clone()).filter(|u| u.is_reported());
        let cost = reported.as_ref().and_then(|u| usage::cost(u, model.pricing.as_ref()));
        let record = Record {
            model: name,
            estimated: reported.is_none(),
            usage: reported.unwrap_or(Usage { input: Some(size), ..Usage::default() }),
            outcome: if answer.is_some() { Outcome::Completed } else { Outcome::Failed },
            elapsed_ms: started.elapsed().as_millis() as u64,
            first_event_ms: None,
            cost,
            role: Some("test placement".into()),
            handoff: None,
        };
        self.finish_request(record, events);
        answer.map(|a| a.message.text())
    }

    /// Asks the provider in the background how much the model holds, when
    /// nobody stated it.
    // piton: ContextRenewal.window
    pub(super) fn ask_window(&mut self) {
        let (name, model, _, _) = self.runtime();
        let (name, id, provider) = (name.to_string(), model.id.clone(), model.provider.clone());
        if !self.window.asks_window || self.window.windows.contains(&name) || self.config.states_window(&name) {
            return;
        }
        let Some(address) = self.config.providers.get(&provider).cloned() else { return };
        let local = !self.config.needs_key(&provider);
        let key = self.config.credential(&provider);
        if !local && key.is_none() {
            return;
        }
        // A local server can load the model later, so it is asked again.
        if !local {
            self.window.windows.insert(name.clone());
        }
        let queue = self.live.clone();
        tokio::spawn(async move {
            if let Some(context) = crate::probe::window(&address, key.as_ref(), local, &id).await {
                queue.lock().unwrap().push(crate::live::Change::Window(name, context));
            }
        });
    }

    /// Takes the window that the provider reported for a configured model.
    // piton: ContextRenewal.window
    pub(super) fn set_window(&mut self, name: &str, context: u64) {
        self.window.windows.insert(name.to_string());
        let fit = |model: &mut ModelConfig| {
            model.context_window = context;
            model.unknown.retain(|u| u != "context_window");
            // The answer needs a part of the same window.
            model.max_output = model.max_output.min((context / 4).min(u32::MAX as u64) as u32).max(1);
        };
        let before = self.config.models.get(name).map(|m| m.context_window);
        if let Some(model) = self.config.models.get_mut(name) {
            fit(model);
        }
        if self.model_name == name {
            fit(&mut self.model);
            self.settings = crate::inference::resolve(&self.config, &self.model, &self.reasoning);
        }
        for role in self.role_models.values_mut().filter(|r| r.name == name) {
            fit(&mut role.model);
            role.settings = crate::inference::resolve(&self.config, &role.model, &self.reasoning);
        }
        self.event("window", json!({"model": name, "tokens": context, "before": before}));
        let need = self.fixed_tokens() * 2;
        if context < need {
            self.window.window_note = Some(format!("The server gives {name} a context of {context} tokens, and Piton Chat needs about {need}. Give the model a larger context in the server, such as num_ctx in Ollama, or choose another model."));
        }
    }

    /// Changes the model. Returns notices for the user.
    pub fn set_model(&mut self, name: &str, provider: Arc<dyn Provider>) -> Result<Vec<String>, String> {
        let model = self.config.model(name)?.clone();
        let mut notices = Vec::new();
        let before = self.provider.protocol();
        let after = provider.protocol();
        if before != after && self.conversation.messages.iter().any(|m| m.content.iter().any(|b| matches!(b, Block::Thinking { .. } | Block::RedactedThinking { .. }))) {
            // The reasoning of one API is not valid in the other. The
            // harness removes it and does not invent a replacement.
            self.conversation.strip_reasoning(false);
            notices.push(format!("the reasoning of earlier turns is not sent to {} (another API); the visible conversation stays", model.id));
        } else if before == after && after != "anthropic" && self.model.provider != model.provider {
            // Encrypted reasoning and signatures are valid only at the
            // provider that made them. Plain reasoning stays.
            self.conversation.strip_reasoning(true);
        }
        if self.config.provider_kind(&model) == crate::config::Kind::DeepSeek && before != after && !self.conversation.messages.is_empty() {
            notices.push("DeepSeek in thinking mode expects the reasoning of earlier tool turns; if a request fails, start a new conversation with /clear".into());
        }
        // Signed reasoning of another Anthropic model stays: the API
        // ignores the blocks that the new model cannot read.
        self.model = model;
        self.model_name = name.to_string();
        self.provider = provider;
        self.rebuild_prompts();
        self.settings = crate::inference::resolve(&self.config, &self.model, &self.reasoning);
        notices.extend(self.settings.warnings.clone());
        self.event("model", json!(name));
        self.write_manifest();
        Ok(notices)
    }

    /// Assembles the prompts of the author and of the implementer again,
    /// after a change of the model.
    pub(super) fn rebuild_prompts(&mut self) {
        use crate::guidance::Role as G;
        self.rebuild_author_prompt();
        let (name, model) = self.role_model(G::Implementer);
        let signals = self.signals_for(G::Implementer, &model.id);
        let implementer = crate::prompt::assemble(&self.config, &self.ctx, &name, &model, G::Implementer, Some(signals), None);
        self.implementation_system = implementer.text();
        self.assemblies.insert("implementer".into(), implementer);
    }

    pub(super) fn rebuild_author_prompt(&mut self) {
        let role = crate::guidance::Role::Author;
        let signals = self.signals_for(role, &self.model.id);
        let author = crate::prompt::assemble(&self.config, &self.ctx, &self.model_name, &self.model, role, Some(signals), None);
        self.system = author.text();
        self.assemblies.insert("author".into(), author);
    }

    /// The name and the configuration of the model of a role.
    pub fn role_model(&self, role: crate::guidance::Role) -> (String, ModelConfig) {
        match self.role_models.get(role.as_str()) {
            Some(r) => (r.name.clone(), r.model.clone()),
            None => (self.model_name.clone(), self.model.clone()),
        }
    }

    /// Gives a role its own model, or the session model when `provider` is
    /// `None`. The providers and the credentials are the same as for the
    /// session model.
    // piton: Chat.specificationFirst.roles
    pub fn set_role_model(&mut self, role: crate::guidance::Role, name: &str, provider: Option<Arc<dyn Provider>>) -> Result<(), String> {
        match provider {
            Some(provider) if name != self.model_name => {
                let model = self.config.model(name)?.clone();
                let settings = crate::inference::resolve(&self.config, &model, &self.reasoning);
                self.role_models.insert(role.as_str().to_string(), RoleModel { name: name.to_string(), model, provider, settings });
            }
            _ => {
                self.role_models.remove(role.as_str());
            }
        }
        self.event("role_model", json!({"role": role.as_str(), "model": name}));
        self.rebuild_prompts();
        self.write_manifest();
        Ok(())
    }

    /// The role of the context that runs.
    pub fn current_role(&self) -> crate::guidance::Role {
        if !self.spec_first() {
            return crate::guidance::Role::Author;
        }
        crate::prompt::role_of(self.workflow.context())
    }

    /// The model name, the model, the provider and the settings of the
    /// context that runs.
    pub(super) fn runtime(&self) -> (&str, &ModelConfig, &Arc<dyn Provider>, &Settings) {
        match self.role_models.get(self.current_role().as_str()) {
            Some(r) => (&r.name, &r.model, &r.provider, &r.settings),
            None => (&self.model_name, &self.model, &self.provider, &self.settings),
        }
    }

    /// Changes the reasoning choice of the session. Returns warnings.
    pub fn set_reasoning(&mut self, choice: ReasoningChoice) -> Vec<String> {
        self.reasoning = choice;
        self.settings = crate::inference::resolve(&self.config, &self.model, &self.reasoning);
        for role in self.role_models.values_mut() {
            role.settings = crate::inference::resolve(&self.config, &role.model, &self.reasoning);
        }
        self.event("reasoning", json!({"enabled": self.reasoning.enabled, "effort": self.reasoning.effort}));
        self.write_manifest();
        self.settings.warnings.clone()
    }

    /// The tool definitions that the model gets. They have the built-in text
    /// or the reference text, and the overrides of the profile.
    pub fn tool_specs(&self) -> Vec<crate::provider::ToolSpec> {
        self.tool_specs_for(self.workflow.context())
    }

    /// The tool definitions of one context. With the workflow off, the
    /// workflow tools are absent.
    // piton: Chat.specificationFirst
    pub fn tool_specs_for(&self, context: crate::workflow::Context) -> Vec<crate::provider::ToolSpec> {
        use crate::workflow::{REPAIR, RETURN, TRANSITION};
        let mut specs = self.registry.specs();
        // piton: WebResearch.permissions
        if self.ctx.web.settings().mode == crate::web::Mode::Off {
            specs.retain(|spec| !crate::tools::web::NAMES.contains(&spec.name.as_str()));
        }
        if self.spec_first() {
            let allowed = context.tools();
            specs.retain(|spec| allowed.contains(&spec.name.as_str()));
            // piton: SpecificationOnlyMode.behaviour
            if self.spec_only {
                specs.retain(|spec| ![TRANSITION, REPAIR, crate::brief::TOOL].contains(&spec.name.as_str()));
            }
            // piton: ImportAdoption.adoption
            if self.ctx.import.driven.load(std::sync::atomic::Ordering::SeqCst) {
                specs.retain(|spec| ![TRANSITION, REPAIR].contains(&spec.name.as_str()));
            }
            // piton: ImplementationLifecycle.completionBoundary
            if self.workflow.reporting() {
                specs.retain(|spec| context.reports_with(&spec.name));
            }
        } else {
            specs.retain(|spec| ![TRANSITION, REPAIR, RETURN, crate::brief::TOOL, crate::review::TOOL].contains(&spec.name.as_str()));
        }
        // piton: InstructionLibrary.selection
        // A profile can take tools away. Selection sees the same tools.
        specs.retain(|spec| !self.config.harness.tools_off.contains(&spec.name));
        // piton: InstructionLibrary.tools
        // The descriptions come from the tool guidance of the library.
        let library = self.ctx.library();
        let specification = self.spec_first() && context == crate::workflow::Context::Specification;
        // The description and the schema name only what the dispatcher of
        // the context accepts: without process, run has no background.
        let process = specs.iter().any(|spec| spec.name == "process");
        for spec in specs.iter_mut() {
            if let Some(text) = library.tool_text(&spec.name, "description") {
                spec.description = text;
            }
            if let Some(text) = library.tool_text(&spec.name, "withProcess").filter(|_| process) {
                spec.description = format!("{} {text}", spec.description);
            }
            if !process && spec.name == "run" {
                if let Some(properties) = spec.schema.get_mut("properties").and_then(|p| p.as_object_mut()) {
                    properties.remove("background");
                }
            }
            if let Some(text) = library.tool_text(&spec.name, "specificationContext").filter(|_| specification) {
                spec.description = format!("{} {text}", spec.description);
            }
        }
        crate::tools::overrides::apply(specs, &self.config.harness)
    }

    /// The selection signals of a role from the project, with the tools
    /// that its context has.
    pub fn signals_for(&self, role: crate::guidance::Role, model: &str) -> crate::guidance::Signals {
        let mut signals = crate::guidance::Signals::project(role, &self.ctx, model);
        signals.tools = Some(self.tool_names(role));
        signals.window = self.role_model(role).1.context_window;
        signals.working = self.budget().share;
        signals
    }

    /// The names of the tools of the context of a role.
    pub fn tool_names(&self, role: crate::guidance::Role) -> std::collections::BTreeSet<String> {
        use crate::guidance::Role as G;
        use crate::workflow::Context;
        let context = match role {
            G::Author if self.spec_first() => Context::Specification,
            G::Reviewer => Context::Review,
            _ => Context::Implementation,
        };
        self.tool_specs_for(context).into_iter().map(|s| s.name).collect()
    }

    /// The system prompt of the context that runs.
    pub fn current_system(&self) -> &str {
        match &self.workflow.active {
            Some(active) => match &active.review {
                Some(review) => &review.system,
                None => &active.system,
            },
            None => &self.system,
        }
    }
}
