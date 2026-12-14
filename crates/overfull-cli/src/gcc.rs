//! `gcc.ts`: the report as GCC-style diagnostics and the VS Code task `init --vscode` writes.

use crate::text::one_line;
use overfull_model::{Problem, Report, Severity};
use overfull_report::shared::sorted_problems;

fn gcc_line(p: &Problem) -> String {
    let severity = match p.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
    };
    let loc = p.location.as_ref();
    let file = loc
        .and_then(|l| l.file.as_deref())
        .filter(|f| !f.is_empty());
    // `p.location?.page && !p.location.file`: a page of 0 is falsy.
    let page = match (loc.and_then(|l| l.page).filter(|n| *n != 0), file) {
        (Some(n), None) => format!("page {n}: "),
        _ => String::new(),
    };
    let message = format!("{page}{} [{}]", one_line(&p.message), p.rule);
    match file {
        None => format!("overfull: {severity}: {message}"),
        Some(f) => format!(
            "{}:{}:1: {severity}: {message}",
            one_line(f),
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
pub const VSCODE_TASKS: &str = r#"{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "overfull check",
      "type": "shell",
      "command": "overfull",
      "args": [
        "check",
        "--gcc"
      ],
      "options": {
        "cwd": "${workspaceFolder}"
      },
      "group": "test",
      "presentation": {
        "reveal": "silent",
        "clear": true
      },
      "problemMatcher": {
        "owner": "overfull",
        "source": "overfull",
        "fileLocation": [
          "relative",
          "${workspaceFolder}"
        ],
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
    }
  ]
}
"#;
