//! Markdown for GitHub job summaries and PR comments (ported from `report/markdown.ts`).

use crate::limit::{limit_problems, omitted_lines};
use crate::shared::{
    check_line, code_spans, format_location, neutralize_workflow_commands, not_checked_line,
    one_line, sorted_problems, tally, tally_line,
};
use crate::text::is_js_space;
use overfull_model::{CheckStatus, Problem, Report, Severity};
use regex::Regex;
use std::sync::LazyLock;

const fn status_text(status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Pass => "pass",
        CheckStatus::Warn => "warn",
        CheckStatus::Fail => "fail",
        CheckStatus::Skipped => "skipped",
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

static MARKDOWN_SPECIALS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([\\`*_{}\[\]|~#])").expect("valid pattern"));

/// Escapes plain text for Markdown (and HTML), collapsing newlines.
pub fn escape_markdown(s: &str) -> String {
    MARKDOWN_SPECIALS
        .replace_all(&escape_html(&one_line(s)), r"\$1")
        .into_owned()
}

/// Renders text whose `backtick` pairs are code: code becomes `<code>`, the rest is escaped.
fn inline(s: &str) -> String {
    code_spans(&one_line(s))
        .iter()
        .map(|span| {
            if span.code {
                format!(
                    "<code>{}</code>",
                    escape_html(&span.text).replace('|', "&#124;")
                )
            } else {
                escape_markdown(&span.text)
            }
        })
        .collect()
}

fn problem_item(p: &Problem) -> String {
    let loc = format_location(p.location.as_ref());
    let severity = match p.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    };
    let head = format!(
        "- **{severity}**{} {} <sub>{}</sub>",
        if loc.is_empty() {
            String::new()
        } else {
            format!(" <code>{}</code>", escape_html(&one_line(&loc)))
        },
        inline(&p.message),
        escape_html(&one_line(&p.rule))
    );
    let mut lines = vec![head];
    if let Some(detail) = p.detail.as_deref().filter(|d| !d.is_empty()) {
        lines.push(format!("  - Why: {}", inline(detail)));
    }
    if let Some(fix) = p.fix.as_deref().filter(|f| !f.is_empty()) {
        lines.push(format!("  - Fix: {}", inline(fix)));
    }
    lines.join("\n")
}

/// Entries listed by key, at most this many; the rest are counted.
const MAX_VOUCHED: usize = 20;

/// The entries the author vouched for (`note = {overfull: author-provided}`) that no index
/// confirmed, in one line a reviewer sees without opening the details.
fn vouched_line(report: &Report) -> Option<String> {
    let vouched: Vec<&Problem> = report
        .checks
        .iter()
        .flat_map(|c| c.problems.iter())
        .filter(|p| {
            p.data
                .as_ref()
                .and_then(|d| d.get("authorProvided"))
                .is_some_and(|v| v == &serde_json::Value::Bool(true))
        })
        .collect();
    if vouched.is_empty() {
        return None;
    }
    let items: Vec<String> = vouched
        .iter()
        .take(MAX_VOUCHED)
        .map(|p| {
            let loc = format_location(p.location.as_ref());
            let key = match p.data.as_ref().and_then(|d| d.get("key")) {
                None | Some(serde_json::Value::Null) => String::new(),
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
            };
            format!(
                "<code>{}</code>{}",
                escape_html(&one_line(&key)),
                if loc.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", escape_html(&one_line(&loc)))
                }
            )
        })
        .collect();
    let more = vouched.len() - items.len();
    Some(format!(
        "**Vouched for by the author, not verified ({}):** {}{}. Check them by hand before submission.",
        vouched.len(),
        items.join(", "),
        if more > 0 {
            format!(", and {more} more")
        } else {
            String::new()
        }
    ))
}

/// Problems of one rule listed per check before the rest are counted.
pub const MARKDOWN_PER_RULE: u32 = 20;

/// GitHub keeps at most 1 MiB of a step's job summary and shows nothing of a larger one. The
/// Markdown stops listing items before this many bytes, which leaves room to spare.
pub const MARKDOWN_MAX_BYTES: usize = 900_000;

#[derive(Debug, Clone, Default)]
pub struct MarkdownOptions {
    /// At most this many problems of each rule in each check; the rest are counted. 0 lists
    /// all. Default [`MARKDOWN_PER_RULE`].
    pub per_rule: Option<u32>,
    /// Stop listing items before the text reaches this many bytes of UTF-8.
    pub max_bytes: Option<usize>,
    /// Where every item can be read, said when items are left out for lack of room, as text
    /// whose `backtick` pairs are code.
    pub full_report: Option<String>,
}

/// Room kept for what follows the last item: closing tags and the line on what was left out.
const TAIL_BYTES: usize = 2_000;

/// Every problem the report found, including those a limit left out and counted.
fn problem_count(report: &Report) -> usize {
    report
        .checks
        .iter()
        .map(|c| {
            c.problems.len()
                + c.omitted
                    .iter()
                    .flatten()
                    .map(|o| o.count as usize)
                    .sum::<usize>()
        })
        .sum()
}

/// Markdown for GitHub job summaries and PR comments: at most `per_rule` problems of a rule
/// per check, and never more than `max_bytes`. Statuses and counts are those of the full
/// report.
pub fn format_markdown(report: &Report, opts: &MarkdownOptions) -> String {
    let shown = limit_problems(
        report,
        f64::from(opts.per_rule.unwrap_or(MARKDOWN_PER_RULE)),
        None,
    );
    let budget = opts
        .max_bytes
        .unwrap_or(MARKDOWN_MAX_BYTES)
        .saturating_sub(TAIL_BYTES);
    let mut out: Vec<String> = Vec::new();
    let target = report
        .target
        .as_deref()
        .filter(|t| !t.is_empty())
        .map_or(String::new(), |t| format!(" — {}", escape_markdown(t)));
    let word = if report.status == overfull_model::ReportStatus::Skipped {
        "NOTHING CHECKED".to_string()
    } else {
        status_word(report)
    };
    out.push(format!("## Overfull preflight: {word}{target}"));
    out.push(String::new());
    if let Some(why) = not_checked_line(report) {
        out.push(inline(&why));
        out.push(String::new());
    }
    out.push("| Check | Status | Summary |".to_string());
    out.push("| --- | --- | --- |".to_string());
    for c in &report.checks {
        out.push(format!(
            "| {} | {} | {} |",
            check_id(c.check),
            status_text(c.status),
            inline(&check_line(c))
        ));
    }
    out.push(String::new());
    out.push(tally_line(&tally(report)));
    out.push(String::new());
    if let Some(vouched) = vouched_line(report) {
        out.push(vouched);
        out.push(String::new());
    }
    let mut size = out.join("\n").len();
    let mut told: usize = 0;
    let mut full = false;
    let problems = sorted_problems(&shown);
    macro_rules! add {
        ($line:expr) => {{
            let line: String = $line;
            size += line.len() + 1;
            out.push(line);
        }};
    }
    for c in &shown.checks {
        let mine: Vec<&&Problem> = problems.iter().filter(|p| p.check == c.check).collect();
        let more = omitted_lines(c, |rule| format!("`{rule}`"));
        if mine.is_empty() && more.is_empty() {
            continue;
        }
        let open = if mine.iter().any(|p| p.severity == Severity::Error) {
            " open"
        } else {
            ""
        };
        let head = format!(
            "<details{open}><summary><b>{}</b>: {} item{}</summary>",
            check_id(c.check),
            mine.len(),
            if mine.len() == 1 { "" } else { "s" }
        );
        if size + head.len() > budget {
            full = true;
            break;
        }
        add!(head);
        add!(String::new());
        for p in &mine {
            let item = problem_item(p);
            if size + item.len() > budget {
                full = true;
                break;
            }
            add!(item);
            told += 1;
        }
        if !full {
            for l in &more {
                add!(format!("- … {l}"));
            }
            told += c
                .omitted
                .iter()
                .flatten()
                .map(|o| o.count as usize)
                .sum::<usize>();
        }
        add!(String::new());
        add!("</details>".to_string());
        add!(String::new());
        if full {
            break;
        }
    }
    let left = problem_count(report).saturating_sub(told);
    if full && left > 0 {
        let where_ = opts
            .full_report
            .clone()
            .unwrap_or_else(|| "`overfull check --json` lists every item.".to_string());
        out.push(format!(
            "**{left} more item{} not listed:** GitHub shows a job summary only up to 1 MiB. {}",
            if left == 1 { "" } else { "s" },
            inline(&where_)
        ));
    }
    format!(
        "{}\n",
        neutralize_workflow_commands(out.join("\n").trim_end_matches(is_js_space))
    )
}

fn status_word(report: &Report) -> String {
    serde_json::to_value(report.status)
        .ok()
        .and_then(|v| v.as_str().map(str::to_uppercase))
        .unwrap_or_default()
}

fn check_id(check: overfull_model::CheckId) -> String {
    serde_json::to_value(check)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}
