//! The browser entry of Overfull: the checks that need no file system and no network
//! (the build and output checks of a log) and the report formats, behind a small
//! string-in, string-out API that `wasm-bindgen` exposes to the site.
//!
//! The plain Rust functions (`check_log`, `render`) are what the tests call; the
//! `wasm` module only wraps them for JavaScript.

use overfull_log::{AnalyzeLogOptions, analyze_log};
use overfull_model::{Report, report_status};
use overfull_report::{
    HtmlOptions, HumanOptions, MarkdownOptions, format_html, format_human, format_json,
    format_markdown,
};

/// The version of the tool, as `overfull --version` prints it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Checks one build log and returns the report as JSON (the `--json` shape).
/// `target` names the checked file in the report.
pub fn check_log(text: &str, target: &str) -> String {
    let analysis = analyze_log(
        text,
        &AnalyzeLogOptions {
            root: None,
            overfull_threshold_pt: None,
        },
    );
    let checks = vec![analysis.build, analysis.output];
    let report = Report {
        tool: "overfull".to_string(),
        version: VERSION.to_string(),
        target: Some(target.to_string()),
        assumed: None,
        status: report_status(&checks),
        checks,
    };
    format_json(&report)
}

/// Renders a JSON report (from `check_log` or `overfull check --json`) as
/// `json`, `markdown`, `html` or `human`.
pub fn render(report_json: &str, format: &str) -> Result<String, String> {
    let report: Report =
        serde_json::from_str(report_json).map_err(|e| format!("not an Overfull report: {e}"))?;
    match format {
        "json" => Ok(format_json(&report)),
        "markdown" => Ok(format_markdown(&report, &MarkdownOptions::default())),
        "html" => Ok(format_html(&report, &HtmlOptions::default())),
        "human" => Ok(format_human(
            &report,
            HumanOptions {
                color: false,
                verbose: true,
            },
        )),
        other => Err(format!(
            "unknown format \"{other}\"; use json, markdown, html or human"
        )),
    }
}

mod wasm {
    use wasm_bindgen::prelude::*;

    /// The version of the tool.
    #[wasm_bindgen]
    pub fn version() -> String {
        super::VERSION.to_string()
    }

    /// Checks a build log; returns the JSON report.
    #[wasm_bindgen(js_name = checkLog)]
    pub fn check_log(text: &str, target: &str) -> String {
        super::check_log(text, target)
    }

    /// Renders a JSON report as `json`, `markdown`, `html` or `human`; throws on a bad input.
    #[wasm_bindgen]
    pub fn render(report_json: &str, format: &str) -> Result<String, JsError> {
        super::render(report_json, format).map_err(|e| JsError::new(&e))
    }
}
