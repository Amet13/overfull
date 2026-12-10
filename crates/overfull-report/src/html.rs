//! A self-contained HTML page of the report (ported from `report/html.ts`): no scripts, no
//! external files, light and dark, printable. Every piece of text from the project or the
//! network is escaped.

use crate::shared::{
    check_line, code_spans, format_location, not_checked_line, sort_problems, strip_unsafe, tally,
    tally_line,
};
use overfull_model::{CheckStatus, Problem, Report, ReportStatus, Severity};
use serde::{Deserialize, Serialize};

fn esc(s: &str) -> String {
    let mut out = String::new();
    for c in strip_unsafe(s).chars() {
        match c {
            '&' | '<' | '>' | '"' | '\'' => out.push_str(&format!("&#{};", u32::from(c))),
            _ => out.push(c),
        }
    }
    out
}

/// Inline `code` spans (matched backtick pairs, as in Markdown); everything else is escaped
/// text.
fn inline(s: &str) -> String {
    code_spans(&strip_unsafe(s))
        .iter()
        .map(|span| {
            if span.code {
                format!("<code>{}</code>", esc(&span.text))
            } else {
                esc(&span.text)
            }
        })
        .collect()
}

const fn status_word(status: ReportStatus) -> &'static str {
    match status {
        ReportStatus::Pass => "Pass",
        ReportStatus::Warn => "To review",
        ReportStatus::Fail => "To fix",
        ReportStatus::Skipped => "Nothing checked",
        ReportStatus::Incomplete => "Incomplete",
    }
}

const fn check_word(status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Pass => "pass",
        CheckStatus::Warn => "review",
        CheckStatus::Fail => "fix",
        CheckStatus::Skipped => "skipped",
    }
}

const fn status_class(status: ReportStatus) -> &'static str {
    match status {
        ReportStatus::Pass => "pass",
        ReportStatus::Warn => "warn",
        ReportStatus::Fail => "fail",
        ReportStatus::Skipped => "skipped",
        ReportStatus::Incomplete => "incomplete",
    }
}

const fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "Fix",
        Severity::Warning => "Review",
        Severity::Info => "Note",
    }
}

const fn severity_class(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    }
}

