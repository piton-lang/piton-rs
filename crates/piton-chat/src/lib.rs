//! Piton Chat: a terminal agent harness.
//!
//! It talks to model APIs directly ([`provider`]). It runs one simple agent
//! loop ([`agent`]) with a small set of tools ([`tools`]). The user can
//! examine the context, the usage and the session on disk. It works in any
//! project; in a project with Piton specifications it also offers the
//! Piton tools. The terminal interface is in [`tui`], and [`headless`] runs
//! one prompt without it.

pub mod accounting;
pub mod agent;
pub mod auto;
pub mod card;
pub mod cli;
pub mod config;
pub mod connection;
pub mod context;
pub mod coverage;
pub mod credentials;
pub mod drafts;
pub mod handover;
pub mod test_files;
pub mod headless;
pub mod brief;
pub mod checks;
pub mod guidance;
pub mod import;
pub mod independence;
pub mod inference;
pub mod inspect;
pub mod instructions;
pub mod ledger;
pub mod live;
pub mod preview;
pub mod selector;
pub mod strategy;
pub mod understand;
pub mod localize;
pub mod memory;
pub mod monitor;
pub mod permissions;
pub mod probe;
pub mod profile;
pub mod prompt;
pub mod provider;
pub mod readiness;
pub mod reference;
pub mod deliver;
pub mod tree;
pub mod renewal;
pub mod review;
pub mod secrets;
pub mod session;
pub mod settings;
pub mod setup;
pub mod tools;
pub mod tui;
pub mod usage;
pub mod web;
pub mod workflow;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod routing_tests;
#[cfg(test)]
mod validity_tests;
#[cfg(test)]
mod import_tests;
#[cfg(test)]
mod knowledge_tests;
#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
mod coverage_tests;
#[cfg(test)]
mod tree_tests;
#[cfg(test)]
mod handoff_tests;
#[cfg(test)]
mod objective_tests;
#[cfg(test)]
mod compaction_tests;
#[cfg(test)]
mod renewal_tests;
#[cfg(test)]
mod settlement_tests;
#[cfg(test)]
mod expertise_tests;
#[cfg(test)]
mod realtime_tests;
#[cfg(test)]
mod fidelity_tests;
#[cfg(test)]
mod continuation_tests;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod execution_tests;
#[cfg(test)]
mod status_tests;

/// `project instructions` → `Project instructions`.
pub fn render_title(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Sets the version of the executable that runs the chat.
pub fn set_version(version: &str) {
    let _ = VERSION.set(version.to_string());
}

/// The version of the executable, or of this crate without one.
// piton: ExecutionRecord.end
pub fn version() -> &'static str {
    VERSION.get().map(String::as_str).unwrap_or(env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod boundary_tests;
#[cfg(test)]
mod independence_tests;
#[cfg(test)]
mod grounding_tests;
#[cfg(test)]
mod delivery_tests;
