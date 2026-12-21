//! Specification development services.
//!
//! These services use the semantic core (`piton-query`) and the source
//! utilities (`piton-source`). None of them is a required workflow:
//!
//! - [`workspace`] opens a project and compiles it on request;
//! - [`revision`] makes snapshots of git revisions, directories and the
//!   baseline, without a checkout;
//! - [`associations`] reads the implementation associations of a
//!   declaration and finds the declarations of a source file;
//! - [`landmarks`] finds the `piton:` comments of the code and checks that
//!   each one names a declaration;
//! - [`baseline`] records which declarations a developer or an agent
//!   reported as implemented, and tells what is outstanding;
//! - [`context`] assembles the context for one task;
//! - [`tools`] is the one set of Piton tools for the MCP server and for
//!   Piton Chat;
//! - [`mcp`] is the MCP server.

pub mod associations;
pub mod baseline;
pub mod context;
pub mod doc;
pub mod grounding;
pub mod landmarks;
pub mod mcp;
pub mod render;
pub mod revision;
pub mod tools;
pub mod workspace;

pub use workspace::Workspace;

#[cfg(test)]
mod tests;
