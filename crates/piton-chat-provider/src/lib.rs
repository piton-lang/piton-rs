//! Model providers. Each provider speaks one wire protocol and gives the
//! same normalized messages, events and usage. The agent loop knows only
//! these types.

pub mod anthropic;
pub mod config;
pub mod credentials;
pub mod openai;
pub mod responses;
pub mod sse;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use piton_source::process::Cancel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// One part of a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    /// Reasoning that the model returned. A provider that needs it back
    /// gets it back unchanged, with its signature.
    Thinking {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    RedactedThinking {
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        content: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_error: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<Block>,
}

/// The mark that a thinking block has when its signature belongs to the tool
/// call after it.
const CALL_SIGNATURE: &str = "call-signature:";

impl Block {
    /// The thought signature of the tool call after this block, as Gemini
    /// gives it.
    pub(crate) fn of_call(signature: &str) -> String {
        format!("{CALL_SIGNATURE}{signature}")
    }

    /// The signature of the call after this block. It stays in the history
    /// while the call stays.
    // piton: ContextRenewal.protocols
    pub fn call_signature(&self) -> Option<&str> {
        match self {
            Block::Thinking { signature: Some(signature), .. } => signature.strip_prefix(CALL_SIGNATURE),
            _ => None,
        }
    }
}

impl Message {
    /// The text that the user wrote, without session notes. A session note
    /// is a text block that starts with `[Session note`.
    /// The text that the user wrote. Harness blocks attached to a user
    /// message are not part of it. A message from the harness alone keeps
    /// its text.
    pub fn user_text(&self) -> String {
        let texts: Vec<&str> = self
            .content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text } if !text.starts_with("[Session note") => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let own: Vec<&str> = texts.iter().copied().filter(|t| !t.starts_with("[Harness")).collect();
        if own.is_empty() { texts.join("\n") } else { own.join("\n") }
    }

    pub fn user(text: impl Into<String>) -> Message {
        Message { role: Role::User, content: vec![Block::Text { text: text.into() }] }
    }

    /// The text blocks joined without a separator. A streamed assistant
    /// message has one text block for each run of text.
    pub fn text(&self) -> String {
        self.joined("")
    }

    /// The text blocks joined with `separator`. A user message can have
    /// separate texts, such as a session note and the request. A serializer
    /// that needs one string joins them with a blank line.
    pub fn joined(&self, separator: &str) -> String {
        self.content
            .iter()
            .filter_map(|block| match block {
                Block::Text { text } if !text.is_empty() => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(separator)
    }

    pub fn tool_uses(&self) -> Vec<(&str, &str, &Value)> {
        self.content
            .iter()
            .filter_map(|block| match block {
                Block::ToolUse { id, name, input } => Some((id.as_str(), name.as_str(), input)),
                _ => None,
            })
            .collect()
    }
}

/// A tool as the model sees it.
#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// The inference parameters of a request, before a serializer maps them
/// to the fields of one API dialect. `None` sends nothing, so the
/// provider default applies.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Params {
    pub kind: crate::config::Kind,
    /// Reasoning on or off.
    pub reasoning: Option<bool>,
    pub effort: Option<String>,
    /// The Anthropic `thinking.type` that turns reasoning off.
    pub off_type: Option<String>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub parallel_tool_calls: Option<bool>,
}

/// One request. `system` holds the stable prompt; a provider marks its end
/// as a cache breakpoint where the protocol supports that.
#[derive(Debug, Clone)]
pub struct Request {
    pub model: String,
    pub system: String,
    pub tools: Vec<ToolSpec>,
    pub messages: Vec<Message>,
    pub max_tokens: u32,
    pub params: Params,
    /// Fields that go into the body as they are, after the fields that the
    /// serializer makes. A user sets them in the model configuration.
    pub options: serde_json::Map<String, Value>,
}

/// Puts `Error: ` after the result id of an error result, so that the
/// result still starts with its id: `[r6] Error: ...`.
pub fn error_text_of_result(content: &str) -> String {
    match content.strip_prefix('[').and_then(|rest| rest.split_once("] ")) {
        Some((id, rest)) if id.starts_with('r') && id[1..].chars().all(|c| c.is_ascii_digit()) => format!("[{id}] Error: {rest}"),
        _ => format!("Error: {content}"),
    }
}

/// Token counts. A field is `None` when the provider did not report it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Input tokens at the full price.
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    /// Reasoning tokens, when the provider reports them apart. They are
    /// part of `output`.
    pub reasoning: Option<u64>,
}

