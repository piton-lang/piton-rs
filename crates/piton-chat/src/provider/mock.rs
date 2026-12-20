//! Providers that give scripted or demo responses. Tests and the `--demo`
//! option use them. They never use the network.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::{BoxFuture, Event, Message, Provider, ProviderError, Request, Response, Stop, Usage};
use crate::provider::Block;
use piton_source::process::Cancel;

/// One scripted step.
pub enum Step {
    Reply(Response),
    Fail(ProviderError),
    /// Streams the text slowly until a cancel comes.
    Hang(String),
    /// The implementer accounts for its whole task with some changed files,
    /// then ends with the text. Without files, the ones that it edited.
    #[cfg(test)]
    Done(String, Vec<String>),
    /// Runs the action, such as a change of a file outside the agent, then
    /// gives the step.
    Before(Box<dyn FnOnce() + Send>, Box<Step>),
}

#[derive(Default)]
pub struct Mock {
    steps: Mutex<VecDeque<Step>>,
    /// The requests that the provider received, for assertions.
    pub requests: Mutex<Vec<Request>>,
    /// The final text after `Step::Done`. It also answers the one request of
    /// the harness for a missing connection, which uses no step.
    #[cfg(test)]
    ended: Mutex<Option<String>>,
    /// The answers to the selections of handoffs. Without one, nothing
    /// fits. These requests use no step and are not in `requests`.
    #[cfg(test)]
    pub handoffs: Mutex<VecDeque<String>>,
    /// The answers to the first of two equal walks of a selection, each with
    /// its request. The second walk gets it too and uses no step.
    #[cfg(test)]
    walked: Mutex<Vec<(String, Step)>>,
    /// Other answers for the second walks.
    #[cfg(test)]
    pub second: Mutex<VecDeque<Step>>,
    /// The protocol that the mock stands for, such as `openai`. Empty means
    /// `mock`.
    pub protocol: &'static str,
}

impl Mock {
    pub fn new(steps: Vec<Step>) -> Mock {
        Mock { steps: Mutex::new(steps.into()), ..Mock::default() }
    }

    /// The mock with the history rules of another protocol.
    pub fn speaking(mut self, protocol: &'static str) -> Mock {
        self.protocol = protocol;
        self
    }

    pub fn text(text: &str) -> Step {
        Step::Reply(Response {
            message: Message { role: super::Role::Assistant, content: vec![Block::Text { text: text.into() }] },
            stop: Stop::EndTurn,
            usage: Usage { input: Some(100), output: Some(10), cache_read: Some(0), cache_write: Some(0), reasoning: None },
            model: None,
            request_id: None,
        })
    }

    pub fn tool(id: &str, name: &str, input: serde_json::Value) -> Step {
        Step::Reply(Response {
            message: Message {
                role: super::Role::Assistant,
                content: vec![Block::ToolUse { id: id.into(), name: name.into(), input }],
            },
            stop: Stop::ToolUse,
            usage: Usage { input: Some(100), output: Some(10), cache_read: Some(50), cache_write: Some(0), reasoning: None },
            model: None,
            request_id: None,
        })
    }

    /// A text and one tool call in one response, as a model that says what
    /// it does next.
    pub fn say(text: &str, id: &str, name: &str, input: serde_json::Value) -> Step {
        let Step::Reply(mut response) = Mock::tool(id, name, input) else { unreachable!() };
        response.message.content.insert(0, Block::Text { text: text.into() });
        Step::Reply(response)
    }

    /// The end of an implementer that did its whole task.
    #[cfg(test)]
    pub fn done(text: &str) -> Step {
        Step::Done(text.into(), Vec::new())
    }

    #[cfg(test)]
    pub fn done_with(text: &str, files: &[&str]) -> Step {
        Step::Done(text.into(), files.iter().map(|f| f.to_string()).collect())
    }

    /// Several tool calls in one response.
    pub fn tools(calls: &[(&str, &str, serde_json::Value)]) -> Step {
        Step::Reply(Response {
            message: Message {
                role: super::Role::Assistant,
                content: calls
                    .iter()
                    .map(|(id, name, input)| Block::ToolUse { id: id.to_string(), name: name.to_string(), input: input.clone() })
                    .collect(),
            },
            stop: Stop::ToolUse,
            usage: Usage { input: Some(100), output: Some(10), cache_read: None, cache_write: None, reasoning: None },
            model: None,
            request_id: None,
        })
    }
}

