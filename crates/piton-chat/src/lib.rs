//! Piton Chat: a terminal agent harness.
//!
//! This crate holds the terminal interface ([`tui`]) and the command entry
//! ([`cli`]). The agent loop, the tools, the providers and the run without
//! the interface are in piton-chat-core.

pub mod cli;
pub mod tui;