const CSS: &str = r#"
:root{color-scheme:light dark;--bg:#f6f5f1;--ink:#161a2b;--dim:#5b6274;--line:#d9d6cc;--card:#fff;
--fail:#b3261e;--warn:#8a5a00;--pass:#1e6b3a;--info:#2f5d8a;--code:#ecebe4}
@media (prefers-color-scheme:dark){:root{--bg:#12141c;--ink:#e8e6df;--dim:#9aa1b2;--line:#2b2f3d;
--card:#191c27;--fail:#ff8a80;--warn:#f2c267;--pass:#7fd49b;--info:#8fbfe8;--code:#232735}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);
font:16px/1.55 ui-serif,Georgia,"Times New Roman",serif}
main{max-width:920px;margin:0 auto;padding:40px 20px 64px}
header{display:flex;flex-wrap:wrap;gap:12px 24px;align-items:baseline;justify-content:space-between;
border-bottom:2px solid var(--ink);padding-bottom:16px}
h1{font-size:28px;line-height:1.2;margin:0;overflow-wrap:anywhere}
.stamp{font:600 13px/1 ui-sans-serif,system-ui,sans-serif;letter-spacing:.12em;text-transform:uppercase;
border:2px solid currentColor;padding:8px 12px;transform:rotate(-2deg)}
.s-fail{color:var(--fail)}.s-warn{color:var(--warn)}.s-pass{color:var(--pass)}.s-skipped{color:var(--dim)}.s-incomplete{color:var(--warn)}
.meta,.tally{color:var(--dim);font:14px/1.5 ui-sans-serif,system-ui,sans-serif;margin:12px 0 0}
table{width:100%;border-collapse:collapse;margin:28px 0 8px;font:15px/1.4 ui-sans-serif,system-ui,sans-serif}
th,td{text-align:left;padding:10px 8px;border-bottom:1px solid var(--line);vertical-align:top}
th{font-weight:600;white-space:nowrap}td.st{white-space:nowrap;font-weight:600}
h2{font-size:20px;margin:36px 0 8px}
.p{background:var(--card);border:1px solid var(--line);border-left:4px solid var(--dim);
border-radius:4px;padding:12px 14px;margin:10px 0}
.p.error{border-left-color:var(--fail)}.p.warning{border-left-color:var(--warn)}.p.info{border-left-color:var(--info)}
.p h3{font-size:16px;margin:0;font-weight:600;overflow-wrap:anywhere}
.tag{font:600 11px/1 ui-sans-serif,system-ui,sans-serif;letter-spacing:.08em;text-transform:uppercase;margin-right:8px}
.error .tag{color:var(--fail)}.warning .tag{color:var(--warn)}.info .tag{color:var(--info)}
.where{color:var(--dim);font:13px/1.4 ui-monospace,SFMono-Regular,Menlo,monospace;margin-top:4px;overflow-wrap:anywhere}
.p p{margin:8px 0 0}code{font:.9em ui-monospace,SFMono-Regular,Menlo,monospace;background:var(--code);
padding:1px 4px;border-radius:3px;overflow-wrap:anywhere}
pre{margin:8px 0 0;padding:10px;background:var(--code);border-radius:4px;overflow:auto;
font:13px/1.45 ui-monospace,SFMono-Regular,Menlo,monospace}
pre.diff{padding:0;overflow:auto}.diff span{display:block;padding:0 10px;white-space:pre}
.diff .add{background:color-mix(in srgb,var(--pass) 18%,transparent)}.diff .del{background:color-mix(in srgb,var(--fail) 18%,transparent)}
.diff .hunk{color:var(--dim)}
summary{cursor:pointer;color:var(--dim);font:13px/1.4 ui-sans-serif,system-ui,sans-serif;margin-top:8px}
footer{margin-top:48px;color:var(--dim);font:13px/1.5 ui-sans-serif,system-ui,sans-serif}
a:focus-visible,summary:focus-visible{outline:3px solid var(--info);outline-offset:2px}
.sr{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap}
@media print{body{background:#fff}.p{break-inside:avoid}}
"#;

fn problem_html(p: &Problem) -> String {
    let where_ = format_location(p.location.as_ref());
    let mut parts = vec![
        format!(
            "<h3><span class=\"tag\">{}</span>{}</h3>",
            severity_word(p.severity),
            inline(&p.message)
        ),
        format!(
            "<div class=\"where\">{}{}</div>",
            if where_.is_empty() {
                String::new()
            } else {
                format!("{} · ", esc(&where_))
            },
            esc(&p.rule)
        ),
    ];
    if let Some(detail) = p.detail.as_deref().filter(|d| !d.is_empty()) {
        parts.push(format!("<p>{}</p>", inline(detail)));
    }
    if let Some(fix) = p.fix.as_deref().filter(|f| !f.is_empty()) {
        parts.push(format!("<p><strong>Fix:</strong> {}</p>", inline(fix)));
    }
    if let Some(evidence) = p.evidence.as_deref().filter(|e| !e.is_empty()) {
        parts.push(format!(
            "<details><summary>Evidence</summary><pre>{}</pre></details>",
            esc(evidence)
        ));
    }
    format!(
        "<article class=\"p {}\">{}</article>",
        severity_class(p.severity),
        parts.concat()
    )
}

/// A change `overfull fix` proposes, as shown in the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedFix {
    pub rule: String,
    pub file: String,
    pub line: u32,
    /// A unified diff.
    pub diff: String,
}

#[derive(Debug, Clone, Default)]
pub struct HtmlOptions {
    /// Changes to show in a "Proposed fixes" section. Nothing has been written.
    pub fixes: Vec<ProposedFix>,
}

/// One diff line: the `+` or `-` stays in the text, so the change is not shown by colour
/// alone.
fn diff_line(line: &str) -> String {
    let kind = if line.starts_with('+') {
        "add"
    } else if line.starts_with('-') {
        "del"
    } else if line.starts_with("@@") {
        "hunk"
    } else {
        ""
    };
    let text = esc(line);
    format!(
        "<span{}>{}</span>",
        if kind.is_empty() {
            String::new()
        } else {
            format!(" class=\"{kind}\"")
        },
        if text.is_empty() { " " } else { &text }
    )
}

fn fixes_html(fixes: &[ProposedFix]) -> String {
    let items: String = fixes
        .iter()
        .map(|f| {
            let all: Vec<&str> = f.diff.split('\n').collect();
            let body: String = all
                .iter()
                .enumerate()
                .filter(|(i, l)| !(l.is_empty() && *i == all.len() - 1))
                .map(|(_, l)| diff_line(l))
                .collect();
            format!(
                "<article class=\"p info\"><h3>{}:{}</h3><div class=\"where\">{}</div><pre class=\"diff\">{body}</pre></article>",
                esc(&f.file),
                f.line,
                esc(&f.rule)
            )
        })
        .collect();
    format!(
        "<h2>Proposed fixes</h2><p class=\"meta\">Nothing has been written. <code>overfull fix --apply</code> writes these changes.</p>{items}"
    )
}

fn check_name(check: overfull_model::CheckId) -> String {
    serde_json::to_value(check)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// A self-contained HTML page of the report.
pub fn format_html(report: &Report, opts: &HtmlOptions) -> String {
    let target = report.target.as_deref().unwrap_or("LaTeX project");
    let rows: String = report
        .checks
        .iter()
        .map(|c| {
            let name = esc(&check_name(c.check));
            let head = if c.problems.is_empty() {
                name
            } else {
                format!("<a href=\"#check-{name}\">{name}</a>")
            };
            format!(
                "<tr><th scope=\"row\">{}</th><td class=\"st s-{}\">{}</td><td>{}</td></tr>",
                head,
                match c.status {
                    CheckStatus::Pass => "pass",
                    CheckStatus::Warn => "warn",
                    CheckStatus::Fail => "fail",
                    CheckStatus::Skipped => "skipped",
                },
                check_word(c.status),
                inline(&check_line(c))
            )
        })
        .collect();
    let sections: String = report
        .checks
        .iter()
        .filter(|c| !c.problems.is_empty())
        .map(|c| {
            let name = esc(&check_name(c.check));
            format!(
                "<section aria-labelledby=\"check-{name}\"><h2 id=\"check-{name}\">{name}</h2>{}</section>",
                sort_problems(&c.problems)
                    .into_iter()
                    .map(problem_html)
                    .collect::<String>()
            )
        })
        .collect();
    let fixes = if opts.fixes.is_empty() {
        String::new()
    } else {
        fixes_html(&opts.fixes)
    };
    let why = not_checked_line(report);
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>Overfull report: {}</title>\n<style>{CSS}</style></head>\n<body><main>\n<header><h1>{}</h1><div class=\"stamp s-{}\">{}</div></header>\n{}\n<p class=\"tally\">{}</p>\n<table><caption class=\"sr\">Results by check</caption><thead><tr><th scope=\"col\">Check</th><th scope=\"col\">Result</th><th scope=\"col\">Summary</th></tr></thead><tbody>{rows}</tbody></table>\n{sections}\n{fixes}\n<footer>Overfull {} · <code>overfull explain &lt;rule&gt;</code> explains a rule.</footer>\n</main></body></html>\n",
        esc(target),
        esc(target),
        status_class(report.status),
        status_word(report.status),
        why.map_or(String::new(), |w| format!(
            "<p class=\"meta\">{}</p>",
            inline(&w)
        )),
        esc(&tally_line(&tally(report))),
        esc(&report.version),
    )
}
