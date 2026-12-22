//! The part of the configuration that the providers need: the endpoint of
//! each provider, its dialect and the path of the user file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProviderConfig {
    /// `anthropic`, `openai` (the Chat Completions protocol) or
    /// `openai-responses`.
    pub protocol: String,
    pub base_url: String,
    /// The environment variable that holds the key. Empty for a local
    /// server without a key.
    #[serde(default)]
    pub api_key_env: String,
    /// Extra request headers.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The dialect of the API, a name of `Kind`. It selects the request
    /// fields for reasoning and output limits. Without it, the endpoint gives
    /// it.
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
    XAi,
    Gemini,
    Moonshot,
    Zai,
    MiniMax,
    Mistral,
    Groq,
    Cerebras,
    Qwen,
    #[default]
    Generic,
}

/// How a dialect of the OpenAI chat API turns reasoning on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// No field that the harness knows.
    None,
    /// `thinking: {type}`.
    Thinking,
    /// `enable_thinking`.
    EnableThinking,
    /// `reasoning: {enabled}`, with the effort in the same object.
    Reasoning,
}

/// How the reasoning of an earlier turn goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replay {
    /// As `reasoning_content`.
    Content,
    /// As thinking parts of the content.
    Parts,
    /// Not at all: the API refuses the field or does not define one.
    Nothing,
}

impl Kind {
    const ALL: &'static [(Kind, &'static str)] = &[
        (Kind::Anthropic, "anthropic"),
        (Kind::OpenAi, "openai"),
        (Kind::DeepSeek, "deepseek"),
        (Kind::OpenRouter, "openrouter"),
        (Kind::XAi, "xai"),
        (Kind::Gemini, "gemini"),
        (Kind::Moonshot, "moonshot"),
        (Kind::Zai, "zai"),
        (Kind::MiniMax, "minimax"),
        (Kind::Mistral, "mistral"),
        (Kind::Groq, "groq"),
        (Kind::Cerebras, "cerebras"),
        (Kind::Qwen, "qwen"),
        (Kind::Generic, "generic"),
    ];

    pub fn as_str(self) -> &'static str {
        Self::ALL.iter().find(|(kind, _)| *kind == self).map_or("generic", |(_, name)| name)
    }

    pub fn parse(text: &str) -> Option<Kind> {
        Self::ALL.iter().find(|(_, name)| *name == text).map(|(kind, _)| *kind)
    }

    // piton: ChatProviders.inference
    pub fn switch(self) -> Switch {
        match self {
            Kind::DeepSeek | Kind::Moonshot | Kind::Zai | Kind::MiniMax => Switch::Thinking,
            Kind::Qwen => Switch::EnableThinking,
            Kind::OpenRouter => Switch::Reasoning,
            _ => Switch::None,
        }
    }

    /// True when the chat API of the dialect takes `reasoning_effort`.
    pub fn takes_effort(self) -> bool {
        matches!(self, Kind::OpenAi | Kind::DeepSeek | Kind::Gemini | Kind::Moonshot | Kind::MiniMax | Kind::Mistral | Kind::Groq | Kind::Cerebras)
    }

    pub fn replay(self) -> Replay {
        match self {
            Kind::Gemini | Kind::Groq | Kind::Cerebras => Replay::Nothing,
            Kind::Mistral => Replay::Parts,
            _ => Replay::Content,
        }
    }
}

/// The hosts that tell a dialect.
const HOSTS: &[(&str, Kind)] = &[
    ("api.deepseek.com", Kind::DeepSeek),
    ("openrouter.ai", Kind::OpenRouter),
    ("api.openai.com", Kind::OpenAi),
    ("api.x.ai", Kind::XAi),
    ("api.grok.com", Kind::XAi),
    ("generativelanguage.googleapis.com", Kind::Gemini),
    ("api.moonshot.", Kind::Moonshot),
    ("api.z.ai", Kind::Zai),
    ("api.minimax.io", Kind::MiniMax),
    ("api.mistral.ai", Kind::Mistral),
    ("api.groq.com", Kind::Groq),
    ("api.cerebras.ai", Kind::Cerebras),
    ("dashscope", Kind::Qwen),
];

pub(crate) fn is_bedrock(base_url: &str) -> bool {
    base_url.contains("bedrock-mantle.")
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
        HOSTS.iter().find(|(host, _)| url.contains(host)).map_or(Kind::Generic, |(_, kind)| *kind)
    }

    /// True for Claude on Amazon Bedrock, whose model list is not below the
    /// address of the Messages API.
    pub fn is_bedrock(&self) -> bool {
        self.protocol == "anthropic" && is_bedrock(&self.base_url)
    }

    /// True for Claude on Microsoft Foundry, which has no model list.
    pub fn is_foundry(&self) -> bool {
        self.protocol == "anthropic" && self.base_url.contains(".services.ai.azure.com")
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
