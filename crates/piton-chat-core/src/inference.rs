//! Inference settings: the fields of a request for reasoning, temperature,
//! top_p and output.
//!
//! The settings come from three places, and the later one wins. These are
//! the model configuration, the harness profile and the choice of the
//! session. The reasoning controls of the interface make that choice. The result is checked against
//! what the model and the provider dialect support. A field that the
//! provider does not support is not sent; a warning says why.

use crate::config::{Config, Kind, ModelConfig};
use crate::profile::ReasoningChoice;
use crate::provider::Params;

/// The resolved settings of a request.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub params: Params,
    pub max_tokens: u32,
    pub options: serde_json::Map<String, serde_json::Value>,
    /// Settings that were not sent, with the reason.
    pub warnings: Vec<String>,
}

impl Settings {
    /// A short text for the status line, such as `reasoning high`.
    pub fn label(&self) -> String {
        match (self.params.reasoning, &self.params.effort) {
            (Some(false), _) => "reasoning off".into(),
            (_, Some(effort)) => format!("reasoning {effort}"),
            (Some(true), None) => "reasoning on".into(),
            (None, None) => "reasoning default".into(),
        }
    }
}

pub fn resolve(config: &Config, model: &ModelConfig, session: &ReasoningChoice) -> Settings {
    let kind = config.provider_kind(model);
    let harness = &config.harness;
    let defaults = ReasoningChoice { enabled: model.reasoning.enabled, effort: model.reasoning.effort.clone() };
    let choice = session.over(&harness.reasoning.over(&defaults));
    let mut warnings = Vec::new();
    let mut params = Params { kind, ..Params::default() };
    let capability = &model.reasoning;

    // Reasoning on or off.
    params.reasoning = match (choice.enabled, kind) {
        (Some(false), _) if capability.can_disable == Some(false) => {
            warnings.push(format!("{} cannot turn reasoning off; it stays on (lower the effort instead)", model.id));
            Some(true)
        }
        (Some(false), Kind::OpenAi | Kind::Generic) if capability.can_disable.is_none() => {
            warnings.push(format!("the provider of {} has no known switch for reasoning; nothing is sent", model.id));
            None
        }
        (Some(true), Kind::OpenAi | Kind::Generic) => None,
        (enabled, _) => enabled,
    };
    if params.reasoning == Some(false) {
        params.off_type = capability.off_type.clone();
    }

    // Effort.
    if let Some(effort) = &choice.effort {
        let supported = capability.efforts.is_empty() || capability.efforts.iter().any(|e| e == effort);
        if params.reasoning == Some(false) {
            // An effort has no effect without reasoning.
        } else if !supported {
            warnings.push(format!("{} does not take effort `{effort}` (it takes {}); nothing is sent", model.id, capability.efforts.join(", ")));
        } else if kind == Kind::Generic {
            warnings.push(format!("the provider of {} is generic, so the harness does not know its effort field; set it in the model options", model.id));
        } else {
            params.effort = Some(effort.clone());
        }
    }

    // Temperature and top_p.
    let temperature = harness.temperature.or(model.temperature);
    let top_p = harness.top_p.or(model.top_p);
    let reasoning_on = params.reasoning != Some(false);
    match kind {
        Kind::Anthropic => {
            if temperature.is_some() || top_p.is_some() {
                warnings.push("temperature and top_p are not sent: the Anthropic API rejects sampling fields".into());
            }
        }
        Kind::DeepSeek if reasoning_on => {
            if temperature.is_some() {
                warnings.push("temperature is not sent: DeepSeek ignores it in thinking mode".into());
            }
            params.top_p = top_p;
        }
        _ => {
            params.temperature = temperature;
            params.top_p = top_p;
        }
    }
    let parallel = harness.parallel_tool_calls.or(model.parallel_tool_calls);
    match (kind, parallel) {
        (Kind::Anthropic | Kind::DeepSeek, Some(_)) => {
            warnings.push(format!("parallel_tool_calls is not sent: the {} API has no such field", kind.as_str()));
        }
        (_, parallel) => params.parallel_tool_calls = parallel,
    }

    let mut options = model.options.clone();
    for (key, value) in &harness.options {
        options.insert(key.clone(), value.clone());
    }
    let max_tokens = harness.max_output.unwrap_or(model.max_output);
    Settings { params, max_tokens, options, warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ProjectFile, UserFile};

    #[test]
    fn dialects() {
        let config = Config::merge(UserFile::default(), ProjectFile::default(), "u".into(), None);
        let opus = config.model("opus").unwrap();
        let settings = resolve(&config, opus, &ReasoningChoice::default());
        assert_eq!(settings.params.reasoning, Some(true));
        assert_eq!(settings.params.effort.as_deref(), Some("high"));
        let off = resolve(&config, opus, &ReasoningChoice { enabled: Some(false), effort: None });
        assert_eq!(off.params.reasoning, Some(true), "Opus cannot turn reasoning off");
        assert_eq!(off.warnings.len(), 1);
        let sonnet = resolve(&config, config.model("sonnet").unwrap(), &ReasoningChoice { enabled: Some(false), effort: None });
        assert_eq!((sonnet.params.reasoning, sonnet.params.off_type.as_deref()), (Some(false), Some("between_tools")));
        let flash = resolve(&config, config.model("deepseek").unwrap(), &ReasoningChoice { enabled: None, effort: Some("max".into()) });
        assert_eq!(flash.params.kind, Kind::DeepSeek);
        assert_eq!(flash.params.effort.as_deref(), Some("max"));
        let bad = resolve(&config, config.model("deepseek").unwrap(), &ReasoningChoice { enabled: None, effort: Some("xhigh".into()) });
        assert!(bad.params.effort.is_none() && !bad.warnings.is_empty());
    }
}
