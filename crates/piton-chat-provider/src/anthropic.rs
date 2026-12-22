//! The Anthropic Messages API, with streaming.
//!
//! The system prompt is one block with a cache breakpoint. The request also
//! asks for the automatic breakpoint, which the API puts on the last block
//! of the conversation. Thus each turn reads the prefix that the turn
//! before wrote. Thinking blocks go back unchanged with their signatures.

use serde_json::{json, Map, Value};

use super::{stream, Assembler, Block, BoxFuture, Decode, Event, Message, Partial, Provider, ProviderError, Request, Response, Role, Stop, Usage};
use piton_source::process::Cancel;

pub const API_VERSION: &str = "2026-10-21";

/// The version for the models that do not have `API_VERSION` on Bedrock.
const EARLIER_VERSION: &str = "2023-06-01";

/// The API version of a request. Bedrock has the current one only for Claude
/// 4.7 and later.
fn version(base_url: &str, model: &str) -> &'static str {
    // The date of an id, such as 20251001, is not a part of the version.
    let mut numbers = model.split(['-', '.']).filter(|part| part.len() < 3).filter_map(|part| part.parse::<u32>().ok());
    let number = numbers.next().map(|major| (major, numbers.next().unwrap_or(0)));
    if crate::config::is_bedrock(base_url) && number.is_some_and(|n| n < (4, 7)) {
        EARLIER_VERSION
    } else {
        API_VERSION
    }
}

pub struct Anthropic {
    pub base_url: String,
    /// The credential: an API key for `x-api-key`, or a bearer token.
    pub key: Credential,
    pub client: reqwest::Client,
    /// Extra headers from the user configuration.
    pub headers: Vec<(String, String)>,
}

pub enum Credential {
    ApiKey(String),
    Bearer(String),
}

/// The request body. Model options merge at the top level, so a user can
/// set `output_config`, `thinking` or `fallbacks`. The `betas` option is a
/// header, not a body field.
pub fn body(request: &Request) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), json!(request.model));
    body.insert("max_tokens".into(), json!(request.max_tokens));
    body.insert("stream".into(), json!(true));
    if !request.system.is_empty() {
        body.insert(
            "system".into(),
            json!([{"type": "text", "text": request.system, "cache_control": {"type": "ephemeral"}}]),
        );
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| json!({"name": tool.name, "description": tool.description, "input_schema": tool.schema}))
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    }
    body.insert("messages".into(), Value::Array(request.messages.iter().map(message).collect()));
    body.insert("cache_control".into(), json!({"type": "ephemeral"}));
    let params = &request.params;
    match params.reasoning {
        Some(true) => {
            body.insert("thinking".into(), json!({"type": "adaptive", "display": "summarized"}));
        }
        Some(false) => {
            let off = params.off_type.clone().unwrap_or_else(|| "disabled".into());
            body.insert("thinking".into(), json!({"type": off}));
        }
        None => {}
    }
    if let Some(effort) = &params.effort {
        body.insert("output_config".into(), json!({"effort": effort}));
    }
    for (key, value) in &request.options {
        if key != "betas" {
            body.insert(key.clone(), value.clone());
        }
    }
    Value::Object(body)
}

