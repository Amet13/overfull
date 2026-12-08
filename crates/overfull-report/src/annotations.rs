//! GitHub workflow-command annotations (ported from `report/annotations.ts`).

use crate::shared::sorted_problems;
use overfull_model::{Problem, Report, Severity};

/// Escapes a workflow-command message (GitHub: %, CR, LF).
pub fn escape_data(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Escapes a workflow-command property value (also `:` and `,`).
pub fn escape_property(s: &str) -> String {
    escape_data(s).replace(':', "%3A").replace(',', "%2C")
}

#[derive(Debug, Clone, Default)]
pub struct AnnotationOptions {
    /// Prefix for file paths (e.g. the working directory relative to the repo root).
    pub root: Option<String>,
    /// Maximum number of annotations (GitHub shows at most 10 errors per step).
    pub limit: Option<usize>,
}

fn join_path(root: Option<&str>, file: &str) -> String {
    match root {
        None | Some("" | "." | "./") => file.to_string(),
        Some(root) => format!("{}/{file}", root.trim_end_matches('/')),
    }
}

fn annotation(p: &Problem, opts: &AnnotationOptions) -> String {
    let command = match p.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "notice",
    };
    let mut props: Vec<String> = Vec::new();
    let loc = p.location.as_ref();
    let file = loc
        .and_then(|l| l.file.as_deref())
        .filter(|f| !f.is_empty());
    if let Some(file) = file {
        props.push(format!(
            "file={}",
            escape_property(&join_path(opts.root.as_deref(), file))
        ));
        if let Some(line) = loc.and_then(|l| l.line).filter(|l| *l != 0) {
            props.push(format!("line={line}"));
        }
    }
    props.push(format!(
        "title={}",
        escape_property(&format!("overfull {}", p.rule))
    ));
    let page = match (loc.and_then(|l| l.page).filter(|p| *p != 0), file) {
        (Some(page), None) => format!("Page {page}: "),
        _ => String::new(),
    };
    let message = match p.fix.as_deref().filter(|f| !f.is_empty()) {
        Some(fix) => format!("{page}{}\nFix: {fix}", p.message),
        None => format!("{page}{}", p.message),
    };
    format!("::{command} {}::{}", props.join(","), escape_data(&message))
}

/// GitHub workflow-command annotations, errors first.
pub fn github_annotations(report: &Report, opts: &AnnotationOptions) -> Vec<String> {
    let list: Vec<String> = sorted_problems(report)
        .into_iter()
        .map(|p| annotation(p, opts))
        .collect();
    match opts.limit.filter(|l| *l != 0) {
        Some(limit) => list.into_iter().take(limit).collect(),
        None => list,
    }
}
