//! `gcc.ts`: the report as GCC-style diagnostics, and the VS Code task that reads them.

use overfull_model::{Problem, Report, Severity};
use overfull_report::shared::{one_line, sorted_problems};
use serde_json::json;

fn gcc_line(p: &Problem) -> String {
    let severity = match p.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
    };
    let loc = p.location.as_ref();
    let page = match loc {
        Some(l)
            if l.page.is_some_and(|n| n != 0) && l.file.as_deref().is_none_or(str::is_empty) =>
        {
            format!("page {}: ", l.page.unwrap_or_default())
        }
        _ => String::new(),
    };
    let message = format!("{page}{} [{}]", one_line(&p.message), p.rule);
    // A problem in no file is still printed, with the program name in place of a file.
    match loc
        .and_then(|l| l.file.as_deref())
        .filter(|f| !f.is_empty())
    {
        None => format!("overfull: {severity}: {message}"),
        Some(file) => format!(
            "{}:{}:1: {severity}: {message}",
            one_line(file),
            loc.and_then(|l| l.line).unwrap_or(1)
        ),
    }
}

/// The report as GCC-style diagnostics, one per line, errors first:
/// `file:line:col: error|warning|note: message [rule]`.
#[must_use]
pub fn format_gcc(report: &Report) -> String {
    let lines: Vec<String> = sorted_problems(report).into_iter().map(gcc_line).collect();
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

/// The VS Code task `overfull init --here --vscode` writes: check, problems in the editor.
#[must_use]
pub fn vscode_tasks() -> String {
    let workspace = "${workspaceFolder}";
    let tasks = json!({
        "version": "2.0.0",
        "tasks": [{
            "label": "overfull check",
            "type": "shell",
            "command": "overfull",
            "args": ["check", "--gcc"],
            "options": { "cwd": workspace },
            "group": "test",
            "presentation": { "reveal": "silent", "clear": true },
            "problemMatcher": {
                "owner": "overfull",
                "source": "overfull",
                "fileLocation": ["relative", workspace],
                "pattern": {
                    "regexp": "^(.+?):(\\d+):(\\d+): (error|warning|note): (.*) \\[([a-z0-9-]+)\\]$",
                    "file": 1,
                    "line": 2,
                    "column": 3,
                    "severity": 4,
                    "message": 5,
                    "code": 6
                }
            }
        }]
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&tasks).expect("a JSON value")
    )
}
