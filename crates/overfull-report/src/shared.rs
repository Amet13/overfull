//! Helpers every format uses (ported from `report/shared.ts`).

use crate::text::{WS, re};
use icu_collator::CollatorPreferences;
use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed};
use overfull_model::{
    CheckId, CheckResult, CheckStatus, Location, Problem, Report, ReportStatus, Severity,
};
use regex::Regex;
use std::cmp::Ordering;
use std::sync::LazyLock;

pub const SITE: &str = "https://amet13.github.io/overfull/";

/// Where the rule of a problem is documented. paperlock's rules have no page on this site: its
/// own link (`data.docs_url`) is used, or its repository.
pub fn docs_url(p: &Problem) -> String {
    if p.check != CheckId::Paperlock {
        return format!("{SITE}rules/{}/", p.rule);
    }
    p.data
        .as_ref()
        .and_then(|d| d.get("docs_url"))
        .and_then(|u| u.as_str())
        .filter(|u| u.starts_with("https://"))
        .unwrap_or("https://github.com/Amet13/paperlock")
        .to_string()
}

const fn severity_order(severity: Severity) -> i32 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

pub fn format_location(loc: Option<&Location>) -> String {
    let Some(loc) = loc else {
        return String::new();
    };
    if let Some(file) = loc.file.as_deref().filter(|f| !f.is_empty()) {
        return match loc.line.filter(|l| *l != 0) {
            Some(line) => format!("{file}:{line}"),
            None => file.to_string(),
        };
    }
    match loc.page.filter(|p| *p != 0) {
        Some(page) => format!("p.{page}"),
        None => String::new(),
    }
}

fn check_index(check: CheckId) -> usize {
    CheckId::ALL.iter().position(|c| *c == check).unwrap_or(0)
}

/// `String.prototype.localeCompare` in the root collation (what Node uses for `en`).
fn locale_compare(a: &str, b: &str) -> Ordering {
    static COLLATOR: LazyLock<CollatorBorrowed<'static>> = LazyLock::new(|| {
        Collator::try_new(CollatorPreferences::default(), CollatorOptions::default())
            .expect("root collator")
    });
    COLLATOR.compare(a, b)
}

/// The one reading order every format uses: errors, then warnings, then notes; then by check
/// (in `CheckId::ALL` order); then by file and line, problems without a file last (by page);
/// else as found.
fn compare_problems(a: &(usize, &Problem), b: &(usize, &Problem)) -> Ordering {
    let (ia, pa) = a;
    let (ib, pb) = b;
    let fa = pa.location.as_ref().and_then(|l| l.file.as_deref());
    let fb = pb.location.as_ref().and_then(|l| l.file.as_deref());
    let line = |p: &Problem| p.location.as_ref().and_then(|l| l.line).unwrap_or(0);
    let page = |p: &Problem| p.location.as_ref().and_then(|l| l.page).unwrap_or(0);
    severity_order(pa.severity)
        .cmp(&severity_order(pb.severity))
        .then(check_index(pa.check).cmp(&check_index(pb.check)))
        .then(i32::from(fa.is_none()).cmp(&i32::from(fb.is_none())))
        .then_with(|| locale_compare(fa.unwrap_or(""), fb.unwrap_or("")))
        .then(line(pa).cmp(&line(pb)))
        .then(page(pa).cmp(&page(pb)))
        .then(ia.cmp(ib))
}

/// Problems in reading order (see [`compare_problems`]).
pub fn sort_problems(problems: &[Problem]) -> Vec<&Problem> {
    let mut indexed: Vec<(usize, &Problem)> = problems.iter().enumerate().collect();
    indexed.sort_by(compare_problems);
    indexed.into_iter().map(|(_, p)| p).collect()
}

/// Problems from all checks in reading order.
pub fn sorted_problems(report: &Report) -> Vec<&Problem> {
    let mut indexed: Vec<(usize, &Problem)> = report
        .checks
        .iter()
        .flat_map(|c| c.problems.iter())
        .enumerate()
        .collect();
    indexed.sort_by(compare_problems);
    indexed.into_iter().map(|(_, p)| p).collect()
}

/// A piece of message text; `code` pieces were inside a matched pair of backticks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSpan {
    pub code: bool,
    pub text: String,
}

static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| re(r"`([^`\n]+)`"));