impl Usage {
    /// All input tokens: full price, cache read and cache write.
    pub fn total_input(&self) -> u64 {
        self.input.unwrap_or(0) + self.cache_read.unwrap_or(0) + self.cache_write.unwrap_or(0)
    }

    pub fn is_reported(&self) -> bool {
        self.input.is_some() || self.output.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    EndTurn,
    ToolUse,
    MaxTokens,
    Refusal,
    Cancelled,
    Other,
}

/// An event while a response streams.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Text(String),
    Thinking(String),
    ToolStart { id: String, name: String },
    /// A part of the JSON input of a tool call. It shows progress only.
    ToolInput { id: String, delta: String },
    /// The server retries after a temporary failure.
    Retry { attempt: u32, wait_ms: u64, reason: String },
}

#[derive(Debug, Clone)]
pub struct Response {
    pub message: Message,
    pub stop: Stop,
    pub usage: Usage,
    /// The model that the provider reports, when it reports one.
    pub model: Option<String>,
    pub request_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ProviderError {
    /// No credential. The text names the environment variable.
    Credentials(String),
    Http { status: u16, message: String, retryable: bool },
    Network(String),
    Protocol(String),
    /// The user cancelled. The partial response is kept.
    Cancelled { partial: Message, usage: Usage },
    /// The stream failed after the provider reported usage. The usage
    /// counts, because the provider charges for it.
    Interrupted { error: Box<ProviderError>, usage: Usage },
}

impl ProviderError {
    /// The error with the usage of a stream that broke. Usage that the
    /// provider did not report adds nothing.
    pub fn with_usage(self, usage: &Usage) -> ProviderError {
        match self {
            ProviderError::Interrupted { .. } | ProviderError::Cancelled { .. } => self,
            error if usage.is_reported() => ProviderError::Interrupted { error: Box::new(error), usage: usage.clone() },
            error => error,
        }
    }

    /// The usage that the provider reported before the failure.
    pub fn usage(&self) -> Option<&Usage> {
        match self {
            ProviderError::Interrupted { usage, .. } | ProviderError::Cancelled { usage, .. } => Some(usage),
            _ => None,
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Credentials(text) => write!(f, "{text}"),
            ProviderError::Http { status, message, .. } => write!(f, "HTTP {status}: {message}"),
            ProviderError::Network(text) => write!(f, "network error: {text}"),
            ProviderError::Protocol(text) => write!(f, "unexpected response: {text}"),
            ProviderError::Cancelled { .. } => write!(f, "cancelled"),
            ProviderError::Interrupted { error, .. } => write!(f, "{error}"),
        }
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What a protocol needs from the history that goes back to it.
// piton: ContextRenewal.protocols
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryRules {
    /// Unsigned reasoning of each kept assistant message goes back
    /// unchanged. It can leave only with its whole message.
    pub exact_reasoning: bool,
    /// Signed thinking of the open tool exchange goes back unchanged. Older
    /// signed or redacted thinking can leave whole.
    pub signed_open_turn: bool,
    /// The harness can replace large arguments of the call of the latest
    /// assistant message with a reference.
    pub edit_open_calls: bool,
}

/// The history rules of a protocol. An OpenAI-compatible server can serve
/// a model that needs its reasoning back, so each one keeps it.
pub fn history_rules(protocol: &str) -> HistoryRules {
    match protocol {
        "anthropic" => HistoryRules { exact_reasoning: false, signed_open_turn: true, edit_open_calls: false },
        "openai" => HistoryRules { exact_reasoning: true, signed_open_turn: false, edit_open_calls: true },
        "openai-responses" => HistoryRules { exact_reasoning: false, signed_open_turn: true, edit_open_calls: false },
        _ => HistoryRules { exact_reasoning: true, signed_open_turn: true, edit_open_calls: false },
    }
}

/// The bytes of a request as the protocol serializes it.
pub fn serialized_bytes(protocol: &str, request: &Request) -> usize {
    serde_json::to_vec(&serialize(protocol, request)).map(|b| b.len()).unwrap_or(0)
}

/// A model API. An implementation streams one response and calls
/// `on_event` for each part as it arrives.
pub trait Provider: Send + Sync {
    /// The name of the protocol, for status and logs.
    fn protocol(&self) -> &'static str;

    fn stream<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a Cancel,
        on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>>;
}

/// A provider that cannot work, such as one without its credential. Each
/// request fails with the message. Thus the interface can start, and the
/// user can choose another model or set the variable.
pub struct Unavailable {
    pub message: String,
}

impl Provider for Unavailable {
    fn protocol(&self) -> &'static str {
        "unavailable"
    }

    fn stream<'a>(
        &'a self,
        _request: &'a Request,
        _cancel: &'a Cancel,
        _on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>> {
        Box::pin(async move { Err(ProviderError::Credentials(self.message.clone())) })
    }
}

/// Collects the blocks of a streamed message by index.
#[derive(Default)]
pub(crate) struct Assembler {
    blocks: Vec<Partial>,
}

enum Partial {
    Text(String),
    Thinking(String, Option<String>),
    Redacted(String),
    Tool { id: String, name: String, json: String },
}

impl Assembler {
    fn at(&mut self, index: usize) -> Option<&mut Partial> {
        self.blocks.get_mut(index)
    }

