//! The connection test and the model discovery of a provider.
//!
//! Both use the model list of the provider (`GET /models`, or
//! `GET /v1/models` for Anthropic). That request costs nothing and makes no
//! inference. A list that the provider returns proves the endpoint and the
//! key. Metadata that the list does not give stays unknown.
//!
//! Claude on Microsoft Foundry has no model list. Its test is a request that
//! names no model, so it cannot run.

use std::time::Duration;

use serde_json::Value;

use crate::config::{Pricing, ProviderConfig};
use crate::credentials::Resolved;

/// A model that the provider lists.
#[derive(Debug, Clone, PartialEq)]
pub struct Discovered {
    pub id: String,
    pub name: Option<String>,
    pub context: Option<u64>,
    pub max_output: Option<u32>,
    pub pricing: Option<Pricing>,
}

/// The address that the connection test asks.
pub fn test_url(provider: &ProviderConfig) -> String {
    if provider.is_foundry() {
        format!("{}/v1/messages", provider.base_url.trim_end_matches('/'))
    } else {
        models_url(provider)
    }
}

/// The address of the model list.
pub fn models_url(provider: &ProviderConfig) -> String {
    let base = provider.base_url.trim_end_matches('/');
    if provider.is_bedrock() {
        format!("{}/v1/models", base.trim_end_matches("/anthropic"))
    } else if provider.protocol == "anthropic" {
        format!("{base}/v1/models?limit=1000")
    } else {
        format!("{base}/models")
    }
}

/// Asks the provider for its models. The error is a sentence for the user.
pub async fn list_models(provider: &ProviderConfig, key: Option<&Resolved>) -> Result<Vec<Discovered>, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("piton-chat/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let foundry = provider.is_foundry();
    let url = test_url(provider);
    let mut request = if foundry { client.post(&url).json(&serde_json::json!({})) } else { client.get(&url) };
    if provider.protocol == "anthropic" {
        request = request.header("anthropic-version", crate::provider::anthropic::API_VERSION);
        if let Some(key) = key {
            request = if key.bearer { request.bearer_auth(&key.key) } else { request.header("x-api-key", &key.key) };
        }
    } else if let Some(key) = key {
        request = request.bearer_auth(&key.key);
    }
    for (name, value) in &provider.headers {
        request = request.header(name, value);
    }
    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            format!("no answer from {} in time", provider.base_url)
        } else if error.is_connect() {
            format!("cannot connect to {}", provider.base_url)
        } else {
            format!("the request failed: {error}")
        }
    })?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if foundry && status == reqwest::StatusCode::BAD_REQUEST {
        return Ok(Vec::new());
    }
    if !status.is_success() {
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.pointer("/error/message").or_else(|| v.get("message")).or_else(|| v.get("error")).and_then(|m| m.as_str().map(str::to_string)))
            .unwrap_or_else(|| text.chars().take(160).collect());
        return Err(match status.as_u16() {
            401 | 403 => format!("the provider refused the key ({status}): {message}"),
            404 => format!("{url} does not exist ({status}); check the endpoint"),
            _ => format!("{status}: {message}"),
        });
    }
    let body: Value = serde_json::from_str(&text).map_err(|_| format!("{url} did not return JSON; check the endpoint"))?;
    let mut models = parse(&body);
    if provider.is_bedrock() {
        // The other models of Bedrock do not run on the Messages API.
        models.retain(|m| m.id.contains("anthropic."));
    }
    Ok(models)
}

