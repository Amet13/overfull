//! Build-log analysis, ported from `packages/core/src/log` (docs/design/rust-rewrite.md, phase 1).
//!
//! [`parse_log`] extracts errors, warnings and facts about the run from a TeX log.

pub mod lines;
pub mod parse;
pub mod paths;
pub mod text;
pub mod types;

pub use parse::parse_log;
pub use types::{LogError, LogOutputFile, LogWarning, LogWarningKind, ParsedLog};
