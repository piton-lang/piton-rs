//! The part of the configuration that the providers need: the endpoint of
//! each provider, its dialect and the path of the user file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProviderConfig {
    /// `anthropic` or `openai` (the Chat Completions protocol).
    pub protocol: String,
    pub base_url: String,
    /// The environment variable that holds the key. Empty for a local
    /// server without a key.
    #[serde(default)]
    pub api_key_env: String,
    /// Extra request headers.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The dialect of the API: `anthropic`, `openai`, `deepseek`,
    /// `openrouter` or `generic`. It selects the request fields for
    /// reasoning and output limits. Without it, the endpoint gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// The dialect of a provider API. Each dialect has its own fields for
/// reasoning, effort and the output limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Anthropic,
    OpenAi,
    DeepSeek,
    OpenRouter,
    #[default]
    Generic,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Anthropic => "anthropic",
            Kind::OpenAi => "openai",
            Kind::DeepSeek => "deepseek",
            Kind::OpenRouter => "openrouter",
            Kind::Generic => "generic",
        }
    }

    pub fn parse(text: &str) -> Option<Kind> {
        match text {
            "anthropic" => Some(Kind::Anthropic),
            "openai" => Some(Kind::OpenAi),
            "deepseek" => Some(Kind::DeepSeek),
            "openrouter" => Some(Kind::OpenRouter),
            "generic" => Some(Kind::Generic),
            _ => None,
        }
    }
}

impl ProviderConfig {
    pub fn kind(&self) -> Kind {
        if let Some(kind) = self.kind.as_deref().and_then(Kind::parse) {
            return kind;
        }
        if self.protocol == "anthropic" {
            return Kind::Anthropic;
        }
        let url = self.base_url.to_ascii_lowercase();
        if url.contains("api.deepseek.com") {
            Kind::DeepSeek
        } else if url.contains("openrouter.ai") {
            Kind::OpenRouter
        } else if url.contains("api.openai.com") {
            Kind::OpenAi
        } else {
            Kind::Generic
        }
    }
}

pub fn user_path() -> PathBuf {
    if let Some(path) = std::env::var_os("PITON_CHAT_CONFIG") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("piton").join("chat.toml")
}