fn message(message: &Message) -> Value {
    let role = match message.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    // Tool results come first in a user message.
    let mut blocks: Vec<&Block> = message.content.iter().collect();
    blocks.sort_by_key(|block| !matches!(block, Block::ToolResult { .. }));
    let content: Vec<Value> = blocks
        .into_iter()
        .filter_map(|block| match block {
            Block::Text { text } if text.is_empty() => None,
            Block::Text { text } => Some(json!({"type": "text", "text": text})),
            // Reasoning without a signature came from another provider. It
            // is not valid here, and the harness does not invent one.
            Block::Thinking { signature: None, .. } => None,
            // The mark or the item of another protocol is not a signature.
            Block::Thinking { signature: Some(signature), .. } if signature.contains([':', '{']) => None,
            Block::Thinking { text, signature: Some(signature) } => {
                Some(json!({"type": "thinking", "thinking": text, "signature": signature}))
            }
            Block::RedactedThinking { data } => Some(json!({"type": "redacted_thinking", "data": data})),
            Block::ToolUse { id, name, input } => {
                let input = if input.get("__invalid_json").is_some() { json!({}) } else { input.clone() };
                Some(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
            }
            Block::ToolResult { id, content, is_error } => {
                let mut value = json!({"type": "tool_result", "tool_use_id": id, "content": content});
                if *is_error {
                    value["is_error"] = json!(true);
                }
                Some(value)
            }
        })
        .collect();
    json!({"role": role, "content": content})
}

fn usage_from(value: &Value, usage: &mut Usage) {
    let get = |key: &str| value.get(key).and_then(Value::as_u64);
    if let Some(n) = get("input_tokens") {
        usage.input = Some(n);
    }
    if let Some(n) = get("output_tokens") {
        usage.output = Some(n);
    }
    if let Some(n) = get("cache_read_input_tokens") {
        usage.cache_read = Some(n);
    }
    if let Some(n) = get("cache_creation_input_tokens") {
        usage.cache_write = Some(n);
    }
}

fn stop_of(text: &str) -> Stop {
    match text {
        "end_turn" | "stop_sequence" => Stop::EndTurn,
        "tool_use" => Stop::ToolUse,
        "max_tokens" | "model_context_window_exceeded" => Stop::MaxTokens,
        "refusal" => Stop::Refusal,
        _ => Stop::Other,
    }
}

/// The state of one streamed response. It is apart from the network so
/// that a test can feed it events.
#[derive(Default)]
pub struct Decoder {
    pub(crate) assembler: Assembler,
    pub usage: Usage,
    pub stop: Option<Stop>,
    pub model: Option<String>,
    pub id: Option<String>,
    pub done: bool,
}

impl Decoder {
    pub fn event(&mut self, data: &str, on_event: &mut (dyn FnMut(Event) + Send)) -> Result<(), ProviderError> {
        let value: Value = serde_json::from_str(data).map_err(|e| ProviderError::Protocol(format!("{e}: {data}")))?;
        let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => {
                let message = &value["message"];
                self.model = message.get("model").and_then(Value::as_str).map(str::to_string);
                self.id = message.get("id").and_then(Value::as_str).map(str::to_string);
                usage_from(&message["usage"], &mut self.usage);
            }
            "content_block_start" => {
                let block = &value["content_block"];
                let text = |key: &str| block.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                match block.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text" => self.assembler.put(index, Partial::Text(text("text"))),
                    "thinking" => self.assembler.put(index, Partial::Thinking(text("thinking"), None)),
                    "redacted_thinking" => self.assembler.put(index, Partial::Redacted(text("data"))),
                    "tool_use" => {
                        let (id, name) = (text("id"), text("name"));
                        on_event(Event::ToolStart { id: id.clone(), name: name.clone() });
                        self.assembler.put(index, Partial::Tool { id, name, json: String::new() });
                    }
                    // A server block that this harness does not use.
                    _ => self.assembler.put(index, Partial::Text(String::new())),
                }
            }
            "content_block_delta" => {
                let delta = &value["delta"];
                let text = |key: &str| delta.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                match (delta.get("type").and_then(Value::as_str).unwrap_or(""), self.assembler.at(index)) {
                    ("text_delta", Some(Partial::Text(buffer))) => {
                        let piece = text("text");
                        buffer.push_str(&piece);
                        on_event(Event::Text(piece));
                    }
                    ("thinking_delta", Some(Partial::Thinking(buffer, _))) => {
                        let piece = text("thinking");
                        buffer.push_str(&piece);
                        on_event(Event::Thinking(piece));
                    }
                    ("signature_delta", Some(Partial::Thinking(_, signature))) => {
                        signature.get_or_insert_with(String::new).push_str(&text("signature"));
                    }
                    ("input_json_delta", Some(Partial::Tool { id, json, .. })) => {
                        let piece = text("partial_json");
                        json.push_str(&piece);
                        on_event(Event::ToolInput { id: id.clone(), delta: piece });
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = value.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop = Some(stop_of(reason));
                }
                usage_from(&value["usage"], &mut self.usage);
            }
            "message_stop" => self.done = true,
            "error" => {
                let message = value.pointer("/error/message").and_then(Value::as_str).unwrap_or("stream error");
                let kind = value.pointer("/error/type").and_then(Value::as_str).unwrap_or("error");
                let status = if kind == "overloaded_error" { 529 } else { 500 };
                return Err(ProviderError::Http { status, message: format!("{kind}: {message}"), retryable: true });
            }
            _ => {}
        }
        Ok(())
    }

    pub fn response(self) -> Response {
        Response {
            message: self.assembler.message(),
            stop: self.stop.unwrap_or(Stop::Other),
            usage: self.usage,
            model: self.model,
            request_id: self.id,
        }
    }
}

impl Decode for Decoder {
    fn event(&mut self, data: &str, on_event: &mut (dyn FnMut(Event) + Send)) -> Result<(), ProviderError> {
        Decoder::event(self, data, on_event)
    }

    fn done(&self) -> bool {
        self.done
    }

    fn complete(&self) -> bool {
        self.done || self.stop.is_some()
    }

    fn partial(&self) -> (Message, Usage) {
        (self.assembler.message(), self.usage.clone())
    }

    fn response(self) -> Response {
        Decoder::response(self)
    }
}

