//! The steps that turn a message into a brief. The harness runs them in
//! order before the first request of the author, so no agent can skip one.
//!
//! piton: RequestBrief.control

use std::collections::BTreeSet;
use std::time::Duration;

use super::*;
use crate::understand::{self, Brief, Reading, Researched, Topic, Learned, STEPS};

/// What the user asked and answered, for the brief and the readiness of a
/// handoff.
#[derive(Default)]
pub struct Understanding {
    /// The requests of the user since the last handoff.
    pub(super) requested: Vec<String>,
    /// The messages that nothing compared with the specification yet.
    pub(super) uncompared: Vec<String>,
    /// What the specification must settle for the brief of the request.
    pub(super) owed: Vec<String>,
    /// The question of the last brief, until the next message comes.
    pub(super) asked: Option<String>,
    /// The topics that wait for a specification to hold them.
    pub(super) unsaved: Vec<crate::understand::Learned>,
    /// The questions of the author that the user answered in these requests.
    pub(super) answered: Vec<String>,
    /// The durable constraints of the project with their declarations.
    // piton: ImplementationLifecycle.readiness
    pub constraints: crate::readiness::Constraints,
}

impl Understanding {
    /// A new conversation compares no earlier message and owes nothing.
    pub(super) fn clear(&mut self) {
        self.uncompared.clear();
        self.owed.clear();
    }

    /// A handoff took the requests and the answers since the last one.
    pub(super) fn handed_off(&mut self) {
        self.requested.clear();
        self.answered.clear();
    }
}

/// What the research of each topic shares.
struct Researcher<'a> {
    ctx: &'a ToolContext,
    provider: Arc<dyn Provider>,
    name: String,
    model: ModelConfig,
    settings: Settings,
    timeout: Duration,
    cancel: Cancel,
    /// One question to the user at a time, with the grants of the session.
    gate: tokio::sync::Mutex<&'a mut Policy>,
    approver: &'a dyn Approver,
    /// The requests for the log, when the user asked for one.
    log: Option<std::sync::Mutex<Vec<Request>>>,
    /// The cost that each topic can reach.
    share: Option<f64>,
    today: String,
    /// Whether a topic can go to the web.
    web: bool,
    /// The conversation, which shows the progress.
    events: UnboundedSender<AgentEvent>,
}

