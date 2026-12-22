//! The result model of Overfull, ported from `packages/core/src/types.ts`.
//!
//! Every check reports [`Problem`]s grouped into a [`CheckResult`]; reporters see only
//! this model. The serde output matches the TypeScript JSON as a value: the same fields, the same
//! omitted optional fields and `lowercase` enum values. Object key order inside a
//! problem is fixed here; the TypeScript order varies by call site and is not part of
//! the contract.

mod sha256;
pub use sha256::{sha256_hex, sha256_hex_bytes};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The major version of the JSON shapes (`schema_version` in each `--json` object).
pub const JSON_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// The five checks Overfull runs, in the order reports use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckId {
    Build,
    Output,
    References,
    Accessibility,
    Venue,
    Paperlock,
}

impl CheckId {
    pub const ALL: [CheckId; 6] = [
        CheckId::Build,
        CheckId::Output,
        CheckId::References,
        CheckId::Accessibility,
        CheckId::Venue,
        CheckId::Paperlock,
    ];

    /// The checks that read the built document (the log and the PDF).
    pub const DOCUMENT: [CheckId; 3] = [CheckId::Build, CheckId::Output, CheckId::Accessibility];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
    Skipped,
}

/// A check status, or `incomplete` (see [`report_status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportStatus {
    Pass,
    Warn,
    Fail,
    Skipped,
    Incomplete,
}

impl From<CheckStatus> for ReportStatus {
    fn from(status: CheckStatus) -> Self {
        match status {
            CheckStatus::Pass => ReportStatus::Pass,
            CheckStatus::Warn => ReportStatus::Warn,
            CheckStatus::Fail => ReportStatus::Fail,
            CheckStatus::Skipped => ReportStatus::Skipped,
        }
    }
}

/// Where a problem is: the location object of Interop v1 (`docs/interop.md`).
/// Every field is optional; a check leaves out what it does not know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// Path relative to the project root, forward slashes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// 1-based column of the start, in Unicode code points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    /// 1-based column just after the last character (exclusive), in code points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// 1-based column, in code points, of the byte offset `index` in `line`.
///
/// `index` must lie on a character boundary; a larger index counts the whole line.
pub fn code_point_column(line: &str, index: usize) -> u32 {
    let end = index.min(line.len());
    let prefix = line.get(..end).unwrap_or(line);
    u32::try_from(prefix.chars().count())
        .unwrap_or(u32::MAX)
        .saturating_add(1)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    /// Stable kebab-case rule id. Never renamed once released.
    pub rule: String,
    pub check: CheckId,
    pub severity: Severity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    /// Why it happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Number of follow-on problems hidden under this one (log cascades).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<u32>,
    /// Raw evidence (log lines, bib entry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// Machine-readable extras for agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Map<String, Value>>,
}

/// Problems left out of a result by `--max-problems`, per rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Omitted {
    pub rule: String,
    pub severity: Severity,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckResult {
    pub check: CheckId,
    pub status: CheckStatus,
    pub problems: Vec<Problem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Present when the status is `skipped`.
    #[serde(
        default,
        rename = "skippedReason",
        skip_serializing_if = "Option::is_none"
    )]
    pub skipped_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted: Option<Vec<Omitted>>,
}

/// What a run assumed when there was no `overfull.yml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assumed {
    pub main: String,
    #[serde(rename = "mainSource")]
    pub main_source: String,
    pub jobname: String,
    pub profile: String,
    #[serde(
        default,
        rename = "profileHow",
        skip_serializing_if = "Option::is_none"
    )]
    pub profile_how: Option<String>,
    pub bib: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub tool: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assumed: Option<Assumed>,
    pub status: ReportStatus,
    pub checks: Vec<CheckResult>,
}

/// Documentation for one rule. Drives `overfull explain`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleInfo {
    pub id: String,
    pub check: CheckId,
    pub severity: Severity,
    pub title: String,
    pub summary: String,
    pub fix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corpus: Option<String>,
}

