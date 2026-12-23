//! The core value model, diagnostics, and name rules that all Piton crates share.

pub mod diagnostics;
pub mod names;
pub mod paths;
pub mod text;
pub mod value;

pub use diagnostics::{Diagnostic, DiagnosticSink, Label, LineIndex, Severity, Span};
pub use names::{is_valid_artifact_name, is_valid_keyword, kebab_case, split_words, title_case};
pub use text::{Segment, Text};
pub use value::{
    format_number, AnchorId, AnchorView, EmptyAnchors, Mixed, MixedItem, Properties, Ref, Value,
    ValueKind,
};