/// The accounting of every declaration that the task names. It reads all
/// requests of the handoff, because a renewal drops the earlier ones.
#[cfg(test)]
fn account(requests: &[Request], mut files: Vec<String>) -> Step {
    let start = requests.iter().rposition(|r| r.system.contains("Your role: the specification author")).map(|i| i + 1).unwrap_or(0);
    let messages = || requests[start..].iter().filter(|r| r.system.contains("Your role: the implementer")).flat_map(|r| &r.messages);
    let mut names: Vec<String> = Vec::new();
    for text in messages().map(|m| m.user_text()) {
        for line in text.lines() {
            for label in ["Changed declarations: ", "Affected through other declarations: ", "Declarations that the code must obey: "] {
                let Some(list) = line.strip_prefix(label) else { continue };
                for item in list.trim_end_matches('.').split(", ") {
                    let name = item.split([' ', '.']).next().unwrap_or(item).to_string();
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
    }
    if files.is_empty() {
        let refused: Vec<&String> = messages().flat_map(|m| &m.content).filter_map(|b| match b { Block::ToolResult { id, is_error: true, .. } => Some(id), _ => None }).collect();
        for (id, _, input) in messages().flat_map(|m| m.tool_uses()).filter(|(_, name, _)| *name == "edit") {
            for path in input["changes"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()) {
                if !refused.iter().any(|r| *r == id) && !files.iter().any(|f| f == path) {
                    files.push(path.to_string());
                }
            }
        }
    }
    Mock::tool("account", crate::accounting::TOOL, serde_json::json!({"groups": [{"declarations": names, "state": "implemented", "explanation": "the files deliver it", "files": files}]}))
}

impl Provider for Mock {
    fn protocol(&self) -> &'static str {
        if self.protocol.is_empty() { "mock" } else { self.protocol }
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a Cancel,
        on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>> {
        Box::pin(async move {
            #[cfg(test)]
            if request.messages.iter().any(|m| m.text().contains(crate::selector::WORK)) {
                let answer = self.handoffs.lock().unwrap().pop_front().unwrap_or_else(|| r#"{"primary": []}"#.into());
                let Step::Reply(response) = Mock::text(&answer) else { unreachable!() };
                return Ok(response);
            }
            #[cfg(test)]
            let walk = request.messages.first().filter(|m| m.text().contains("The map of the knowledge tree:")).map(|_| serde_json::to_string(&request.messages).unwrap());
            #[cfg(test)]
            let twin = {
                let mut walked = self.walked.lock().unwrap();
                let equal = walked.iter().position(|(asked, _)| Some(asked) == walk.as_ref());
                equal.map(|at| walked.remove(at).1).map(|step| self.second.lock().unwrap().pop_front().unwrap_or(step))
            };
            #[cfg(not(test))]
            let twin: Option<Step> = None;
            if let Some(step) = twin {
                return give(step, cancel, on_event).await;
            }
            self.requests.lock().unwrap().push(request.clone());
            #[cfg(test)]
            if request.messages.last().is_some_and(|m| m.user_text().contains("has claims without a connection")) {
                let ended = self.ended.lock().unwrap().take();
                if let Some(text) = ended {
                    self.steps.lock().unwrap().push_front(Mock::text(&text));
                }
            }
            let mut step = self.steps.lock().unwrap().pop_front();
            while let Some(Step::Before(action, next)) = step {
                action();
                step = Some(*next);
            }
            #[cfg(test)]
            if let Some(Step::Done(text, files)) = step {
                self.steps.lock().unwrap().push_front(Mock::text(&text));
                *self.ended.lock().unwrap() = Some(text);
                step = Some(account(&self.requests.lock().unwrap(), files));
            }
            let Some(step) = step else {
                return Err(ProviderError::Protocol("the mock provider has no more responses".into()));
            };
            #[cfg(test)]
            if let Some(asked) = walk {
                let same = match &step {
                    Step::Reply(response) => Some(Step::Reply(response.clone())),
                    Step::Fail(error) => Some(Step::Fail(error.clone())),
                    Step::Hang(text) => Some(Step::Hang(text.clone())),
                    _ => None,
                };
                self.walked.lock().unwrap().extend(same.map(|step| (asked, step)));
            }
            give(step, cancel, on_event).await
        })
    }
}

/// Gives a step as a provider does.
async fn give(step: Step, cancel: &Cancel, on_event: &mut (dyn FnMut(Event) + Send)) -> Result<Response, ProviderError> {
    match step {
        #[cfg(test)]
        Step::Done(..) => unreachable!(),
        Step::Before(..) => unreachable!(),
        Step::Fail(error) => Err(error),
        Step::Reply(response) => {
            for block in &response.message.content {
                match block {
                    Block::Text { text } => on_event(Event::Text(text.clone())),
                    Block::ToolUse { id, name, .. } => on_event(Event::ToolStart { id: id.clone(), name: name.clone() }),
                    _ => {}
                }
            }
            Ok(response)
        }
        Step::Hang(text) => {
            on_event(Event::Text(text.clone()));
            cancel.cancelled().await;
            Err(ProviderError::Cancelled {
                partial: Message { role: super::Role::Assistant, content: vec![Block::Text { text }] },
                usage: Usage::default(),
            })
        }
    }
}

/// An offline provider for `piton chat --demo`. It uses no network and no
/// model. It streams a short answer slowly, so that the interface,
/// cancellation and permission questions can be tried without cost.
///
/// A user message that starts with `!read <path>`, `!run <command>` or
/// `!write <path> <text>` makes it call that tool. After the result, it
/// writes a short reply.
pub struct Demo;

impl Demo {
    fn call(text: &str) -> Option<(String, serde_json::Value)> {
        let text = text.trim();
        let (word, rest) = text.split_once(' ')?;
        let rest = rest.trim();
        match word {
            "!read" => Some(("read".into(), serde_json::json!({"path": rest}))),
            "!run" => Some(("run".into(), serde_json::json!({"command": rest}))),
            // Any tool, with JSON input: `!tool guidance_query {"name": "X"}`.
            "!tool" => {
                let (name, input) = rest.split_once(' ').unwrap_or((rest, "{}"));
                Some((name.to_string(), serde_json::from_str(input).unwrap_or(serde_json::json!({}))))
            }
            "!write" => {
                let (path, content) = rest.split_once(' ').unwrap_or((rest, ""));
                Some(("edit".into(), serde_json::json!({"changes": [{"op": "write", "path": path, "content": format!("{content}\n")}]})))
            }
            _ => None,
        }
    }
}

impl Provider for Demo {
    fn protocol(&self) -> &'static str {
        "demo"
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a Cancel,
        on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>> {
        Box::pin(async move {
            let last = request.messages.last();
            let tool_result = last.and_then(|m| {
                m.content.iter().find_map(|b| match b {
                    Block::ToolResult { content, is_error, .. } => Some((content.clone(), *is_error)),
                    _ => None,
                })
            });
            let user_text = last.map(|m| m.user_text()).unwrap_or_default();
            let input_tokens = (request.system.len() + serde_json::to_string(&request.messages).map(|s| s.len()).unwrap_or(0)) as u64 / 4;
            let usage = |output: u64| Usage { input: Some(input_tokens), output: Some(output), cache_read: None, cache_write: None, reasoning: None };
            if tool_result.is_none() {
                if let Some((name, input)) = user_text.lines().last().and_then(Demo::call) {
                    let id = format!("demo-{}", request.messages.len());
                    on_event(Event::ToolStart { id: id.clone(), name: name.clone() });
                    return Ok(Response {
                        message: Message { role: super::Role::Assistant, content: vec![Block::ToolUse { id, name, input }] },
                        stop: Stop::ToolUse,
                        usage: usage(20),
                        model: Some("demo".into()),
                        request_id: None,
                    });
                }
            }
            let text = match tool_result {
                Some((content, true)) => format!("The tool call failed:\n\n```text\n{}\n```\n", content.lines().take(12).collect::<Vec<_>>().join("\n")),
                Some((content, false)) => format!(
                    "The tool returned {} lines. The first lines:\n\n```text\n{}\n```\n",
                    content.lines().count(),
                    content.lines().take(8).collect::<Vec<_>>().join("\n")
                ),
                None => format!(
                    "This is the **offline demo** provider. No model saw your message, and nothing was sent anywhere.\n\nYou wrote {} characters. Try:\n\n- `!read <path>` to read a file\n- `!run <command>` to run a command (it asks first in edit mode)\n- `!write <path> <text>` to write a file\n- `!tool <name> <json>` to call any tool\n- `Esc` while this text streams, to interrupt it\n",
                    user_text.chars().count()
                ),
            };
            let mut sent = String::new();
            for word in text.split_inclusive(' ') {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        return Err(ProviderError::Cancelled {
                            partial: Message { role: super::Role::Assistant, content: vec![Block::Text { text: sent }] },
                            usage: Usage::default(),
                        });
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_millis(25)) => {}
                }
                on_event(Event::Text(word.to_string()));
                sent.push_str(word);
            }
            Ok(Response {
                message: Message { role: super::Role::Assistant, content: vec![Block::Text { text }] },
                stop: Stop::EndTurn,
                usage: usage(sent.len() as u64 / 4),
                model: Some("demo".into()),
                request_id: None,
            })
        })
    }
}