impl Provider for Anthropic {
    fn protocol(&self) -> &'static str {
        "anthropic"
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a Cancel,
        on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>> {
        Box::pin(async move {
            let body = body(request);
            let url = format!("{}/v1/messages", self.base_url.trim_end_matches('/'));
            let betas: Vec<String> = request
                .options
                .get("betas")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let response = super::send_with_retry(cancel, on_event, || {
                let mut builder = self
                    .client
                    .post(&url)
                    .header("anthropic-version", version(&self.base_url, &request.model))
                    .header("content-type", "application/json")
                    .json(&body);
                builder = match &self.key {
                    Credential::ApiKey(key) => builder.header("x-api-key", key),
                    Credential::Bearer(token) => builder.bearer_auth(token),
                };
                if !betas.is_empty() {
                    builder = builder.header("anthropic-beta", betas.join(","));
                }
                // A header of the user replaces one of these.
                let mut own = reqwest::header::HeaderMap::new();
                for (name, value) in &self.headers {
                    if let (Ok(name), Ok(value)) = (reqwest::header::HeaderName::from_bytes(name.as_bytes()), value.parse()) {
                        own.insert(name, value);
                    }
                }
                builder.headers(own).send()
            })
            .await?;
            let request_id = response.headers().get("request-id").and_then(|v| v.to_str().ok()).map(str::to_string);
            let mut response = stream(response, Decoder::default(), cancel, on_event).await?;
            response.request_id = response.request_id.or(request_id);
            Ok(response)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_gets_the_version_that_it_has_for_the_model() {
        let bedrock = "https://bedrock-mantle.us-east-1.api.aws/anthropic";
        for old in ["anthropic.claude-haiku-4-5", "global.anthropic.claude-haiku-4-5-20251001-v1:0", "anthropic.claude-sonnet-4-20250514-v1:0", "anthropic.claude-opus-4-6"] {
            assert_eq!(version(bedrock, old), EARLIER_VERSION, "{old}");
            assert_eq!(version("https://api.anthropic.com", old), API_VERSION);
        }
        for new in ["anthropic.claude-opus-4-7", "global.anthropic.claude-opus-5-6", "anthropic.claude-sonnet-5"] {
            assert_eq!(version(bedrock, new), API_VERSION, "{new}");
        }
    }
    use crate::ToolSpec;

    #[test]
    fn decodes_a_stream_with_thinking_and_tools() {
        let lines = [
            r#"{"type":"message_start","message":{"id":"msg_1","model":"claude-opus-5-5","usage":{"input_tokens":10,"cache_read_input_tokens":900,"cache_creation_input_tokens":40,"output_tokens":1}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Look."}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Reading."}}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"read","input":{}}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"a.rs\"}"}}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":30}}"#,
            r#"{"type":"message_stop"}"#,
        ];
        let mut decoder = Decoder::default();
        let mut events = Vec::new();
        let mut sink = |event: Event| events.push(event);
        for line in lines {
            decoder.event(line, &mut sink).unwrap();
        }
        let response = decoder.response();
        assert_eq!(response.stop, Stop::ToolUse);
        assert_eq!(response.usage, Usage { input: Some(10), output: Some(30), cache_read: Some(900), cache_write: Some(40), reasoning: None });
        assert_eq!(
            response.message.content,
            vec![
                Block::Thinking { text: "Look.".into(), signature: Some("sig".into()) },
                Block::Text { text: "Reading.".into() },
                Block::ToolUse { id: "t1".into(), name: "read".into(), input: json!({"path": "a.rs"}) },
            ]
        );
        assert!(events.contains(&Event::ToolStart { id: "t1".into(), name: "read".into() }));
    }

    #[test]
    fn body_marks_cache_and_returns_thinking() {
        let mut options = Map::new();
        options.insert("betas".into(), json!(["x"]));
        let params = crate::Params { reasoning: Some(true), effort: Some("high".into()), ..Default::default() };
        let request = Request {
            model: "claude-opus-5-5".into(),
            system: "You help.".into(),
            tools: vec![ToolSpec { name: "read".into(), description: "Read".into(), schema: json!({"type": "object"}) }],
            messages: vec![
                Message::user("hi"),
                Message {
                    role: Role::Assistant,
                    content: vec![
                        Block::Thinking { text: "from another provider".into(), signature: None },
                        Block::Thinking { text: "t".into(), signature: Some("s".into()) },
                        Block::ToolUse { id: "t1".into(), name: "read".into(), input: json!({}) },
                    ],
                },
                Message {
                    role: Role::User,
                    content: vec![Block::Text { text: "note".into() }, Block::ToolResult { id: "t1".into(), content: "x".into(), is_error: true }],
                },
            ],
            max_tokens: 1000,
            params,
            options,
        };
        let body = body(&request);
        assert_eq!(body["thinking"], json!({"type": "adaptive", "display": "summarized"}));
        assert_eq!(body["messages"][1]["content"].as_array().unwrap().len(), 2, "unsigned reasoning is not sent");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["cache_control"]["type"], "ephemeral");
        assert_eq!(body["output_config"]["effort"], "high");
        assert!(body.get("betas").is_none());
        assert_eq!(body["messages"][1]["content"][0], json!({"type": "thinking", "thinking": "t", "signature": "s"}));
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(body["messages"][2]["content"][0]["is_error"], true);
    }
}
