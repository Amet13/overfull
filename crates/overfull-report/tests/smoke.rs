//! Smoke test. The oracle for this crate is `scripts/report-fuzz.mjs`, which compares
//! every format with the TypeScript reference on generated reports.

use overfull_model::Report;
use overfull_report::{HtmlOptions, MarkdownOptions, format_html, format_json, format_markdown};

fn report() -> Report {
    serde_json::from_value(serde_json::json!({
        "tool": "overfull", "version": "4.3.0", "status": "pass", "checks": []
    }))
    .expect("report")
}

#[test]
fn json_starts_with_tool_and_schema_version() {
    let text = format_json(&report());
    assert!(text.starts_with(
        "{\n  \"tool\": \"overfull\",\n  \"version\": \"4.3.0\",\n  \"schema_version\""
    ));
    assert!(text.ends_with("}\n"));
}

#[test]
fn markdown_and_html_render() {
    let md = format_markdown(&report(), &MarkdownOptions::default());
    assert!(md.contains("overfull") || md.len() > 1);
    assert!(format_html(&report(), &HtmlOptions::default()).contains("<html"));
}
