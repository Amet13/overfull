//! The terminal report (ported from `report/human.ts`): header, one line per check, sorted
//! problems, tally. No emoji.

use crate::shared::{
    check_line, format_location, neutralize_workflow_commands, not_checked_line, one_line,
    safe_lines, sorted_problems, tally, tally_line,
};
use crate::text::utf16_len;
use overfull_model::{CheckStatus, Problem, Report, ReportStatus, Severity};

#[derive(Debug, Clone, Copy, Default)]
pub struct HumanOptions {
    pub color: bool,
    pub verbose: bool,
}

#[derive(Clone, Copy)]
struct Paint {
    color: bool,
}

impl Paint {
    fn wrap(self, open: u8, close: u8, s: &str) -> String {
        if self.color {
            format!("\u{1b}[{open}m{s}\u{1b}[{close}m")
        } else {
            s.to_string()
        }
    }
    fn red(self, s: &str) -> String {
        self.wrap(31, 39, s)
    }
    fn yellow(self, s: &str) -> String {
        self.wrap(33, 39, s)
    }
    fn green(self, s: &str) -> String {
        self.wrap(32, 39, s)
    }
    fn cyan(self, s: &str) -> String {
        self.wrap(36, 39, s)
    }
    fn dim(self, s: &str) -> String {
        self.wrap(2, 22, s)
    }
    fn bold(self, s: &str) -> String {
        self.wrap(1, 22, s)
    }
}

const fn status_glyph(status: CheckStatus) -> &'static str {
    match status {
        CheckStatus::Pass => "✓",
        CheckStatus::Warn => "!",
        CheckStatus::Fail => "✕",
        CheckStatus::Skipped => "–",
    }
}

const fn severity_glyph(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "✕",
        Severity::Warning => "!",
        Severity::Info => "i",
    }
}

fn pad(s: &str, width: usize) -> String {
    let len = utf16_len(s);
    if len >= width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(width - len))
    }
}

fn check_name(check: overfull_model::CheckId) -> String {
    serde_json::to_value(check)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn paint_status(c: Paint, status: ReportStatus, s: &str) -> String {
    match status {
        ReportStatus::Pass => c.green(s),
        ReportStatus::Warn | ReportStatus::Incomplete => c.yellow(s),
        ReportStatus::Fail => c.red(s),
        ReportStatus::Skipped => c.dim(s),
    }
}

fn paint_severity(c: Paint, severity: Severity, s: &str) -> String {
    match severity {
        Severity::Error => c.red(s),
        Severity::Warning => c.yellow(s),
        Severity::Info => c.cyan(s),
    }
}

/// Terminal report: header, one line per check, sorted problems, tally. No emoji.
pub fn format_human(report: &Report, opts: HumanOptions) -> String {
    let c = Paint { color: opts.color };
    let mut lines: Vec<String> = Vec::new();
    let status_word = match report.status {
        ReportStatus::Pass => "PASS",
        ReportStatus::Warn => "WARN",
        ReportStatus::Fail => "FAIL",
        ReportStatus::Skipped => "NOTHING CHECKED",
        ReportStatus::Incomplete => "INCOMPLETE",
    };
    let target = report
        .target
        .as_deref()
        .filter(|t| !t.is_empty())
        .map_or(String::new(), |t| format!(" {}", one_line(t)));
    lines.push(format!(
        "{}  {}",
        c.bold(&format!("overfull{target}")),
        paint_status(c, report.status, &c.bold(status_word))
    ));
    let name_width = report
        .checks
        .iter()
        .map(|ch| check_name(ch.check).len())
        .max()
        .unwrap_or(0)
        .max(5)
        + 2;
    for ch in &report.checks {
        let glyph = paint_status(c, ch.status.into(), status_glyph(ch.status));
        let text = one_line(&check_line(ch));
        let shown = if ch.status == CheckStatus::Skipped {
            c.dim(&text)
        } else {
            text
        };
        lines.push(format!(
            "  {glyph} {}{shown}",
            pad(&check_name(ch.check), name_width)
        ));
    }
    let problems = sorted_problems(report);
    if !problems.is_empty() {
        lines.push(String::new());
        let loc_width = problems
            .iter()
            .map(|p| utf16_len(&one_line(&format_location(p.location.as_ref()))))
            .max()
            .unwrap_or(0)
            .min(28);
        for p in &problems {
            lines.extend(problem_lines(p, loc_width, opts.verbose, c));
        }
    }
    let omitted: Vec<String> = report
        .checks
        .iter()
        .flat_map(|ch| {
            ch.omitted.iter().flatten().map(move |o| {
                format!(
                    "  … {} more {} in {} (--rule {})",
                    o.count,
                    one_line(&o.rule),
                    check_name(ch.check),
                    one_line(&o.rule)
                )
            })
        })
        .collect();
    if !omitted.is_empty() {
        lines.push(String::new());
        for l in &omitted {
            lines.push(c.dim(l));
        }
    }
    lines.push(String::new());
    if let Some(why) = not_checked_line(report) {
        lines.push(why);
    }
    lines.push(tally_line(&tally(report)));
    if !opts.verbose
        && problems.iter().any(|p| {
            p.fix.as_deref().is_some_and(|f| !f.is_empty())
                || p.detail.as_deref().is_some_and(|d| !d.is_empty())
        })
    {
        lines.push(c.dim("Run with --verbose for fixes, or `overfull explain <rule>`."));
    }
    format!("{}\n", neutralize_workflow_commands(&lines.join("\n")))
}

fn problem_lines(p: &Problem, loc_width: usize, verbose: bool, c: Paint) -> Vec<String> {
    // Every field may carry text from the author's files: keep each on its own line.
    let loc = one_line(&format_location(p.location.as_ref()));
    let loc_col = if loc_width > 0 {
        format!("{}  ", pad(&loc, loc_width))
    } else {
        String::new()
    };
    let related = p
        .related
        .filter(|r| *r != 0)
        .map_or(String::new(), |r| c.dim(&format!(" (+{r} follow-on)")));
    let mut out = vec![format!(
        "  {} {loc_col}{}{related}  {}",
        paint_severity(c, p.severity, severity_glyph(p.severity)),
        one_line(&p.message),
        c.dim(&one_line(&p.rule))
    )];
    if verbose {
        let indent = " ".repeat(4 + if loc_width > 0 { loc_width + 2 } else { 0 });
        if let Some(detail) = p.detail.as_deref().filter(|d| !d.is_empty()) {
            out.push(format!("{indent}{} {}", c.dim("why:"), one_line(detail)));
        }
        if let Some(fix) = p.fix.as_deref().filter(|f| !f.is_empty()) {
            out.push(format!("{indent}{} {}", c.dim("fix:"), one_line(fix)));
        }
        if let Some(evidence) = p.evidence.as_deref().filter(|e| !e.is_empty()) {
            for e in safe_lines(evidence).into_iter().take(4) {
                out.push(format!("{indent}{}", c.dim(&format!("| {e}"))));
            }
        }
    }
    out
}
