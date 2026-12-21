//! The comparison of strategies before the author works.

use super::*;

impl Agent {
    /// True when the steps before the author apply to a message: it asks
    /// for a solution as far as the discovery knows, and the budget is open.
    // piton: StrategyComparison.moment
    pub(super) fn solution_asked(&self, text: &str) -> bool {
        // piton: RequestBrief.choice
        if self.config.before_writing == crate::understand::Choice::Off {
            return false;
        }
        if !self.spec_first() || self.ctx.import.running() || text.trim().is_empty() || self.turn.turn_cancel.is_cancelled() {
            return false;
        }
        let known = self.knowledge.of_message(text).and_then(|d| d.solution);
        if known == Some(false) {
            return false;
        }
        !matches!((self.config.limits.max_cost, self.session_cost()), (Some(limit), Some(cost)) if cost >= limit)
    }

    /// The facts of a message for the requests before the author works: the
    /// recent conversation, the specification that it concerns, and the
    /// message with the blocks of the harness.
    pub(super) async fn request_facts(&self, text: &str, message: &Message) -> String {
        let blocks: Vec<&str> = message.content.iter().filter_map(|b| if let Block::Text { text } = b { Some(text.as_str()) } else { None }).collect();
        let mut facts = format!("The recent conversation:\n{}\n\n", crate::strategy::recent(&self.conversation.messages));
        // Without a choice of the discovery, the words of the message find the
        // declarations.
        if !blocks.iter().any(|b| b.starts_with(crate::deliver::CHOSEN_ITEMS)) {
            let root = self.ctx.root.clone();
            let query = text.to_string();
            let (spec, _) = tokio::task::spawn_blocking(move || crate::guidance::specification_context(&root, &[], Some(&query), 8)).await.unwrap_or_default();
            if !spec.trim().is_empty() {
                facts.push_str(&format!("Declarations of the specification that the message concerns:\n{spec}\n\n"));
            }
        }
        facts.push_str(&format!("The message, with the facts that the harness adds in brackets and headings:\n{}", blocks.join("\n\n")));
        crate::secrets::redact(&facts, &self.ctx.secret_values)
    }

    /// Compares three strategies for a message that asks for a solution, and
    /// gives the block for the author. Nothing when there is nothing to
    /// choose, or after a failure.
    // piton: StrategyComparison
    pub(super) async fn compare_strategies(&mut self, text: &str, message: &Message, events: &UnboundedSender<AgentEvent>) -> Option<String> {
        use crate::strategy;
        if !self.config.harness.strategies || !self.solution_asked(text) {
            return None;
        }
        let library = self.ctx.library();
        self.show("strategy comparison", events);
        let facts = self.request_facts(text, message).await;
        let definition = match self.ask_data("strategies", strategy::define(&library, &facts), strategy::definition, events).await? {
            Ok(definition) => definition,
            Err(why) => return self.no_strategies(&why, events),
        };
        if definition.strategies.is_empty() {
            self.event("strategies", json!({"status": "nothing to choose"}));
            return None;
        }
        let assessment = match self.ask_data("strategy assessment", strategy::judge(&library, &facts, &definition), strategy::assessment, events).await? {
            Ok(assessment) => assessment,
            Err(why) => return self.no_strategies(&why, events),
        };
        let comparison = strategy::Comparison { definition, assessment };
        self.event("strategies", json!({"status": "compared", "comparison": comparison}));
        let _ = events.send(AgentEvent::Notice(comparison.notice()));
        Some(comparison.block(&library))
    }

    // piton: StrategyComparison.failure
    pub(super) fn no_strategies(&mut self, why: &str, events: &UnboundedSender<AgentEvent>) -> Option<String> {
        self.event("strategies", json!({"status": "failed", "why": why}));
        let _ = events.send(AgentEvent::Notice(format!("No strategies were compared: {why}. The work goes on.")));
        None
    }

    /// Makes one request whose answer is data, and asks once more after an
    /// answer that is not valid. Nothing after a cancel.
    // piton: StrategyComparison.failure
    pub(super) async fn ask_data<T>(&mut self, label: &str, prompt: Option<(String, String)>, read: impl Fn(&str) -> Result<T, String>, events: &UnboundedSender<AgentEvent>) -> Option<Result<T, String>> {
        let Some((system, user)) = prompt else { return Some(Err("the library has no instructions for it".into())) };
        let (name, model, provider, settings) = self.runtime();
        let (name, model, provider, settings) = (name.to_string(), model.clone(), provider.clone(), settings.clone());
        let timeout = std::time::Duration::from_secs(self.config.limits.request_timeout.max(1));
        let cancel = self.turn.turn_cancel.clone();
        let mut messages = vec![Message::user(user)];
        let mut failure = String::new();
        for _ in 0..crate::strategy::TRIES {
            let request = Request { model: model.id.clone(), system: system.clone(), tools: Vec::new(), messages: messages.clone(), max_tokens: settings.max_tokens, params: settings.params.clone(), options: settings.options.clone() };
            self.log_request(&request);
            let (record, result) = understand::timed(provider.as_ref(), &request, &cancel, timeout, &name, &model, label).await;
            let cancelled = record.outcome == Outcome::Cancelled;
            self.finish_request(record, events);
            let answer = match result {
                Err(_) if cancelled => return None,
                Err(error) => return Some(Err(error)),
                Ok(answer) => answer.text(),
            };
            match read(&answer) {
                Ok(found) => return Some(Ok(found)),
                Err(why) => failure = why,
            }
            if !answer.trim().is_empty() {
                messages.push(Message { role: Role::Assistant, content: vec![Block::Text { text: answer }] });
                messages.push(Message::user(format!("That answer is not valid: {failure}. Answer again in the form, with one JSON object and nothing else.")));
            }
        }
        Some(Err(failure))
    }
}