    fn put(&mut self, index: usize, partial: Partial) {
        while self.blocks.len() < index {
            self.blocks.push(Partial::Text(String::new()));
        }
        if index < self.blocks.len() {
            self.blocks[index] = partial;
        } else {
            self.blocks.push(partial);
        }
    }

    /// The message so far. A tool input that is not complete JSON becomes
    /// an object with the raw text. Thus the agent can report it.
    pub(crate) fn message(&self) -> Message {
        let content = self
            .blocks
            .iter()
            .filter_map(|partial| match partial {
                Partial::Text(text) if text.is_empty() => None,
                Partial::Text(text) => Some(Block::Text { text: text.clone() }),
                Partial::Thinking(text, signature) => Some(Block::Thinking { text: text.clone(), signature: signature.clone() }),
                Partial::Redacted(data) => Some(Block::RedactedThinking { data: data.clone() }),
                Partial::Tool { id, name, json } => {
                    let input = if json.trim().is_empty() {
                        Value::Object(Default::default())
                    } else {
                        serde_json::from_str(json).unwrap_or_else(|_| serde_json::json!({"__invalid_json": json}))
                    };
                    Some(Block::ToolUse { id: id.clone(), name: name.clone(), input })
                }
            })
            .collect();
        Message { role: Role::Assistant, content }
    }
}

/// A POST of a JSON body, with a bearer key and the headers of the user.
pub(crate) fn post(client: &reqwest::Client, url: &str, key: Option<&str>, headers: &[(String, String)], body: &Value) -> reqwest::RequestBuilder {
    let mut builder = client.post(url).header("content-type", "application/json").json(body);
    if let Some(key) = key {
        builder = builder.bearer_auth(key);
    }
    for (name, value) in headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    builder
}

/// Reads the events of one protocol into a response.
pub(crate) trait Decode {
    fn event(&mut self, data: &str, on_event: &mut (dyn FnMut(Event) + Send)) -> Result<(), ProviderError>;
    /// True when no more events count.
    fn done(&self) -> bool;
    /// True when the stream can end here.
    fn complete(&self) -> bool;
    fn partial(&self) -> (Message, Usage);
    fn response(self) -> Response;
}

/// Reads a streamed response to its end.
pub(crate) async fn stream<D: Decode + Send>(
    response: reqwest::Response,
    mut decoder: D,
    cancel: &Cancel,
    on_event: &mut (dyn FnMut(Event) + Send),
) -> Result<Response, ProviderError> {
    use futures::StreamExt;
    let mut parser = sse::Parser::default();
    let mut bytes = response.bytes_stream();
    while !decoder.done() {
        let chunk = tokio::select! {
            chunk = bytes.next() => chunk,
            _ = cancel.cancelled() => {
                let (partial, usage) = decoder.partial();
                return Err(ProviderError::Cancelled { partial, usage });
            }
        };
        let events = match chunk {
            Some(Ok(chunk)) => parser.push(&chunk),
            Some(Err(error)) => return Err(ProviderError::Network(error.to_string()).with_usage(&decoder.partial().1)),
            None => {
                if let Some(event) = parser.finish() {
                    decoder.event(&event.data, on_event).map_err(|e| e.with_usage(&decoder.partial().1))?;
                }
                break;
            }
        };
        for event in events {
            if let Err(error) = decoder.event(&event.data, on_event) {
                return Err(error.with_usage(&decoder.partial().1));
            }
        }
    }
    if !decoder.complete() {
        return Err(ProviderError::Network("the stream ended before the message was complete".into()).with_usage(&decoder.partial().1));
    }
    Ok(decoder.response())
}

/// The text of an error body: the `error.message` of a JSON body, else the
/// first part of the text.
pub(crate) fn error_text(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
            return message.to_string();
        }
        if let Some(message) = value.get("message").and_then(Value::as_str) {
            return message.to_string();
        }
    }
    body.chars().take(500).collect()
}