impl Researcher<'_> {
    /// Asks the user when the web mode says so. The answer holds for the
    /// session as the answer to a call of the author does.
    // piton: WebResearch.permissions
    async fn allowed(&self, action: &Action) -> Result<(), String> {
        let mut policy = self.gate.lock().await;
        loop {
            match policy.decide(action) {
                Decision::Allow => return Ok(()),
                Decision::Deny(why) => return Err(format!("Not permitted: {why}.")),
                _ => {}
            }
            let answer = self.approver.ask(action, Some("the harness researches a topic of your request")).await;
            match answer {
                Answer::Mode(mode) if mode != policy.mode => policy.mode = mode,
                Answer::Deny | Answer::Mode(_) => return Err("The user did not permit this.".into()),
                answer => {
                    policy.record(action, answer);
                    return Ok(());
                }
            }
        }
    }

    /// One line of progress in the conversation.
    // piton: TopicResearch.interface
    fn progress(&self, topic: &Topic, text: String) {
        let _ = self.events.send(AgentEvent::Notice(format!("Research · {}: {text}", topic.name)));
    }

    /// Runs one web call of the research, within its bounds.
    async fn call(&self, topic: &Topic, name: &str, input: &Value, searches: &mut usize, read: &mut BTreeSet<String>) -> (String, bool) {
        use crate::tools::web::{WebFetch, WebFind, WebSearch};
        let tool: &dyn crate::tools::Tool = match name {
            "web_search" => &WebSearch,
            "web_fetch" => &WebFetch,
            "web_find" => &WebFind,
            _ => return (format!("There is no tool {name}."), true),
        };
        let mut input = input.clone();
        let page = input.get("url").and_then(Value::as_str).and_then(|u| crate::web::normalize(u).ok());
        if name == "web_search" {
            if *searches >= understand::SEARCHES {
                return ("No search is left. Answer with what you have.".into(), true);
            }
            *searches += 1;
        } else {
            if read.len() >= understand::SOURCES && !page.as_ref().is_some_and(|p| read.contains(p)) {
                return ("No page is left. Answer with what you have.".into(), true);
            }
            // Another topic can have read the page already.
            if name == "web_fetch" && input.is_object() {
                input["again"] = json!(true);
            }
        }
        match tool.action(self.ctx, &input) {
            Err(why) => return (why, true),
            Ok(Some(action)) => {
                if let Err(why) = self.allowed(&action).await {
                    return (why, true);
                }
            }
            Ok(None) => {}
        }
        let short = |text: &str| if text.chars().count() > 80 { format!("{}…", text.chars().take(79).collect::<String>()) } else { text.to_string() };
        let shown = match (name, input.get("query").and_then(Value::as_str), page.as_deref()) {
            ("web_search", Some(query), _) => Some(format!("searching for \"{}\"", short(query))),
            ("web_fetch", _, Some(page)) => Some(format!("reading {}", short(page.trim_start_matches("https://").trim_start_matches("http://")))),
            ("web_find", _, Some(page)) => Some(format!("looking through {}", short(page.trim_start_matches("https://").trim_start_matches("http://")))),
            _ => None,
        };
        if let Some(text) = shown {
            self.progress(topic, text);
        }
        let output = tool.run(self.ctx, &input, &self.cancel).await;
        if !output.is_error && name != "web_search" {
            read.extend(page);
        }
        (output.content, output.is_error)
    }

    /// Looks a topic up in the knowledge, and researches what is missing.
    /// Gives the records of the requests too.
    // piton: TopicResearch.lookup
    async fn topic(&self, library: &crate::guidance::Library, tree: &crate::tree::Tree, topic: &Topic, chosen: &[String]) -> (Result<Learned, String>, Vec<Record>) {
        let words = format!("{} {}", topic.name, topic.questions.join(" "));
        let found = tree.search(&words, understand::CANDIDATES * 3, understand::CANDIDATES * 3);
        let searched = found.iter().filter(|m| m.source == crate::tree::Source::Knowledge && !m.branch).map(|m| m.id);
        // The words of a topic are general. The entries of the request come first.
        let mut names: Vec<&str> = Vec::new();
        for name in chosen.iter().map(String::as_str).chain(searched) {
            if !names.contains(&name) && library.get(name).is_some() {
                names.push(name);
            }
        }
        let known: Vec<(String, String)> = names.iter().filter_map(|n| library.get(n)).map(|e| (e.name.clone(), format!("{}\n\n{}", e.summary, e.text))).take(understand::CANDIDATES * 2).collect();
        let names: Vec<String> = known.iter().map(|(n, _)| n.clone()).collect();
        let looked = if names.is_empty() { "nothing in the knowledge is near it".to_string() } else { format!("looking in the knowledge: {}", names.join(", ")) };
        self.progress(topic, looked);
        let web = self.web;
        let mut records = Vec::new();
        let Some((system, text)) = understand::research(library, topic, &known, &self.today, web) else { return (Err("the library has no instructions for it".into()), records) };
        let specs: Vec<crate::provider::ToolSpec> = if web {
            use crate::tools::{web::{WebFetch, WebFind, WebSearch}, Tool};
            [WebSearch.spec(), WebFetch.spec(), WebFind.spec()].into_iter().map(|mut s| {
                s.description = library.tool_text(&s.name, "description").unwrap_or(s.description);
                s
            }).collect()
        } else {
            Vec::new()
        };
        let mut messages = vec![Message::user(text)];
        let (mut searches, mut read, mut wrong, mut spent) = (0, BTreeSet::new(), 0, 0.0);
        for _ in 0..STEPS {
            if self.share.is_some_and(|s| spent >= s) {
                return (Err("the cost budget is spent".into()), records);
            }
            let request = Request { model: self.model.id.clone(), system: system.clone(), tools: specs.clone(), messages: messages.clone(), max_tokens: self.settings.max_tokens, params: self.settings.params.clone(), options: self.settings.options.clone() };
            if let Some(log) = &self.log {
                log.lock().unwrap().push(request.clone());
            }
            let (record, result) = timed(self.provider.as_ref(), &request, &self.cancel, self.timeout, &self.name, &self.model, "topic research").await;
            spent += record.cost.unwrap_or(0.0);
            records.push(record);
            let message = match result {
                Err(why) => return (Err(why), records),
                Ok(message) => message,
            };
            let calls: Vec<(String, String, Value)> = message.content.iter().filter_map(|b| if let Block::ToolUse { id, name, input } = b { Some((id.clone(), name.clone(), input.clone())) } else { None }).collect();
            let answer = message.text();
            if !message.content.is_empty() {
                messages.push(message);
            }
            if calls.is_empty() {
                match understand::learned(&answer, &names, &read) {
                    Ok(learned) => return (Ok(learned), records),
                    Err(why) => {
                        wrong += 1;
                        if wrong >= crate::strategy::TRIES {
                            return (Err(if web { why } else { "the web research is off".into() }), records);
                        }
                        messages.push(Message::user(format!("That answer is not valid: {why}. Answer again in the form, with one JSON object and nothing else.")));
                    }
                }
                continue;
            }
            let mut results = Vec::new();
            for (id, name, input) in calls {
                let (content, is_error) = self.call(topic, &name, &input, &mut searches, &mut read).await;
                results.push(Block::ToolResult { id, content, is_error });
            }
            messages.push(Message { role: Role::User, content: results });
        }
        (Err(format!("no answer after {STEPS} requests")), records)
    }
}

