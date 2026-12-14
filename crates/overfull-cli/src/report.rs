<<<<<<< HEAD
//! `report.ts`: one report renderer for `overfull check` and the GitHub Action, so the two pick
//! formats, the SARIF fallback file and annotation options the same way.

use crate::check::sarif_fallback_file;
use crate::explain::find_rule;
use crate::gcc::format_gcc;
use crate::tools::Env;
use overfull_model::{Report, RuleInfo};
=======
//! `report.ts` and the exit-code rule of `check.ts`: one renderer for every machine format of
//! `overfull check`, so the formats, the SARIF fallback file and the annotation options are
//! picked the same way as in the TypeScript CLI.

use std::collections::HashMap;
use std::path::Path;

use overfull_model::{Report, ReportStatus, RuleInfo};
>>>>>>> origin/main
use overfull_report::{
    AnnotationOptions, HtmlOptions, MarkdownOptions, ProposedFix, SarifOptions, format_html,
    format_json, format_markdown, format_sarif, github_annotations,
};
<<<<<<< HEAD

/// Machine formats `check` can print or write (`--json`, `--write sarif=...`).
pub const REPORT_FORMATS: [&str; 6] = ["json", "markdown", "annotations", "sarif", "html", "gcc"];

/// What `render_report` needs besides the report.
#[derive(Default, Debug)]
pub struct RenderOptions {
    /// Project root, for the SARIF fallback file.
    pub cwd: String,
    pub env: Env,
=======
use serde_json::Value;

use crate::config::load_config;
use crate::explain::find_rule;
use crate::gcc::format_gcc;

/// Machine formats `check` can print or write (`--json`, `--write sarif=…`).
pub const REPORT_FORMATS: [&str; 6] = ["json", "markdown", "annotations", "sarif", "html", "gcc"];

#[derive(Debug, Clone, Default)]
pub struct RenderOptions {
    /// Project root, for the SARIF fallback file.
    pub cwd: String,
    pub env: HashMap<String, String>,
>>>>>>> origin/main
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
<<<<<<< HEAD
    pub fixes: Vec<ProposedFix>,
}

fn rule_info(id: &str) -> Option<RuleInfo> {
    serde_json::from_value(serde_json::Value::Object(find_rule(id)?)).ok()
}

/// The report in one machine format, as the text to print or write.
#[must_use]
pub fn render_report(report: &Report, format: &str, opts: &RenderOptions) -> String {
    match format {
=======
    pub fixes: Option<Vec<ProposedFix>>,
}

/// The file SARIF results without a source file point at: the project's main file when it
/// exists (GitHub shows only results that have a location).
#[must_use]
pub fn sarif_fallback_file(
    cwd: &str,
    env: &HashMap<String, String>,
    config_path: Option<&str>,
    main: Option<&str>,
) -> Option<String> {
    let cfg = load_config(cwd, config_path, env, main).ok()?;
    Path::new(&cfg.root)
        .join(&cfg.main)
        .exists()
        .then_some(cfg.main)
}

fn rule_info(id: &str) -> Option<RuleInfo> {
    serde_json::from_value(Value::Object(find_rule(id)?)).ok()
}

/// The report in one machine format, as the text to print or write. `None` for an unknown
/// format name.
#[must_use]
pub fn render_report(report: &Report, format: &str, opts: &RenderOptions) -> Option<String> {
    Some(match format {
>>>>>>> origin/main
        "json" => format_json(report),
        "markdown" => format_markdown(
            report,
            &MarkdownOptions {
<<<<<<< HEAD
                full_report: opts.full_report.clone(),
=======
                full_report: opts.full_report.clone().filter(|f| !f.is_empty()),
>>>>>>> origin/main
                ..MarkdownOptions::default()
            },
        ),
        "html" => format_html(
            report,
            &HtmlOptions {
<<<<<<< HEAD
                fixes: opts.fixes.clone(),
=======
                fixes: opts.fixes.clone().unwrap_or_default(),
>>>>>>> origin/main
            },
        ),
        "gcc" => format_gcc(report),
        "sarif" => {
<<<<<<< HEAD
            // GitHub shows only results with a location: problems without a file point at main.
=======
>>>>>>> origin/main
            let fallback_file = sarif_fallback_file(
                &opts.cwd,
                &opts.env,
                opts.config_path.as_deref(),
                opts.main.as_deref(),
            );
            format_sarif(
                report,
                &SarifOptions {
<<<<<<< HEAD
                    root: opts.root.clone(),
=======
                    root: opts.root.clone().filter(|r| !r.is_empty()),
>>>>>>> origin/main
                    fallback_file,
                },
                &rule_info,
            )
        }
<<<<<<< HEAD
        _ => {
            let lines = github_annotations(
                report,
                &AnnotationOptions {
                    root: opts.root.clone(),
                    limit: opts.annotation_limit,
=======
        "annotations" => {
            let lines = github_annotations(
                report,
                &AnnotationOptions {
                    root: opts.root.clone().filter(|r| !r.is_empty()),
                    limit: opts.annotation_limit.filter(|l| *l != 0),
>>>>>>> origin/main
                },
            );
            if lines.is_empty() {
                String::new()
            } else {
                format!("{}\n", lines.join("\n"))
            }
        }
<<<<<<< HEAD
=======
        _ => return None,
    })
}

/// Exit code for a report: 1 when it fails the `--fail-on` threshold, or nothing or not the
/// document was checked.
#[must_use]
pub fn exit_code_for(report: &Report, fail_on: &str) -> i32 {
    if fail_on == "never" {
        return 0;
    }
    match report.status {
        ReportStatus::Fail | ReportStatus::Skipped | ReportStatus::Incomplete => 1,
        ReportStatus::Warn if fail_on == "warning" => 1,
        _ => 0,
>>>>>>> origin/main
    }
}
