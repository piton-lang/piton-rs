//! The OpenAI Chat Completions protocol, with streaming. OpenAI,
//! DeepSeek, OpenRouter, vLLM, llama.cpp, Ollama and many other servers
//! speak it. A server that caches prompts reports the cached tokens in
//! `prompt_tokens_details.cached_tokens` (or `prompt_cache_hit_tokens` for
//! DeepSeek); the harness never assumes a cache that is not reported.

use futures::StreamExt;
use serde_json::{json, Map, Value};

use super::{sse, Assembler, Block, BoxFuture, Event, Partial, Provider, ProviderError, Request, Response, Role, Stop, Usage};
use crate::config::Kind;
use piton_source::process::Cancel;

pub struct OpenAi {
    pub base_url: String,
    /// `None` for a local server without a key.
    pub key: Option<String>,
    pub client: reqwest::Client,
    /// Extra headers from the user configuration, such as the
    /// `HTTP-Referer` of OpenRouter.
    pub headers: Vec<(String, String)>,
}

/// The request body. The fields for reasoning and the output limit depend
/// on the dialect of the provider:
///
/// - DeepSeek: `thinking: {type}` and `reasoning_effort`; the reasoning of
///   each earlier assistant turn goes back as `reasoning_content`, which
///   the API needs when the request has tools;
/// - OpenAI: `reasoning_effort` and `max_completion_tokens`;
/// - OpenRouter: `reasoning: {effort}` or `reasoning: {enabled}`;
/// - generic servers: only the temperature and top_p that the user set.
///
/// User text blocks are separate texts, so they join with a blank line.
pub fn body(request: &Request) -> Value {
    let kind = request.params.kind;
    let mut messages = Vec::new();
    if !request.system.is_empty() {
        messages.push(json!({"role": "system", "content": request.system}));
    }
    for message in &request.messages {
        match message.role {
            Role::User => {
                // Each tool result is a message of its own.
                for block in &message.content {
                    if let Block::ToolResult { id, content, is_error } = block {
                        let content = if *is_error { super::error_text_of_result(content) } else { content.clone() };
                        messages.push(json!({"role": "tool", "tool_call_id": id, "content": content}));
                    }
                }
                let text = message.joined("\n\n");
                if !text.is_empty() {
                    messages.push(json!({"role": "user", "content": text}));
                }
            }
            Role::Assistant => {
                let mut value = json!({"role": "assistant", "content": message.text()});
                let calls: Vec<Value> = message
                    .tool_uses()
                    .into_iter()
                    .map(|(id, name, input)| {
                        let input = if input.get("__invalid_json").is_some() { json!({}) } else { input.clone() };
                        json!({"id": id, "type": "function", "function": {"name": name, "arguments": input.to_string()}})
                    })
                    .collect();
                if !calls.is_empty() {
                    value["tool_calls"] = Value::Array(calls);
                }
                // Reasoning with a signature came from Anthropic; it does
                // not go to another provider.
                let reasoning: String = message
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        Block::Thinking { text, signature: None } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                if !reasoning.is_empty() {
                    value["reasoning_content"] = json!(reasoning);
                }
                messages.push(value);
            }
        }
    }
    let params = &request.params;
    let mut body = Map::new();
    body.insert("model".into(), json!(request.model));
    body.insert("messages".into(), Value::Array(messages));
    body.insert("stream".into(), json!(true));
    body.insert("stream_options".into(), json!({"include_usage": true}));
    let limit_field = if kind == Kind::OpenAi { "max_completion_tokens" } else { "max_tokens" };
    body.insert(limit_field.into(), json!(request.max_tokens));
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| json!({"type": "function", "function": {"name": tool.name, "description": tool.description, "parameters": tool.schema}}))
            .collect();
        body.insert("tools".into(), Value::Array(tools));
        if let Some(parallel) = params.parallel_tool_calls {
            body.insert("parallel_tool_calls".into(), json!(parallel));
        }
    }
    match kind {
        Kind::DeepSeek => {
            if let Some(enabled) = params.reasoning {
                body.insert("thinking".into(), json!({"type": if enabled { "enabled" } else { "disabled" }}));
            }
            if params.reasoning != Some(false) {
                if let Some(effort) = &params.effort {
                    body.insert("reasoning_effort".into(), json!(effort));
                }
            }
        }
        Kind::OpenAi => {
            if let Some(effort) = &params.effort {
                body.insert("reasoning_effort".into(), json!(effort));
            }
        }
        Kind::OpenRouter => match (params.reasoning, &params.effort) {
            (Some(false), _) => {
                body.insert("reasoning".into(), json!({"enabled": false}));
            }
            (_, Some(effort)) => {
                body.insert("reasoning".into(), json!({"effort": effort}));
            }
            (Some(true), None) => {
                body.insert("reasoning".into(), json!({"enabled": true}));
            }
            (None, None) => {}
        },
        Kind::Generic | Kind::Anthropic => {}
    }
    if let Some(value) = params.temperature {
        body.insert("temperature".into(), json!(value));
    }
    if let Some(value) = params.top_p {
        body.insert("top_p".into(), json!(value));
    }
    for (key, value) in &request.options {
        body.insert(key.clone(), value.clone());
    }
    Value::Object(body)
}