/// Makes one request and gives its record with the answer.
pub(super) async fn timed(provider: &dyn Provider, request: &Request, cancel: &Cancel, timeout: Duration, name: &str, model: &ModelConfig, label: &str) -> (Record, Result<Message, String>) {
    let started = Instant::now();
    let mut ignore = |_event: Event| {};
    let result = tokio::time::timeout(timeout, provider.stream(request, cancel, &mut ignore)).await;
    let (usage, outcome) = match &result {
        Ok(Ok(answer)) => (Some(answer.usage.clone()).filter(|u| u.is_reported()), Outcome::Completed),
        Ok(Err(ProviderError::Cancelled { .. })) => (None, Outcome::Cancelled),
        _ => (None, Outcome::Failed),
    };
    let size = usage::estimate_tokens(&request.system) + request.messages.iter().map(|m| usage::estimate_tokens(&m.text())).sum::<u64>();
    let cost = usage.as_ref().and_then(|u| usage::cost(u, model.pricing.as_ref()));
    let estimated = usage.is_none();
    let record = Record { model: name.into(), usage: usage.unwrap_or_else(|| Usage { input: Some(size), ..Usage::default() }), estimated, outcome, elapsed_ms: started.elapsed().as_millis() as u64, first_event_ms: None, cost, role: Some(label.into()), handoff: None };
    let answer = match result {
        Err(_) => Err(format!("no answer in {} seconds", timeout.as_secs())),
        Ok(Err(error)) => Err(error.to_string()),
        Ok(Ok(answer)) => Ok(answer.message),
    };
    (record, answer)
}

/// What the brief says about a message, for the steps after it.
pub(super) enum Understood {
    /// Nothing to choose: no strategies follow.
    Nothing,
    /// No brief: the step failed or is off.
    Plain,
    Block(String),
}

