//! `report.rs`: the renderer picks formats and the exit code like `report.ts` and `check.ts`.

use overfull_cli::report::{RenderOptions, exit_code_for, render_report};
use overfull_model::{Report, ReportStatus};
use serde_json::json;

fn report(status: &str, severity: &str) -> Report {
    serde_json::from_value(json!({
        "tool": "overfull",
        "version": "0.0.0",
        "status": status,
        "checks": [{
            "check": "build",
            "status": status,
            "problems": [{
                "rule": "undefined-citation", "check": "build",
                "severity": severity,
                "message": "Citation `x` undefined",
                "location": { "file": "main.tex", "line": 3 }
            }]
        }]
    }))
    .unwrap()
}

#[test]
fn exit_codes() {
    let fail = report("fail", "error");
    let warn = report("warn", "warning");
    let pass = report("pass", "info");
    assert_eq!(exit_code_for(&fail, "error"), 1);
    assert_eq!(exit_code_for(&fail, "never"), 0);
    assert_eq!(exit_code_for(&warn, "error"), 0);
    assert_eq!(exit_code_for(&warn, "warning"), 1);
    assert_eq!(exit_code_for(&pass, "warning"), 0);
    for status in [ReportStatus::Skipped, ReportStatus::Incomplete] {
        let r = Report {
            status,
            ..pass.clone()
        };
        assert_eq!(exit_code_for(&r, "error"), 1);
    }
}

#[test]
fn formats() {
    let r = report("fail", "error");
    let o = RenderOptions {
        cwd: ".".into(),
        ..RenderOptions::default()
    };
    assert!(render_report(&r, "nope", &o).is_none());
    assert!(render_report(&r, "json", &o).unwrap().starts_with('{'));
    let ann = render_report(&r, "annotations", &o).unwrap();
    assert!(ann.starts_with("::error ") && ann.ends_with('\n'));
    assert!(render_report(&r, "gcc", &o).unwrap().contains("main.tex:3"));
    assert!(render_report(&r, "sarif", &o).unwrap().contains("2.1.0"));
    assert!(render_report(&r, "markdown", &o).is_some());
    assert!(render_report(&r, "html", &o).unwrap().contains("<html"));
    let clean = report("pass", "info");
    let none = Report {
        checks: vec![],
        ..clean
    };
    assert_eq!(render_report(&none, "annotations", &o).unwrap(), "");
}
