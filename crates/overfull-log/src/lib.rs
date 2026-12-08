//! Build-log analysis, ported from `packages/core/src/log` (docs/design/rust-rewrite.md, phase 1).
//!
//! [`parse_log`] extracts errors, warnings and facts about the run from a TeX log.

pub mod analyze;
pub mod bibliography;
pub mod data;
pub mod explain;
pub mod hints;
pub mod lines;
pub mod parse;
pub mod paths;
pub mod rules;
pub mod text;
pub mod types;

pub use analyze::{AnalyzeLogOptions, LogAnalysis, analyze_log, output_summary};
pub use bibliography::{BibliographySources, TexFile, attribute_bibliography};
pub use parse::parse_log;
pub use rules::log_rules;
pub use types::{LogError, LogOutputFile, LogWarning, LogWarningKind, ParsedLog};