/// True for an HTTP status that a later attempt can fix.
pub fn retryable(status: u16) -> bool {
    matches!(status, 408 | 409 | 429 | 500 | 502 | 503 | 504 | 529)
}

/// Sends a request again after a temporary failure, at most 3 times. A
/// failure after the stream started is not sent again: the user saw part
/// of it.
pub(crate) async fn send_with_retry<F, Fut>(
    cancel: &Cancel,
    on_event: &mut (dyn FnMut(Event) + Send),
    mut send: F,
) -> Result<reqwest::Response, ProviderError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    let mut attempt = 0;
    loop {
        attempt += 1;
        let result = tokio::select! {
            result = send() => result,
            _ = cancel.cancelled() => return Err(ProviderError::Cancelled { partial: Message { role: Role::Assistant, content: vec![] }, usage: Usage::default() }),
        };
        let (reason, wait) = match result {
            Ok(response) if response.status().is_success() => return Ok(response),
            Ok(response) => {
                let status = response.status().as_u16();
                let after = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok());
                let body = response.text().await.unwrap_or_default();
                let message = error_text(&body);
                if !retryable(status) || attempt > 3 {
                    return Err(ProviderError::Http { status, message, retryable: retryable(status) });
                }
                (format!("HTTP {status}: {message}"), after.map(|s| s * 1000).unwrap_or(1000 << attempt))
            }
            Err(error) => {
                if attempt > 3 || !(error.is_connect() || error.is_timeout()) {
                    return Err(ProviderError::Network(error.to_string()));
                }
                (error.to_string(), 1000 << attempt)
            }
        };
        let wait = wait.min(60_000);
        on_event(Event::Retry { attempt, wait_ms: wait, reason });
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_millis(wait)) => {}
            _ = cancel.cancelled() => return Err(ProviderError::Cancelled { partial: Message { role: Role::Assistant, content: vec![] }, usage: Usage::default() }),
        }
    }
}

/// The body that a provider of a protocol sends for a request. The
/// request log, `--dump-request` and the inspection view use it, so they
/// show what the production serializer makes. The body holds no
/// credentials: they go in headers.
pub fn serialize(protocol: &str, request: &Request) -> Value {
    match protocol {
        "anthropic" => anthropic::body(request),
        "openai" => openai::body(request),
        "openai-responses" => responses::body(request),
        _ => serde_json::json!({
            "model": request.model,
            "system": request.system,
            "tools": request.tools,
            "messages": request.messages,
            "max_tokens": request.max_tokens,
            "params": request.params,
            "options": request.options,
        }),
    }
}
