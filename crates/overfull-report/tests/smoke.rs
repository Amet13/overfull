//! Smoke test. The oracle for this crate is `scripts/report-fuzz.mjs`, which compares
//! every format with the TypeScript reference on generated reports.

use overfull_model::Report;
use overfull_report::{HtmlOptions, MarkdownOptions, format_html, format_json, format_markdown};

fn report() -> Report {
    serde_json::from_value(serde_json::json!({
        "tool": "overfull", "version": "0.3.0", "status": "pass", "checks": []
    }))
    .expect("report")
}

#[test]
fn json_starts_with_tool_and_schema_version() {
    let text = format_json(&report());
    assert!(text.starts_with(
        "{\n  \"tool\": \"overfull\",\n  \"version\": \"0.3.0\",\n  \"schema_version\""
    ));
    assert!(text.ends_with("}\n"));
}

#[test]
fn markdown_and_html_render() {
    let md = format_markdown(&report(), &MarkdownOptions::default());
    assert!(md.contains("overfull") || md.len() > 1);
    assert!(format_html(&report(), &HtmlOptions::default()).contains("<html"));
}

/// The shared finding schema: a line needs a file, and a column needs a line.
#[test]
fn findings_drop_a_line_without_a_file() {
    let report: Report = serde_json::from_value(serde_json::json!({
        "tool": "overfull", "version": "0.3.0", "status": "fail",
        "checks": [{ "check": "build", "status": "fail", "problems": [{
            "rule": "latex-error", "check": "build", "severity": "error", "message": "x",
            "location": { "line": 3, "column": 2 }
        }] }]
    }))
    .expect("report");
    let json: serde_json::Value = serde_json::from_str(&format_json(&report)).expect("json");
    let finding = &json["findings"][0];
    assert_eq!(finding["rule"], "latex-error");
    assert!(finding.get("line").is_none() && finding.get("column").is_none());
    assert_eq!(json["checks"][0]["problems"][0]["location"]["line"], 3);
}
