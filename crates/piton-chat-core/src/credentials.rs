//! API keys. The stores and the resolution are in
//! [`piton_chat_provider::credentials`]; this module adds the keys of the
//! whole configuration.

pub use piton_chat_provider::credentials::*;

/// The keys in use, for redaction.
pub fn values(config: &crate::config::Config) -> Vec<String> {
    let models = config.providers.keys().filter_map(|name| config.credential(name));
    let search = crate::web::Provider::ALL.into_iter().filter_map(|provider| config.web.key(provider));
    models.chain(search).chain(config.judge_key()).map(|resolved| resolved.key).filter(|key| key.len() >= 8).collect()
}
