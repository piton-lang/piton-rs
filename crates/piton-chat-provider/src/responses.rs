//! The OpenAI Responses protocol, with streaming. OpenAI and xAI speak it.
//!
//! The harness keeps the conversation, so each request sets `store` to false
//! and carries the whole history. A reasoning item then comes with encrypted
//! content. It goes back as it came, in its place before the call or the text
//! that follows it.
//!
//! piton: Chat.providers

use serde_json::{json, Map, Value};

use super::{stream, Assembler, Block, BoxFuture, Decode, Event, Message, Partial, Provider, ProviderError, Request, Response, Role, Stop, Usage};
use crate::config::Kind;
use piton_source::process::Cancel;

pub struct Responses {
    pub base_url: String,
    pub key: Option<String>,
    pub client: reqwest::Client,
    pub headers: Vec<(String, String)>,
}

/// The request body.
pub fn body(request: &Request) -> Value {
    let params = &request.params;
    let mut input = Vec::new();
    if !request.system.is_empty() {
        // xAI does not take `instructions`; both take a system message.
        input.push(json!({"role": "system", "content": request.system}));
    }
    for item in &request.messages {
        message(item, &mut input);
    }
    let mut body = Map::new();
    body.insert("model".into(), json!(request.model));
    body.insert("input".into(), Value::Array(input));
    body.insert("stream".into(), json!(true));
    body.insert("store".into(), json!(false));
    body.insert("max_output_tokens".into(), json!(request.max_tokens));
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| json!({"type": "function", "name": tool.name, "description": tool.description, "parameters": tool.schema, "strict": false}))
            .collect();
        body.insert("tools".into(), Value::Array(tools));
        if let Some(parallel) = params.parallel_tool_calls {
            body.insert("parallel_tool_calls".into(), json!(parallel));
        }
    }
    // A model that does not reason refuses these fields, so they go only when
    // the settings say that it reasons.
    let effort = if params.reasoning == Some(false) { Some("none") } else { params.effort.as_deref() };
    let reasons = effort != Some("none") && (effort.is_some() || params.reasoning == Some(true));
    let mut reasoning = Map::new();
    if let Some(effort) = effort {
        reasoning.insert("effort".into(), json!(effort));
    }
    if reasons {
        body.insert("include".into(), json!(["reasoning.encrypted_content"]));
        if params.kind == Kind::OpenAi {
            reasoning.insert("summary".into(), json!("auto"));
        }
    }
    if !reasoning.is_empty() {
        body.insert("reasoning".into(), Value::Object(reasoning));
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

/// Adds the items of one message.
fn message(message: &Message, input: &mut Vec<Value>) {
    if message.role == Role::User {
        for block in &message.content {
            if let Block::ToolResult { id, content, is_error } = block {
                let output = if *is_error { super::error_text_of_result(content) } else { content.clone() };
                input.push(json!({"type": "function_call_output", "call_id": id, "output": output}));
            }
        }
        let text = message.joined("\n\n");
        if !text.is_empty() {
            input.push(json!({"role": "user", "content": text}));
        }
        return;
    }
    let mut phase = None;
    // The API refuses reasoning that no text or call follows, such as when the
    // output limit cut the answer.
    let mut reasoning = Vec::new();
    for block in &message.content {
        match block {
            Block::Text { text } if !text.is_empty() => {
                let mut item = json!({"role": "assistant", "content": text});
                if let Some(phase) = phase.take() {
                    item["phase"] = phase;
                }
                input.append(&mut reasoning);
                input.push(item);
            }
            Block::ToolUse { id, name, input: arguments } => {
                let arguments = if arguments.get("__invalid_json").is_some() { json!({}) } else { arguments.clone() };
                input.append(&mut reasoning);
                input.push(json!({"type": "function_call", "call_id": id, "name": name, "arguments": arguments.to_string()}));
            }
            // Reasoning without its encrypted content is not valid here.
            Block::Thinking { signature: Some(signature), .. } => match serde_json::from_str::<Value>(signature) {
                Ok(item) if item["type"] == "reasoning" => reasoning.push(item),
                Ok(item) if item["type"] == "message" => phase = item.get("phase").cloned(),
                _ => {}
            },
            _ => {}
        }
    }
}

/// The part of a reasoning item that goes back. Without encrypted content the
/// server cannot find the item again, so there is none.
fn opaque(item: &Value) -> Option<String> {
    item.get("encrypted_content").filter(|v| v.is_string())?;
    let kept: Map<String, Value> = item
        .as_object()?
        .iter()
        .filter(|(key, value)| matches!(key.as_str(), "type" | "id" | "summary" | "content" | "encrypted_content") && !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Some(Value::Object(kept).to_string())
}

/// The texts in `parts`, one paragraph each.
fn texts(parts: &Value) -> String {
    let parts = parts.as_array().map(Vec::as_slice).unwrap_or_default();
    parts.iter().filter_map(|p| p.get("text").or_else(|| p.get("refusal")).and_then(Value::as_str)).collect::<Vec<_>>().join("\n\n")
}

/// The state of one streamed response. Each output item has two blocks: the
/// phase of a message, and the item.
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
        if data.trim() == "[DONE]" {
            return Ok(());
        }
        let value: Value = serde_json::from_str(data).map_err(|e| ProviderError::Protocol(format!("{e}: {data}")))?;
        let slot = value.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize * 2 + 1;
        let delta = || value.get("delta").and_then(Value::as_str).unwrap_or("").to_string();
        match value.get("type").and_then(Value::as_str).unwrap_or("") {
            "response.created" => self.head(&value["response"]),
            "response.output_item.added" => {
                let item = &value["item"];
                match item["type"].as_str().unwrap_or("") {
                    "message" => self.assembler.put(slot, Partial::Text(String::new())),
                    "reasoning" => self.assembler.put(slot, Partial::Thinking(String::new(), None)),
                    "function_call" => {
                        let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                        let (id, name) = (text("call_id"), text("name"));
                        on_event(Event::ToolStart { id: id.clone(), name: name.clone() });
                        self.assembler.put(slot, Partial::Tool { id, name, json: String::new() });
                    }
                    // An item that this harness does not use.
                    _ => self.assembler.put(slot, Partial::Text(String::new())),
                }
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                if let Some(Partial::Text(buffer)) = self.assembler.at(slot) {
                    buffer.push_str(&delta());
                    on_event(Event::Text(delta()));
                }
            }
            "response.reasoning_summary_part.added" => {
                if let Some(Partial::Thinking(buffer, _)) = self.assembler.at(slot).filter(|p| matches!(p, Partial::Thinking(text, _) if !text.is_empty())) {
                    buffer.push_str("\n\n");
                    on_event(Event::Thinking("\n\n".into()));
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(Partial::Thinking(buffer, _)) = self.assembler.at(slot) {
                    buffer.push_str(&delta());
                    on_event(Event::Thinking(delta()));
                }
            }
            "response.function_call_arguments.delta" => {
                if let Some(Partial::Tool { id, json, .. }) = self.assembler.at(slot) {
                    json.push_str(&delta());
                    on_event(Event::ToolInput { id: id.clone(), delta: delta() });
                }
            }
            "response.output_item.done" => self.finish(slot, &value["item"]),
            "response.completed" | "response.incomplete" => {
                let response = &value["response"];
                self.head(response);
                self.count(&response["usage"]);
                self.stop = Some(match response.pointer("/incomplete_details/reason").and_then(Value::as_str) {
                    Some("max_output_tokens") => Stop::MaxTokens,
                    Some("content_filter") => Stop::Refusal,
                    Some(_) => Stop::Other,
                    None => Stop::EndTurn,
                });
                self.done = true;
            }
            "response.failed" | "error" => {
                let error = value.pointer("/response/error").filter(|e| e.is_object()).or_else(|| value.get("error").filter(|e| e.is_object())).unwrap_or(&value);
                self.count(&value["response"]["usage"]);
                let message = error.get("message").and_then(Value::as_str).unwrap_or("stream error").to_string();
                let code = error.get("code").and_then(Value::as_str).unwrap_or("");
                let status = if code == "rate_limit_exceeded" { 429 } else { 500 };
                return Err(ProviderError::Http { status, message, retryable: matches!(code, "rate_limit_exceeded" | "server_error") });
            }
            _ => {}
        }
        Ok(())
    }

    fn head(&mut self, response: &Value) {
        let text = |key: &str| response.get(key).and_then(Value::as_str).map(str::to_string);
        self.model = text("model").or(self.model.take());
        self.id = text("id").or(self.id.take());
    }

    fn count(&mut self, usage: &Value) {
        let get = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64);
        let Some(input) = get("/input_tokens") else { return };
        let (read, write) = (get("/input_tokens_details/cached_tokens"), get("/input_tokens_details/cache_write_tokens"));
        self.usage.input = Some(input.saturating_sub(read.unwrap_or(0) + write.unwrap_or(0)));
        self.usage.cache_read = read;
        self.usage.cache_write = write;
        self.usage.output = get("/output_tokens");
        self.usage.reasoning = get("/output_tokens_details/reasoning_tokens");
    }

    /// Takes what only the finished item has: the encrypted reasoning, the
    /// phase of a message, and a text that no delta gave.
    fn finish(&mut self, slot: usize, item: &Value) {
        match self.assembler.at(slot) {
            Some(Partial::Text(buffer)) if item["type"] == "message" => {
                if buffer.is_empty() {
                    *buffer = texts(&item["content"]);
                }
                if let Some(phase) = item.get("phase").filter(|p| p.is_string()) {
                    let mark = json!({"type": "message", "phase": phase}).to_string();
                    self.assembler.put(slot - 1, Partial::Thinking(String::new(), Some(mark)));
                }
            }
            Some(Partial::Thinking(buffer, signature)) => {
                if buffer.is_empty() {
                    *buffer = texts(&item["summary"]);
                }
                *signature = opaque(item);
            }
            Some(Partial::Tool { json, .. }) => {
                if let Some(arguments) = item.get("arguments").and_then(Value::as_str) {
                    *json = arguments.to_string();
                }
            }
            _ => {}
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
        self.done
    }

    fn partial(&self) -> (Message, Usage) {
        (self.assembler.message(), self.usage.clone())
    }

    fn response(self) -> Response {
        let message = self.assembler.message();
        let stop = match self.stop {
            Some(Stop::EndTurn) | None if !message.tool_uses().is_empty() => Stop::ToolUse,
            Some(stop) => stop,
            None => Stop::Other,
        };
        Response { message, stop, usage: self.usage, model: self.model, request_id: self.id }
    }
}

impl Provider for Responses {
    fn protocol(&self) -> &'static str {
        "openai-responses"
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a Cancel,
        on_event: &'a mut (dyn FnMut(Event) + Send),
    ) -> BoxFuture<'a, Result<Response, ProviderError>> {
        Box::pin(async move {
            let body = body(request);
            let url = format!("{}/responses", self.base_url.trim_end_matches('/'));
            let response = super::send_with_retry(cancel, on_event, || super::post(&self.client, &url, self.key.as_deref(), &self.headers, &body).send()).await?;
            stream(response, Decoder::default(), cancel, on_event).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(events: &[Value]) -> Response {
        let mut decoder = Decoder::default();
        for event in events {
            decoder.event(&event.to_string(), &mut |_| {}).unwrap();
        }
        Decode::response(decoder)
    }

    fn request(messages: Vec<Message>, kind: Kind) -> Request {
        Request {
            model: "m".into(),
            system: "S".into(),
            tools: vec![crate::ToolSpec { name: "read".into(), description: "Reads.".into(), schema: json!({"type": "object"}) }],
            messages,
            max_tokens: 10,
            params: crate::Params { kind, effort: Some("high".into()), ..Default::default() },
            options: Map::new(),
        }
    }

    #[test]
    fn a_response_goes_back_as_it_came() {
        let reasoning = json!({"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "Plan."}], "encrypted_content": "abc"});
        let mut done = reasoning.clone();
        done["status"] = json!(null);
        let response = decode(&[
            json!({"type": "response.created", "response": {"id": "resp_1", "model": "gpt"}}),
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "reasoning"}}),
            json!({"type": "response.reasoning_summary_text.delta", "output_index": 0, "delta": "Plan."}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": done}),
            json!({"type": "response.output_item.added", "output_index": 1, "item": {"type": "message"}}),
            json!({"type": "response.output_text.delta", "output_index": 1, "delta": "Let me look."}),
            json!({"type": "response.output_item.done", "output_index": 1, "item": {"type": "message", "phase": "commentary", "content": []}}),
            json!({"type": "response.output_item.added", "output_index": 2, "item": {"type": "function_call", "call_id": "c1", "name": "read"}}),
            json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": "{\"path\":"}),
            json!({"type": "response.function_call_arguments.delta", "output_index": 2, "delta": "\"x\"}"}),
            json!({"type": "response.completed", "response": {"id": "resp_1", "model": "gpt", "usage": {
                "input_tokens": 100, "input_tokens_details": {"cached_tokens": 60, "cache_write_tokens": 10},
                "output_tokens": 20, "output_tokens_details": {"reasoning_tokens": 5}}}}),
        ]);
        assert_eq!(response.stop, Stop::ToolUse);
        assert_eq!(response.usage, Usage { input: Some(30), output: Some(20), cache_read: Some(60), cache_write: Some(10), reasoning: Some(5) });
        assert_eq!(response.message.text(), "Let me look.");
        let result = Message { role: Role::User, content: vec![Block::ToolResult { id: "c1".into(), content: "[r1] no".into(), is_error: true }] };
        let body = body(&request(vec![Message::user("hi"), response.message, result], Kind::OpenAi));
        assert_eq!(
            body["input"],
            json!([
                {"role": "system", "content": "S"},
                {"role": "user", "content": "hi"},
                reasoning,
                {"role": "assistant", "content": "Let me look.", "phase": "commentary"},
                {"type": "function_call", "call_id": "c1", "name": "read", "arguments": "{\"path\":\"x\"}"},
                {"type": "function_call_output", "call_id": "c1", "output": "[r1] Error: no"},
            ])
        );
        assert_eq!(body["store"], false);
        assert_eq!(body["reasoning"], json!({"effort": "high", "summary": "auto"}));
        assert_eq!(body["tools"][0]["name"], "read", "a tool is flat");
    }

    #[test]
    fn reasoning_that_nothing_follows_does_not_go_back() {
        let item = json!({"type": "reasoning", "encrypted_content": "abc"}).to_string();
        let cut = Message { role: Role::Assistant, content: vec![Block::Thinking { text: "Plan.".into(), signature: Some(item) }] };
        let body = body(&request(vec![Message::user("hi"), cut, Message::user("go on")], Kind::OpenAi));
        assert_eq!(body["input"].as_array().unwrap().len(), 3, "{}", body["input"]);
    }

    #[test]
    fn only_a_model_that_reasons_gets_the_reasoning_fields() {
        let mut plain = request(vec![Message::user("hi")], Kind::OpenAi);
        plain.params.effort = None;
        let sent = body(&plain);
        assert!(sent.get("reasoning").is_none() && sent.get("include").is_none());
        plain.params.reasoning = Some(false);
        let sent = body(&plain);
        assert_eq!(sent["reasoning"], json!({"effort": "none"}));
        assert!(sent.get("include").is_none());
        assert_eq!(body(&request(vec![], Kind::XAi))["reasoning"], json!({"effort": "high"}));
    }

    #[test]
    fn a_failure_and_a_cut_answer_are_told_apart() {
        let cut = decode(&[json!({"type": "response.incomplete", "response": {"incomplete_details": {"reason": "max_output_tokens"}}})]);
        assert_eq!(cut.stop, Stop::MaxTokens);
        let failed = json!({"type": "response.failed", "response": {"error": {"code": "server_error", "message": "broken"}}});
        let error = Decoder::default().event(&failed.to_string(), &mut |_| {}).unwrap_err();
        assert!(matches!(error, ProviderError::Http { retryable: true, ref message, .. } if message == "broken"), "{error}");
    }
}
