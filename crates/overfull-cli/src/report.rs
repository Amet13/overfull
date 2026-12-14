//! `report.ts`: one report renderer for `overfull check` and the GitHub Action, so the two pick
//! formats, the SARIF fallback file and annotation options the same way.

use crate::check::sarif_fallback_file;
use crate::explain::find_rule;
use crate::gcc::format_gcc;
use crate::tools::Env;
use overfull_model::{Report, RuleInfo};
use overfull_report::{
    AnnotationOptions, HtmlOptions, MarkdownOptions, ProposedFix, SarifOptions, format_html,
    format_json, format_markdown, format_sarif, github_annotations,
};

/// Machine formats `check` can print or write (`--json`, `--write sarif=...`).
pub const REPORT_FORMATS: [&str; 6] = ["json", "markdown", "annotations", "sarif", "html", "gcc"];

/// What `render_report` needs besides the report.
#[derive(Default, Debug)]
pub struct RenderOptions {
    /// Project root, for the SARIF fallback file.
    pub cwd: String,
    pub env: Env,
    /// `--config`, for the SARIF fallback file.
    pub config_path: Option<String>,
    /// `--main`, for the SARIF fallback file.
    pub main: Option<String>,
    /// Path of the project in the repository, for SARIF and annotation file paths.
    pub root: Option<String>,
    /// At most this many annotations (GitHub shows 50 per step).
    pub annotation_limit: Option<usize>,
    /// Where every item can be read, for Markdown that lists only part of them.
    pub full_report: Option<String>,
    /// Changes to show in the HTML report (`fix --html`, `check --with-fixes`).
    pub fixes: Vec<ProposedFix>,
}

fn rule_info(id: &str) -> Option<RuleInfo> {
    serde_json::from_value(serde_json::Value::Object(find_rule(id)?)).ok()
}

/// The report in one machine format, as the text to print or write.
#[must_use]
pub fn render_report(report: &Report, format: &str, opts: &RenderOptions) -> String {
    match format {
        "json" => format_json(report),
        "markdown" => format_markdown(
            report,
            &MarkdownOptions {
                full_report: opts.full_report.clone(),
                ..MarkdownOptions::default()
            },
        ),
        "html" => format_html(
            report,
            &HtmlOptions {
                fixes: opts.fixes.clone(),
            },
        ),
        "gcc" => format_gcc(report),
        "sarif" => {
            // GitHub shows only results with a location: problems without a file point at main.
            let fallback_file = sarif_fallback_file(
                &opts.cwd,
                &opts.env,
                opts.config_path.as_deref(),
                opts.main.as_deref(),
            );
            format_sarif(
                report,
                &SarifOptions {
                    root: opts.root.clone(),
                    fallback_file,
                },
                &rule_info,
            )
        }
        _ => {
            let lines = github_annotations(
                report,
                &AnnotationOptions {
                    root: opts.root.clone(),
                    limit: opts.annotation_limit,
                },
            );
            if lines.is_empty() {
                String::new()
            } else {
                format!("{}\n", lines.join("\n"))
            }
        }
    }
}