/// The tokens that the provider gives a model, or nothing when it does not
/// say it. `local` also asks the servers that have their own way.
// piton: ContextRenewal.window
pub async fn window(provider: &ProviderConfig, key: Option<&Resolved>, local: bool, id: &str) -> Option<u64> {
    let listed = match list_models(provider, key).await {
        Ok(models) => models.into_iter().find(|m| m.id == id).and_then(|m| m.context),
        Err(_) if !local => return None,
        Err(_) => None,
    };
    if listed.is_some() || !local {
        return listed.filter(|n| *n > 0);
    }
    let root = provider.base_url.trim_end_matches('/').trim_end_matches("/v1").to_string();
    let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(2)).timeout(Duration::from_secs(5)).build().ok()?;
    let read = |request: reqwest::RequestBuilder| async move { request.send().await.ok()?.error_for_status().ok()?.json::<Value>().await.ok() };
    // Ollama: the loaded model first, then the size that its file states.
    if let Some(body) = read(client.get(format!("{root}/api/ps"))).await {
        if let Some(size) = loaded(&body, id) {
            return Some(size);
        }
        let shown = read(client.post(format!("{root}/api/show")).json(&serde_json::json!({"model": id}))).await;
        return shown.as_ref().and_then(stated);
    }
    // LM Studio, then llama.cpp.
    if let Some(size) = read(client.get(format!("{root}/api/v0/models"))).await.as_ref().and_then(|body| loaded(body, id)) {
        return Some(size);
    }
    read(client.get(format!("{root}/props"))).await?.pointer("/default_generation_settings/n_ctx")?.as_u64().filter(|n| *n > 0)
}

/// The size of a loaded model in the answer of Ollama or LM Studio.
fn loaded(body: &Value, id: &str) -> Option<u64> {
    let items = body.get("models").or_else(|| body.get("data"))?.as_array()?;
    let named = |item: &&Value| ["model", "name", "id"].iter().filter_map(|k| item.get(k).and_then(Value::as_str)).any(|n| n == id || n.strip_suffix(":latest") == Some(id));
    let item = items.iter().find(named)?;
    item.get("context_length").or_else(|| item.get("loaded_context_length"))?.as_u64().filter(|n| *n > 0)
}

/// The size that the file of an Ollama model states, and at most what the
/// model was made for. Without num_ctx the server decides when it loads it.
fn stated(body: &Value) -> Option<u64> {
    let parameters = body.get("parameters")?.as_str()?;
    let size: u64 = parameters.lines().find_map(|l| l.trim().strip_prefix("num_ctx"))?.trim().parse().ok()?;
    let made = body.get("model_info").and_then(Value::as_object).into_iter().flatten().find(|(k, _)| k.ends_with(".context_length")).and_then(|(_, v)| v.as_u64());
    Some(made.map_or(size, |m| size.min(m))).filter(|n| *n > 0)
}

