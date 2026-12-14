//! What the project commands need from the config and check layers, which are ported
//! separately. The binary plugs the real ones in when they land; until then there is none and the
//! commands answer after their argument checks that they are not available yet.

use crate::config::ProjectLocation;
use crate::io::{CliError, Io};
use overfull_fix::Patch;
use overfull_model::Problem;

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