/// Splits text at matched `backtick` pairs (on one line, not empty). A backtick without a
/// partner stays in the text, so it cannot turn the rest of the message into code.
pub fn code_spans(s: &str) -> Vec<TextSpan> {
    let mut out = Vec::new();
    let mut last = 0;
    for m in CODE_SPAN.captures_iter(s) {
        let whole = m.get(0).expect("whole match");
        if whole.start() > last {
            out.push(TextSpan {
                code: false,
                text: s[last..whole.start()].to_string(),
            });
        }
        out.push(TextSpan {
            code: true,
            text: m[1].to_string(),
        });
        last = whole.end();
    }
    if last < s.len() {
        out.push(TextSpan {
            code: false,
            text: s[last..].to_string(),
        });
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub errors: u32,
    pub warnings: u32,
    pub infos: u32,
    pub passed: u32,
    pub skipped: u32,
}

pub fn tally(report: &Report) -> Tally {
    // Problems left out by --max-problems still count.
    let count = |severity: Severity| -> u32 {
        report
            .checks
            .iter()
            .map(|c| {
                let shown = c.problems.iter().filter(|p| p.severity == severity).count();
                let left: u32 = c
                    .omitted
                    .iter()
                    .flatten()
                    .filter(|o| o.severity == severity)
                    .map(|o| o.count)
                    .sum();
                u32::try_from(shown).unwrap_or(u32::MAX) + left
            })
            .sum()
    };
    let by_status = |status: CheckStatus| {
        u32::try_from(report.checks.iter().filter(|c| c.status == status).count()).unwrap_or(0)
    };
    Tally {
        errors: count(Severity::Error),
        warnings: count(Severity::Warning),
        infos: count(Severity::Info),
        passed: by_status(CheckStatus::Pass),
        skipped: by_status(CheckStatus::Skipped),
    }
}

/// One-line summary for a check: its own summary, skip reason, or a problem count.
pub fn check_line(c: &CheckResult) -> String {
    if c.status == CheckStatus::Skipped {
        return format!(
            "skipped: {}",
            c.skipped_reason.as_deref().unwrap_or("not run")
        );
    }
    if let Some(summary) = c.summary.as_deref().filter(|s| !s.is_empty()) {
        return summary.to_string();
    }
    let n = c
        .problems
        .iter()
        .filter(|p| p.severity != Severity::Info)
        .count();
    match n {
        0 => "no problems".to_string(),
        1 => "1 problem".to_string(),
        n => format!("{n} problems"),
    }
}

/// When every check was skipped, or the document checks were (status `incomplete`), one
/// sentence that says so and why (the first skipped check's reason), so a run that did not
/// look at the document is never mistaken for a pass.
pub fn not_checked_line(report: &Report) -> Option<String> {
    let reason_of = |c: &&CheckResult| c.skipped_reason.as_deref().is_some_and(|r| !r.is_empty());
    if report.status == ReportStatus::Skipped {
        let reason = report
            .checks
            .iter()
            .find(reason_of)
            .and_then(|c| c.skipped_reason.as_deref());
        return Some(format!(
            "Nothing was checked{}.",
            reason.map_or(String::new(), |r| format!(": {r}"))
        ));
    }
    if report.status != ReportStatus::Incomplete {
        return None;
    }
    let reason = report
        .checks
        .iter()
        .find(|c| CheckId::DOCUMENT.contains(&c.check) && reason_of(c))
        .and_then(|c| c.skipped_reason.as_deref());
    Some(format!(
        "The PDF and the log were not checked{}. To check only the sources, run the references and venue checks alone.",
        reason.map_or(String::new(), |r| format!(": {r}"))
    ))
}

pub fn tally_line(t: &Tally) -> String {
    let mut parts = vec![
        format!("{} to fix", t.errors),
        format!("{} to review", t.warnings),
    ];
    if t.infos > 0 {
        parts.push(format!(
            "{} note{}",
            t.infos,
            if t.infos == 1 { "" } else { "s" }
        ));
    }
    parts.push(format!("{} passed", t.passed));
    if t.skipped > 0 {
        parts.push(format!("{} skipped", t.skipped));
    }
    parts.join(" · ")
}

/// Whitespace the GitHub Actions runner trims (.NET `TrimStart`) before it looks for a
/// workflow command: every Unicode space, not just blanks and tabs.
fn runner_whitespace() -> String {
    format!(r"[{WS}\x{{85}}]")
}

static UNSAFE_CHARS: LazyLock<Regex> = LazyLock::new(|| {
    re(r"[\x{0}-\x{8}\x{b}-\x{1f}\x{7f}-\x{9f}\x{202a}-\x{202e}\x{2066}-\x{2069}]")
});
static LINE_BREAKS: LazyLock<Regex> = LazyLock::new(|| re(r"[\r\n\x{85}\x{2028}\x{2029}]+"));
static LINE_SPLIT: LazyLock<Regex> = LazyLock::new(|| re(r"\r\n|[\r\n\x{85}\x{2028}\x{2029}]"));
static COMMAND_AT_LINE_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(^|[\r\n])({}*?)(::|##\[)", runner_whitespace())).expect("valid pattern")
});

/// Makes user-derived text (from .tex/.bib/log content) safe for a single output line: line
/// breaks become spaces; other control characters (ESC, NUL, C1 controls such as U+009B CSI)
/// and bidirectional overrides are removed, so the text can neither start a new line (a
/// GitHub workflow command such as `::warning`), emit terminal escape sequences, nor
/// reorder what a reader sees.
pub fn one_line(s: &str) -> String {
    let spaced = LINE_BREAKS.replace_all(s, " ");
    UNSAFE_CHARS.replace_all(&spaced, "").into_owned()
}

/// Removes control characters and bidi overrides (see [`one_line`]), keeping line breaks.
pub fn strip_unsafe(s: &str) -> String {
    UNSAFE_CHARS.replace_all(s, "").into_owned()
}

/// Splits user-derived multi-line text into lines that are each safe (see [`one_line`]).
pub fn safe_lines(s: &str) -> Vec<String> {
    LINE_SPLIT.split(s).map(one_line).collect()
}

/// Last line of defence for text printed to CI logs: no line may start with `::` (or `##[`),
/// which GitHub Actions would execute as a workflow command. The runner splits lines at CR
/// as well as LF and trims all Unicode whitespace before matching, so a zero-width space
/// (not whitespace to .NET) is put right before the marker.
pub fn neutralize_workflow_commands(text: &str) -> String {
    // Repeat until stable: a match consumes the terminator that may start the next one.
    let mut out = text.to_string();
    loop {
        let next = COMMAND_AT_LINE_START
            .replace_all(&out, "${1}${2}\u{200b}${3}")
            .into_owned();
        if next == out {
            return out;
        }
        out = next;
    }
}
