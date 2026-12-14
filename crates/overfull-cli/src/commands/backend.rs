//! What the project commands need from the config and check layers, which are ported
//! separately. The binary plugs the real ones in when they land; until then there is none and the
//! commands answer after their argument checks that they are not available yet.

use crate::check::{CheckOptions, run_check};
use crate::config::ProjectLocation;
use crate::io::{CliError, Io};
use crate::report::{RenderOptions, render_report};
use overfull_fix::Patch;
use overfull_model::Problem;
use overfull_report::ProposedFix;

/// `noteProject`: says which config file is used when it is above the working folder.
pub fn note_project(io: &Io, location: &ProjectLocation) {
    if let Some(above) = &location.above {
        io.err(&format!("Using {above}.\n"));
    }
}

/// What `fix` asks the check layer for.
#[derive(Debug, Clone, Default)]
pub struct BuildCheck {
    pub root: String,
    pub config: Option<String>,
    pub main: Option<String>,
    pub log: Option<String>,
}

/// Renders the report as an HTML page with the proposed fixes.
pub type HtmlReport = Box<dyn Fn(&[Patch]) -> String>;

/// The result of the offline build check.
#[allow(missing_debug_implementations)]
pub struct BuildCheckRun {
    pub problems: Vec<Problem>,
    /// The report as an HTML page with the proposed fixes.
    pub html: HtmlReport,
}

pub trait Backend {
    /// Runs the build check of the project (`runCheck` with `checks: ['build']`, offline).
    fn build_check(&self, io: &Io, req: &BuildCheck) -> Result<BuildCheckRun, CliError>;
}

/// The message of a command whose project layer is not ported yet.
pub const UNAVAILABLE: &str =
    "not available in the Rust binary yet; use the Node.js build of overfull.";

/// The real check pipeline behind `fix`: `runCheck` with `checks: ['build']`, offline, no veraPDF.
#[derive(Debug, Clone, Copy)]
pub struct CheckBackend;

impl Backend for CheckBackend {
    fn build_check(&self, io: &Io, req: &BuildCheck) -> Result<BuildCheckRun, CliError> {
        let opts = CheckOptions {
            cwd: req.root.clone(),
            env: io.env.clone(),
            checks: Some(vec!["build".to_string()]),
            offline: true,
            no_verapdf: true,
            config: req.config.clone(),
            main: req.main.clone(),
            log: req.log.clone(),
            ..CheckOptions::default()
        };
        let report = run_check(&opts)?;
        let problems = report
            .checks
            .iter()
            .flat_map(|c| c.problems.iter().cloned())
            .collect();
        let (cwd, env, config, main) = (
            req.root.clone(),
            io.env.clone(),
            req.config.clone(),
            req.main.clone(),
        );
        Ok(BuildCheckRun {
            problems,
            html: Box::new(move |patches: &[Patch]| {
                render_report(
                    &report,
                    "html",
                    &RenderOptions {
                        cwd: cwd.clone(),
                        env: env.clone(),
                        config_path: config.clone(),
                        main: main.clone(),
                        fixes: Some(
                            patches
                                .iter()
                                .map(|q| ProposedFix {
                                    rule: q.rule.clone(),
                                    file: q.file.clone(),
                                    line: q.line,
                                    diff: q.diff.clone(),
                                })
                                .collect(),
                        ),
                        ..RenderOptions::default()
                    },
                )
                .unwrap_or_default()
            }),
        })
    }
}