/// Reads a model list. OpenAI, DeepSeek, Ollama and Anthropic give `data`
/// with ids. OpenRouter also gives the context and prices per token.
pub fn parse(body: &Value) -> Vec<Discovered> {
    let items = body.get("data").or_else(|| body.get("models")).and_then(Value::as_array).cloned().unwrap_or_default();
    let number = |v: Option<&Value>| v.and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
    let per_million = |v: Option<&Value>| v.and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))).map(|p| (p * 1e6 * 1e6).round() / 1e6);
    let mut out: Vec<Discovered> = items
        .iter()
        .filter_map(|item| {
            let id = item.get("id").or_else(|| item.get("name")).and_then(Value::as_str)?;
            // Gemini lists `models/<id>`, and its chat API takes the id.
            let id = id.strip_prefix("models/").unwrap_or(id).to_string();
            let pricing = item.get("pricing").and_then(|p| {
                Some(Pricing {
                    input: per_million(p.get("prompt"))?,
                    output: per_million(p.get("completion"))?,
                    cache_read: per_million(p.get("input_cache_read")),
                    cache_write: per_million(p.get("input_cache_write")),
                })
            });
            Some(Discovered {
                name: item.get("display_name").or_else(|| item.get("name")).and_then(Value::as_str).filter(|n| *n != id).map(str::to_string),
                context: number(item.get("context_length").or_else(|| item.get("context_window")).or_else(|| item.get("max_input_tokens")).or_else(|| item.get("max_model_len"))),
                max_output: number(item.pointer("/top_provider/max_completion_tokens").or_else(|| item.get("max_tokens")).or_else(|| item.get("max_output_tokens"))).map(|n| n.min(u32::MAX as u64) as u32),
                pricing,
                id,
            })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // piton: ContextRenewal.window
    /// A server gives a model less than it was made for, and says so in its
    /// own way.
    #[test]
    fn a_local_server_says_what_the_model_holds() {
        let ollama = serde_json::json!({"models": [{"name": "qwen3:latest", "model": "qwen3:latest", "context_length": 8192}]});
        assert_eq!((loaded(&ollama, "qwen3"), loaded(&ollama, "other")), (Some(8192), None));
        let studio = serde_json::json!({"data": [{"id": "qwen", "max_context_length": 262144, "loaded_context_length": 4096}, {"id": "cold", "max_context_length": 262144}]});
        assert_eq!((loaded(&studio, "qwen"), loaded(&studio, "cold")), (Some(4096), None));
        let show = |parameters: &str| serde_json::json!({"parameters": parameters, "model_info": {"nomic-bert.context_length": 2048, "general.name": "x"}});
        assert_eq!(stated(&show("stop \"x\"\nnum_ctx                        8192")), Some(2048));
        assert_eq!(stated(&show("num_ctx 1024")), Some(1024));
        assert_eq!(stated(&show("temperature 1")), None);
        assert_eq!(parse(&serde_json::json!({"data": [{"id": "vllm", "max_model_len": 40960}]}))[0].context, Some(40960));
    }

    // piton: Chat.providers
    #[test]
    fn each_cloud_has_its_own_model_list() {
        let provider = |url: &str| ProviderConfig { protocol: "anthropic".into(), base_url: url.into(), api_key_env: String::new(), headers: Default::default(), kind: None };
        let bedrock = provider("https://bedrock-mantle.us-east-1.api.aws/anthropic");
        assert_eq!(models_url(&bedrock), "https://bedrock-mantle.us-east-1.api.aws/v1/models");
        let chat = ProviderConfig { protocol: "openai".into(), ..provider("https://bedrock-mantle.us-east-1.api.aws/v1") };
        assert_eq!(models_url(&chat), "https://bedrock-mantle.us-east-1.api.aws/v1/models");
        assert!(provider("https://mine.services.ai.azure.com/anthropic").is_foundry() && !bedrock.is_foundry());
        assert_eq!(parse(&serde_json::json!({"data": [{"id": "models/gemini-x"}]}))[0].id, "gemini-x");
    }

    /// The Ollama of this computer, when one runs: set PITON_OLLAMA_MODEL.
    #[tokio::test]
    #[ignore = "needs a running Ollama"]
    async fn a_running_ollama_answers() {
        let id = std::env::var("PITON_OLLAMA_MODEL").unwrap();
        let provider = crate::config::builtin_providers().remove("ollama").unwrap();
        println!("window {:?}", window(&provider, None, true, &id).await);
    }

    /// A model list from a local mock server, as OpenRouter writes it.
    #[tokio::test]
    async fn lists_models_from_a_mock_endpoint() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0u8; 4096];
                let n = socket.read(&mut buffer).await.unwrap();
                let request = String::from_utf8_lossy(&buffer[..n]).to_string();
                let (status, body) = if request.contains("authorization: Bearer good") || request.contains("Authorization: Bearer good") {
                    ("200 OK", r#"{"data":[{"id":"b/model","context_length":200000,"pricing":{"prompt":"0.000003","completion":"0.000015"}},{"id":"a/model"}]}"#)
                } else {
                    ("401 Unauthorized", r#"{"error":{"message":"bad key"}}"#)
                };
                let reply = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let provider = ProviderConfig { protocol: "openai".into(), base_url: format!("http://{address}/v1"), api_key_env: String::new(), headers: Default::default(), kind: None };
        let good = Resolved { key: "good".into(), source: crate::credentials::Source::Session, bearer: false };
        let models = list_models(&provider, Some(&good)).await.unwrap();
        assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a/model", "b/model"]);
        assert_eq!(models[0].context, None, "an unknown context stays unknown");
        assert_eq!(models[1].context, Some(200_000));
        assert_eq!(models[1].pricing.as_ref().map(|p| (p.input, p.output)), Some((3.0, 15.0)));
        let bad = Resolved { key: "bad".into(), ..good };
        let error = list_models(&provider, Some(&bad)).await.unwrap_err();
        assert!(error.contains("refused the key") && error.contains("bad key"), "{error}");
    }
}