impl Agent {
    /// Writes the brief of a message: what it means, what is not known yet,
    /// the research of that, and the whole brief with the findings.
    // piton: RequestBrief
    pub(super) async fn understand(&mut self, text: &str, message: &Message, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> Understood {
        let asked = self.understanding.asked.take();
        if !self.config.harness.brief || !self.solution_asked(text) {
            return Understood::Plain;
        }
        self.show("understanding the request", events);
        let library = self.ctx.library();
        let tree = crate::tree::current(&self.ctx, crate::tree::WAIT).await;
        let knowledge: String = tree.search(text, 24, 24).iter().filter(|m| m.source == crate::tree::Source::Knowledge && !m.branch).map(|m| format!("- {}: {}\n", m.id, m.sentence)).collect();
        let mut facts = self.request_facts(text, message).await;
        // piton: RequestBrief.result
        if let Some(question) = asked {
            facts.push_str(&format!("\n\nThe question that the user was asked just before this message:\n{question}"));
        }
        let known = |name: &str| library.get(name).is_some();
        // An earlier message can hold the words that this one refers to.
        let spoken = self.understanding.requested.iter().map(String::as_str).chain([text]).collect::<Vec<_>>().join(" . ");
        let read = |answer: &str| understand::reading(answer, &spoken, known);
        let brief = match self.ask_data("request brief", understand::ask(&library, &facts, &knowledge, None), read, events).await {
            None => return Understood::Plain,
            Some(Err(why)) => {
                self.event("brief-request", json!({"status": "failed", "why": why}));
                let _ = events.send(AgentEvent::Notice(format!("No brief was written for your request: {why}. The work goes on from your message alone.")));
                return Understood::Plain;
            }
            Some(Ok(Reading::Other)) => return Understood::Nothing,
            Some(Ok(Reading::Clear)) => {
                self.understanding.owed.clear();
                return Understood::Nothing;
            }
            Some(Ok(Reading::Open(brief))) => brief,
        };
        let researched = self.learn(&brief, &library, &tree, events, approver).await;
        if self.turn.turn_cancel.is_cancelled() {
            return Understood::Plain;
        }
        let mut last = brief;
        if researched.iter().any(|r| r.learned.is_ok()) {
            self.show("understanding the request", events);
            // The first brief stands with the findings when this one fails.
            if let Some(Ok(Reading::Open(whole))) = self.ask_data("request brief", understand::ask(&library, &facts, &knowledge, Some((&last, &researched))), read, events).await {
                last = whole;
            }
        }
        last.topics.clear();
        self.understanding.owed = last.obligations();
        self.understanding.asked = last.question.clone();
        self.event("brief-request", json!({"status": "written", "message": text, "brief": last, "topics": researched, "owed": self.understanding.owed}));
        let _ = events.send(AgentEvent::Notice(last.notice(&researched)));
        Understood::Block(last.block(&self.ctx.library(), &researched))
    }

    /// Learns the topics of a brief at the same time, and keeps the result
    /// as knowledge of the project.
    // piton: TopicResearch
    async fn learn(&mut self, brief: &Brief, library: &crate::guidance::Library, tree: &crate::tree::Tree, events: &UnboundedSender<AgentEvent>, approver: &dyn Approver) -> Vec<Researched> {
        if brief.topics.is_empty() {
            return Vec::new();
        }
        let names: Vec<&str> = brief.topics.iter().map(|t| t.name.as_str()).collect();
        // piton: TopicResearch.lookup
        let found = self.task_discovery();
        let picked = found.iter().flat_map(|f| f.primary.iter().chain(f.supporting.iter())).map(|c| c.name.clone());
        let chosen: Vec<String> = brief.knowledge.iter().cloned().chain(picked).collect();
        self.show(&format!("researching {}", names.join(", ")), events);
        let left = self.config.limits.max_cost.map(|limit| (limit - self.session_cost().unwrap_or(0.0)).max(0.0) / names.len() as f64);
        let (name, model, provider, settings) = self.runtime();
        let (name, model, provider, settings) = (name.to_string(), model.clone(), provider.clone(), settings.clone());
        // The pages count as read for the research and not for the author.
        let seen = self.ctx.web_seen.lock().unwrap().clone();
        let mode = self.policy.mode;
        let ctx = self.ctx.clone();
        let (results, logged) = {
            let researcher = Researcher {
                ctx: &ctx,
                provider,
                name,
                model,
                settings,
                timeout: Duration::from_secs(self.config.limits.request_timeout.max(1)),
                cancel: self.turn.turn_cancel.clone(),
                gate: tokio::sync::Mutex::new(&mut self.policy),
                approver,
                log: self.config.log_requests.as_ref().map(|_| Default::default()),
                share: left,
                today: understand::today(),
                events: events.clone(),
                web: self.config.before_writing == understand::Choice::Auto && self.ctx.web.settings().mode != crate::web::Mode::Off,
            };
            let results = futures::future::join_all(brief.topics.iter().map(|t| researcher.topic(library, tree, t, &chosen))).await;
            (results, researcher.log.map(|l| l.into_inner().unwrap()).unwrap_or_default())
        };
        for (n, request) in logged.iter().enumerate() {
            self.log_request_as(request, &format!("-topic-{n:02}"));
        }
        *self.ctx.web_seen.lock().unwrap() = seen;
        let chosen = self.policy.mode;
        if chosen != mode {
            self.policy.mode = mode;
            self.set_mode(chosen);
        }
        let mut out = Vec::new();
        for (topic, (learned, records)) in brief.topics.iter().zip(results) {
            for record in records {
                self.finish_request(record, events);
            }
            out.push(Researched { topic: topic.clone(), learned, saved: None });
        }
        if self.turn.turn_cancel.is_cancelled() {
            return out;
        }
        for one in &mut out {
            let Ok(learned) = &mut one.learned else { continue };
            if learned.status == understand::Status::Known {
                continue;
            }
            one.saved = Some(if self.spec.blank {
                self.understanding.unsaved.retain(|l| l.name != learned.name);
                self.understanding.unsaved.push(learned.clone());
                Err("it waits for the first change of the specification".into())
            } else {
                self.keep_learned(learned)
            });
        }
        out
    }

    /// Writes one topic into the knowledge of the project.
    // piton: TopicResearch.knowledge
    fn keep_learned(&mut self, learned: &mut Learned) -> Result<String, String> {
        if self.policy.mode == Mode::ReadOnly {
            return Err("the session is read-only".into());
        }
        let library = self.ctx.library();
        let file = understand::keep(&self.ctx.root, learned, |name| library.get(name).is_some(), &understand::today())?;
        self.conversation.invalidate(&[file.clone()], "the research of the harness");
        self.ctx.reload_guidance();
        self.event("knowledge", json!({"file": file, "name": learned.name}));
        Ok(file)
    }

    /// Takes back what an earlier run of the session left open: the points of
    /// the brief, and the topics that no file holds yet.
    // piton: RequestBrief.result
    pub(super) fn restore_brief(&mut self, kind: &str, detail: &str) {
        let Ok(detail) = serde_json::from_str::<Value>(detail) else { return };
        match kind {
            "brief-request" if detail["status"] == "written" => {
                self.understanding.owed = serde_json::from_value(detail["owed"].clone()).unwrap_or_default();
                self.understanding.asked = detail["brief"]["question"].as_str().map(str::to_string);
                let topics: Vec<Researched> = serde_json::from_value(detail["topics"].clone()).unwrap_or_default();
                for one in topics.into_iter().filter(|t| self.spec.blank && matches!(t.saved, Some(Err(_)))) {
                    self.understanding.unsaved.extend(one.learned.ok());
                }
            }
            "brief-check" => self.understanding.owed.clear(),
            "knowledge" => {
                self.understanding.asked = None;
                self.understanding.unsaved.retain(|l| detail["name"] != l.name.as_str());
            }
            _ => {}
        }
    }

    /// Writes the topics that waited for a specification.
    // piton: TopicResearch.knowledge
    pub(super) fn keep_waiting(&mut self, events: &UnboundedSender<AgentEvent>) {
        if self.spec.blank {
            return;
        }
        for mut learned in std::mem::take(&mut self.understanding.unsaved) {
            let text = match self.keep_learned(&mut learned) {
                Ok(file) => format!("The research on {} is kept in {file}.", learned.name),
                Err(why) => format!("The research on {} is not kept: {why}.", learned.name),
            };
            let _ = events.send(AgentEvent::Notice(text));
        }
    }

    /// True when the author ends its work and the specification leaves a
    /// point of the brief open. The turn goes on once.
    // piton: RequestBrief.control
    pub(super) async fn author_left_brief(&mut self, events: &UnboundedSender<AgentEvent>) -> bool {
        if self.understanding.owed.is_empty() || !self.spec_first() || !self.workflow.specified || self.workflow.implementing() || self.workflow.invalid.is_some() {
            return false;
        }
        let Some((_, declarations)) = self.changed_declarations().await else { return false };
        let owed = std::mem::take(&mut self.understanding.owed);
        let shown = self.workflow.shown.clone();
        self.show("checking the specification against the brief", events);
        let library = self.ctx.library();
        let count = owed.len();
        let answer = self.ask_data("brief check", understand::check(&library, &owed, &declarations), |text| understand::missing(text, count), events).await;
        self.show(&shown, events);
        let missing = match answer {
            None => return false,
            Some(Err(why)) => {
                self.event("brief-check", json!({"failure": why}));
                let _ = events.send(AgentEvent::Notice(format!("Nothing compared the specification with the brief: {why}.")));
                return false;
            }
            Some(Ok(missing)) => missing,
        };
        let list: String = missing.iter().map(|(n, why)| format!("- {}{}\n", owed[*n], if why.is_empty() { String::new() } else { format!(" ({why})") })).collect();
        self.event("brief-check", json!({"items": count, "missing": missing.iter().map(|(n, why)| json!({"item": owed[*n], "why": why})).collect::<Vec<_>>()}));
        if list.is_empty() {
            return false;
        }
        let _ = events.send(AgentEvent::Notice(format!("The specification leaves these points open. The author looks at:\n{}", list.trim_end())));
        let next = library.recovery("brief-gaps", None).map(|(_, next)| next).unwrap_or_default();
        let message = Message { role: Role::User, content: vec![Block::Text { text: format!("[Harness: the specification was compared with the brief of the request. These points seem not to be settled:\n{list}{next}]") }] };
        self.conversation.push(message.clone());
        self.save(Entry::Message { message });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expertise_tests::asking;
    use crate::knowledge_tests::empty_project;

    // piton: RequestBrief.result
    #[tokio::test]
    async fn a_resumed_session_keeps_what_the_brief_left_open() {
        let (mut agent, _) = asking(&empty_project("brief-resume"), "deterministic", Vec::new());
        agent.restore_brief("brief-request", &json!({"status": "written", "owed": ["ONE"], "topics": [], "brief": {"question": "Phone or computer?"}}).to_string());
        assert_eq!(agent.understanding.asked.as_deref(), Some("Phone or computer?"));
        assert_eq!(agent.understanding.owed, vec!["ONE".to_string()]);
        agent.restore_brief("brief-check", "{}");
        assert!(agent.understanding.owed.is_empty());
    }
}