/// What identifies a tool call in the deltas of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CallKey {
    Index(u64),
    Id(String),
}

#[derive(Default)]
pub struct Decoder {
    pub(crate) assembler: Assembler,
    /// The index of the text block, the reasoning block, and each tool
    /// call (by its index in the protocol, or by its id when a server
    /// sends no index).
    text: Option<usize>,
    thinking: Option<usize>,
    tools: Vec<(CallKey, usize)>,
    next: usize,
    pub usage: Usage,
    pub stop: Option<Stop>,
    pub model: Option<String>,
    pub id: Option<String>,
    pub done: bool,
}

impl Decoder {
    fn slot(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }

    pub fn event(&mut self, data: &str, on_event: &mut (dyn FnMut(Event) + Send)) -> Result<(), ProviderError> {
        if data.trim() == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let value: Value = serde_json::from_str(data).map_err(|e| ProviderError::Protocol(format!("{e}: {data}")))?;
        if let Some(error) = value.get("error") {
            let message = error.get("message").and_then(Value::as_str).unwrap_or("stream error").to_string();
            return Err(ProviderError::Http { status: 500, message, retryable: false });
        }
        if self.model.is_none() {
            self.model = value.get("model").and_then(Value::as_str).map(str::to_string);
            self.id = value.get("id").and_then(Value::as_str).map(str::to_string);
        }
        if let Some(usage) = value.get("usage").filter(|u| u.is_object()) {
            let get = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64);
            let prompt = get("/prompt_tokens");
            let cached = get("/prompt_tokens_details/cached_tokens").or_else(|| get("/prompt_cache_hit_tokens"));
            self.usage.input = prompt.map(|p| p.saturating_sub(cached.unwrap_or(0)));
            self.usage.cache_read = cached;
            self.usage.output = get("/completion_tokens");
            self.usage.reasoning = get("/completion_tokens_details/reasoning_tokens");
        }
        let Some(choice) = value.get("choices").and_then(Value::as_array).and_then(|c| c.first()) else {
            return Ok(());
        };
        let delta = &choice["delta"];
        let reasoning = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(piece) = reasoning {
            let index = match self.thinking {
                Some(index) => index,
                None => {
                    let index = self.slot();
                    self.assembler.put(index, Partial::Thinking(String::new(), None));
                    self.thinking = Some(index);
                    index
                }
            };
            if let Some(Partial::Thinking(buffer, _)) = self.assembler.at(index) {
                buffer.push_str(piece);
            }
            on_event(Event::Thinking(piece.to_string()));
        }
        if let Some(piece) = delta.get("content").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            let index = match self.text {
                Some(index) => index,
                None => {
                    let index = self.slot();
                    self.assembler.put(index, Partial::Text(String::new()));
                    self.text = Some(index);
                    index
                }
            };
            if let Some(Partial::Text(buffer)) = self.assembler.at(index) {
                buffer.push_str(piece);
            }
            on_event(Event::Text(piece.to_string()));
        }
        for call in delta.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            let given = call.get("id").and_then(Value::as_str).filter(|id| !id.is_empty());
            // Some servers send no index. Then the id tells the calls apart,
            // and a delta without an id continues the last call.
            let key = match (call.get("index").and_then(Value::as_u64), given) {
                (Some(number), _) => Some(CallKey::Index(number)),
                (None, Some(id)) => Some(CallKey::Id(id.to_string())),
                (None, None) => None,
            };
            let found = match &key {
                Some(key) => self.tools.iter().find(|(k, _)| k == key).map(|(_, index)| *index),
                None => self.tools.last().map(|(_, index)| *index),
            };
            let index = match found {
                Some(index) => index,
                None => {
                    let index = self.slot();
                    let key = key.unwrap_or(CallKey::Index(0));
                    let id = given.map(str::to_string).unwrap_or_else(|| match &key {
                        CallKey::Index(number) => format!("call_{number}"),
                        CallKey::Id(id) => id.clone(),
                    });
                    let name = call.pointer("/function/name").and_then(Value::as_str).unwrap_or("").to_string();
                    on_event(Event::ToolStart { id: id.clone(), name: name.clone() });
                    self.assembler.put(index, Partial::Tool { id, name, json: String::new() });
                    self.tools.push((key, index));
                    index
                }
            };
            if let Some(Partial::Tool { id, name, json }) = self.assembler.at(index) {
                if name.is_empty() {
                    if let Some(more) = call.pointer("/function/name").and_then(Value::as_str) {
                        name.push_str(more);
                    }
                }
                if let Some(piece) = call.pointer("/function/arguments").and_then(Value::as_str) {
                    json.push_str(piece);
                    on_event(Event::ToolInput { id: id.clone(), delta: piece.to_string() });
                }
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.stop = Some(match reason {
                "stop" => Stop::EndTurn,
                "tool_calls" | "function_call" => Stop::ToolUse,
                "length" => Stop::MaxTokens,
                "content_filter" => Stop::Refusal,
                _ => Stop::Other,
            });
        }
        Ok(())
    }

    pub fn response(self) -> Response {
        let message = self.assembler.message();
        // Some servers say `stop` after tool calls.
        let stop = match self.stop {
            Some(Stop::EndTurn) | None if !message.tool_uses().is_empty() => Stop::ToolUse,
            Some(stop) => stop,
            None => Stop::Other,
        };
        Response { message, stop, usage: self.usage, model: self.model, request_id: self.id }
    }
}

