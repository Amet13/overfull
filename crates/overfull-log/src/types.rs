//! Types produced by the build-log parser, ported from `log/types.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The `l.<n>` context split into the text before and after the point TeX stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorSource {
    pub before: String,
    pub after: String,
}

/// A TeX error (`! …` or `file:line: …`) with the context TeX printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogError {
    /// The message without the `! ` / `file:line: ` prefix, continuation lines joined.
    pub message: String,
    /// Project-relative file the error belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Source line from `l.<n>` or the `file:line:` prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Context lines TeX printed (pairs of "before" and "after" lines, `l.<n>` last).
    pub context: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ErrorSource>,
    /// TeX's help text.
    pub help: Vec<String>,
    /// Text of a preceding `Runaway argument?` report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runaway: Option<String>,
    /// The complete raw lines of this error.
    pub raw: String,
    /// 1-based line in the log file where the error starts.
    #[serde(rename = "logLine")]
    pub log_line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogWarningKind {
    UndefinedCitation,
    UndefinedReference,
    UndefinedReferencesSummary,
    DuplicateLabel,
    LabelsChanged,
    RerunLatex,
    RerunBiber,
    RerunBibtex,
    BibEntryNotFound,
    EmptyBibliography,
    NoFile,
    Overfull,
    Underfull,
    FontSubstitution,
    MissingGlyph,
    PdfStringToken,
    FontFeature,
    FloatTooLarge,
    Other,
}

/// A warning or diagnostic (`LaTeX Warning`, `Package … Warning`, boxes, missing characters…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogWarning {
    pub kind: LogWarningKind,
    /// Message with continuation lines joined.
    pub message: String,
    /// Package or source that issued it (`LaTeX`, `biblatex`, `Font`, `TeX`).
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Extracted facts: `key`, `label`, `amountPt`, `lines`, `from`/`to`, `char`…
    pub data: Map<String, Value>,
    pub raw: String,
    /// 1-based line in the log file where the warning starts.
    #[serde(rename = "logLine")]
    pub log_line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogOutputFile {
    pub name: String,
    pub pages: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// What another tool run would change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RerunNeeded {
    pub latex: bool,
    pub biber: bool,
    pub bibtex: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParsedLog {
    /// e.g. `LuaHBTeX 1.24.0 (TeX Live 2026)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// Format name from the banner, e.g. `lualatex`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    pub errors: Vec<LogError>,
    pub warnings: Vec<LogWarning>,
    #[serde(
        default,
        rename = "outputFile",
        skip_serializing_if = "Option::is_none"
    )]
    pub output_file: Option<LogOutputFile>,
    /// TeX reported `No pages of output.`
    #[serde(rename = "noPages")]
    pub no_pages: bool,
    /// The run stopped early (`Emergency stop`, `==> Fatal error occurred`, capacity exceeded).
    pub fatal: bool,
    #[serde(rename = "rerunNeeded")]
    pub rerun_needed: RerunNeeded,
    /// Every file TeX opened, in order.
    pub files: Vec<String>,
}
