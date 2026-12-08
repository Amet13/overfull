//! The report formats of Overfull, ported from `packages/core/src/report`
//! (docs/design/rust-rewrite.md, phase 2): human, JSON, Markdown, SARIF, HTML and GitHub
//! annotations, plus the helpers that limit and merge findings.

#![allow(
    clippy::format_push_string,
    clippy::format_collect,
    clippy::too_many_lines,
    clippy::missing_panics_doc
)]

pub mod annotations;
pub mod dedupe;
pub mod html;
pub mod human;
pub mod json;
pub mod limit;
pub mod markdown;
pub mod sarif;
pub mod shared;
mod text;

pub use annotations::{AnnotationOptions, escape_data, escape_property, github_annotations};
pub use dedupe::{merge_duplicate_findings, merge_output};
pub use html::{HtmlOptions, ProposedFix, format_html};
pub use human::{HumanOptions, format_human};
pub use json::format_json;
pub use limit::{limit_problems, only_rules};
pub use markdown::{
    MARKDOWN_MAX_BYTES, MARKDOWN_PER_RULE, MarkdownOptions, escape_markdown, format_markdown,
};
pub use sarif::{SarifOptions, format_sarif};
pub use shared::{
    format_location, neutralize_workflow_commands, one_line, safe_lines, sort_problems,
    sorted_problems,
};