/// The status of a check from its problems.
pub fn status_of(problems: &[Problem]) -> CheckStatus {
    if problems.iter().any(|p| p.severity == Severity::Error) {
        CheckStatus::Fail
    } else if problems.iter().any(|p| p.severity == Severity::Warning) {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    }
}

/// The overall report status. Skipped checks are ignored, unless every check was
/// skipped: then nothing was checked and the status is `skipped`, not `pass`. When the
/// document checks that were asked for were all skipped, the status is `incomplete`
/// instead of `pass` or `warn`; a failure still reads `fail`.
pub fn report_status(checks: &[CheckResult]) -> ReportStatus {
    let skipped = |c: &CheckResult| c.status == CheckStatus::Skipped;
    if !checks.is_empty() && checks.iter().all(skipped) {
        return ReportStatus::Skipped;
    }
    if checks.iter().any(|c| c.status == CheckStatus::Fail) {
        return ReportStatus::Fail;
    }
    let mut document = checks
        .iter()
        .filter(|c| CheckId::DOCUMENT.contains(&c.check))
        .peekable();
    if document.peek().is_some() && document.all(skipped) {
        return ReportStatus::Incomplete;
    }
    if checks.iter().any(|c| c.status == CheckStatus::Warn) {
        return ReportStatus::Warn;
    }
    ReportStatus::Pass
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(severity: Severity) -> Problem {
        Problem {
            rule: "x".into(),
            check: CheckId::Build,
            severity,
            message: "m".into(),
            location: None,
            detail: None,
            fix: None,
            related: None,
            evidence: None,
            data: None,
        }
    }

    fn result(check: CheckId, status: CheckStatus) -> CheckResult {
        CheckResult {
            check,
            status,
            problems: vec![],
            summary: None,
            skipped_reason: None,
            stats: None,
            omitted: None,
        }
    }

    #[test]
    fn status_of_takes_the_worst_severity() {
        assert_eq!(status_of(&[]), CheckStatus::Pass);
        assert_eq!(status_of(&[problem(Severity::Info)]), CheckStatus::Pass);
        assert_eq!(
            status_of(&[problem(Severity::Warning), problem(Severity::Info)]),
            CheckStatus::Warn
        );
        assert_eq!(
            status_of(&[problem(Severity::Warning), problem(Severity::Error)]),
            CheckStatus::Fail
        );
    }

    #[test]
    fn report_status_rules() {
        use CheckStatus::{Fail, Pass, Skipped, Warn};
        assert_eq!(report_status(&[]), ReportStatus::Pass);
        let all_skipped = [
            result(CheckId::Build, Skipped),
            result(CheckId::Venue, Skipped),
        ];
        assert_eq!(report_status(&all_skipped), ReportStatus::Skipped);
        let incomplete = [
            result(CheckId::Build, Skipped),
            result(CheckId::Venue, Pass),
        ];
        assert_eq!(report_status(&incomplete), ReportStatus::Incomplete);
        let failed = [
            result(CheckId::Build, Skipped),
            result(CheckId::Venue, Fail),
        ];
        assert_eq!(report_status(&failed), ReportStatus::Fail);
        let warned = [result(CheckId::Build, Pass), result(CheckId::Venue, Warn)];
        assert_eq!(report_status(&warned), ReportStatus::Warn);
        let references_only = [result(CheckId::References, Pass)];
        assert_eq!(report_status(&references_only), ReportStatus::Pass);
    }

    #[test]
    fn columns_count_code_points() {
        assert_eq!(code_point_column("abc", 0), 1);
        assert_eq!(code_point_column("abc", 2), 3);
        // "é" is two bytes but one code point; "😀" is four bytes.
        assert_eq!(code_point_column("é😀x", 6), 3);
        assert_eq!(code_point_column("ab", 99), 3);
    }

    #[test]
    fn optional_fields_are_left_out() {
        let json = serde_json::to_string(&problem(Severity::Error)).unwrap();
        assert_eq!(
            json,
            r#"{"rule":"x","check":"build","severity":"error","message":"m"}"#
        );
    }
}