impl Provider for OpenAi {
    fn protocol(&self) -> &'static str {
        "openai"
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a Cancel,
        on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>> {
        Box::pin(async move {
            let body = body(request);
            let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
            let response = super::send_with_retry(cancel, on_event, || {
                let mut builder = self.client.post(&url).header("content-type", "application/json").json(&body);
                if let Some(key) = &self.key {
                    builder = builder.bearer_auth(key);
                }
                for (name, value) in &self.headers {
                    builder = builder.header(name.as_str(), value.as_str());
                }
                builder.send()
            })
            .await?;
            let mut decoder = Decoder::default();
            let mut parser = sse::Parser::default();
            let mut bytes = response.bytes_stream();
            loop {
                let chunk = tokio::select! {
                    chunk = bytes.next() => chunk,
                    _ = cancel.cancelled() => {
                        return Err(ProviderError::Cancelled { partial: decoder.assembler.message(), usage: decoder.usage });
                    }
                };
                let Some(chunk) = chunk else { break };
                let chunk = chunk.map_err(|e| ProviderError::Network(e.to_string()).with_usage(&decoder.usage))?;
                for event in parser.push(&chunk) {
                    if let Err(error) = decoder.event(&event.data, on_event) {
                        return Err(error.with_usage(&decoder.usage));
                    }
                }
                if decoder.done {
                    break;
                }
            }
            if let Some(event) = parser.finish() {
                if let Err(error) = decoder.event(&event.data, on_event) {
                    return Err(error.with_usage(&decoder.usage));
                }
            }
            if !decoder.done && decoder.stop.is_none() {
                return Err(ProviderError::Network("the stream ended before the message was complete".into()).with_usage(&decoder.usage));
            }
            Ok(decoder.response())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;

    #[test]
    fn decodes_tool_calls_reasoning_and_cached_usage() {
        let lines = [
            r#"{"id":"c1","model":"deepseek-chat","choices":[{"index":0,"delta":{"role":"assistant","reasoning_content":"Think."}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{"content":"Let me look."}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"read","arguments":"{\"pa"}}]}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"x\"}"}}]}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            r#"{"id":"c1","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":64}}}"#,
            "[DONE]",
        ];
        let mut decoder = Decoder::default();
        let mut sink = |_: Event| {};
        for line in lines {
            decoder.event(line, &mut sink).unwrap();
        }
        let response = decoder.response();
        assert_eq!(response.stop, Stop::ToolUse);
        assert_eq!(response.usage.input, Some(36));
        assert_eq!(response.usage.cache_read, Some(64));
        assert_eq!(response.usage.cache_write, None);
        assert_eq!(
            response.message.content,
            vec![
                Block::Thinking { text: "Think.".into(), signature: None },
                Block::Text { text: "Let me look.".into() },
                Block::ToolUse { id: "call_a".into(), name: "read".into(), input: json!({"path": "x"}) },
            ]
        );
    }

    #[test]
    fn calls_without_an_index_are_told_apart_by_their_id() {
        let lines = [
            r#"{"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_a","type":"function","function":{"name":"read","arguments":"{\"path\":"}}]}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"function":{"arguments":"\"a\"}"}}]}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_b","type":"function","function":{"name":"read","arguments":"{\"path\":\"b\"}"}}]}}]}"#,
            r#"{"id":"c1","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "[DONE]",
        ];
        let mut decoder = Decoder::default();
        let mut sink = |_: Event| {};
        for line in lines {
            decoder.event(line, &mut sink).unwrap();
        }
        assert_eq!(
            decoder.response().message.content,
            vec![
                Block::ToolUse { id: "call_a".into(), name: "read".into(), input: json!({"path": "a"}) },
                Block::ToolUse { id: "call_b".into(), name: "read".into(), input: json!({"path": "b"}) },
            ]
        );
    }

    #[test]
    fn body_splits_tool_results() {
        let request = Request {
            model: "m".into(),
            system: "S".into(),
            tools: vec![],
            messages: vec![
                Message { role: Role::User, content: vec![Block::Text { text: "[Session note: mode edit.]".into() }, Block::Text { text: "hi".into() }] },
                Message {
                    role: Role::Assistant,
                    content: vec![
                        Block::Thinking { text: "Plan.".into(), signature: None },
                        Block::Thinking { text: "signed".into(), signature: Some("s".into()) },
                        Block::ToolUse { id: "a".into(), name: "read".into(), input: json!({"p": 1}) },
                        Block::ToolUse { id: "b".into(), name: "run".into(), input: json!({}) },
                    ],
                },
                Message {
                    role: Role::User,
                    content: vec![
                        Block::ToolResult { id: "a".into(), content: "[r1] ok".into(), is_error: false },
                        Block::ToolResult { id: "b".into(), content: "[r2] failed".into(), is_error: true },
                    ],
                },
            ],
            max_tokens: 10,
            params: crate::Params { kind: Kind::DeepSeek, reasoning: Some(true), effort: Some("high".into()), ..Default::default() },
            options: Map::new(),
        };
        let body = body(&request);
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["content"], "[Session note: mode edit.]\n\nhi", "separate texts stay separate");
        assert_eq!(messages[2]["tool_calls"][0]["function"]["arguments"], "{\"p\":1}");
        assert_eq!(messages[2]["tool_calls"][1]["id"], "b");
        assert_eq!(messages[2]["reasoning_content"], "Plan.", "only unsigned reasoning goes back");
        assert_eq!(messages[3], json!({"role": "tool", "tool_call_id": "a", "content": "[r1] ok"}));
        assert_eq!(messages[4]["content"], "[r2] Error: failed");
        assert_eq!(messages.len(), 5);
        assert_eq!(body["thinking"], json!({"type": "enabled"}));
        assert_eq!(body["reasoning_effort"], "high");
        assert_eq!(body["max_tokens"], 10);
        let mut openai = request.clone();
        openai.params = crate::Params { kind: Kind::OpenAi, effort: Some("low".into()), ..Default::default() };
        let body = super::body(&openai);
        assert_eq!(body["max_completion_tokens"], 10);
        assert!(body.get("max_tokens").is_none() && body.get("thinking").is_none());
    }
}
