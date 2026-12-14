//! What the project commands need from the config and check layers, which are ported
//! separately. The binary plugs the real ones in when they land; until then there is none and the
//! commands answer after their argument checks that they are not available yet.

use crate::guard::project::find_config_file;
use crate::io::{CliError, Io};
use crate::jspath::{dirname, is_absolute, relative, resolve};
use overfull_fix::Patch;
use overfull_model::Problem;

/// Where a command works (`locateProject`): the project folder and how to read typed paths.
#[derive(Debug, Clone)]
pub struct Location {
    pub root: String,
    /// The config file when it was found above `cwd`, relative to `cwd`.
    pub above: Option<String>,
    cwd: String,
}

impl Location {
    /// The project for a command run in `cwd`: overfull.yml in `cwd` or the nearest folder above
    /// (up to the git root). With an explicit `--config`, `cwd` stays the root.
    #[must_use]
    pub fn locate(cwd: &str, explicit: Option<&str>) -> Location {
        let same = Location {
            root: cwd.to_string(),
            above: None,
            cwd: cwd.to_string(),
        };
        if explicit.is_some() {
            return same;
        }
        let Some(file) = find_config_file(cwd) else {
            return same;
        };
        if resolve(cwd, &dirname(&file)) == resolve(cwd, cwd) {
            return same;
        }
        Location {
            root: dirname(&file),
            above: Some(relative(&resolve(cwd, cwd), &file)),
            cwd: cwd.to_string(),
        }
    }

    /// A path typed relative to `cwd`, made relative to `root`. Absolute paths stay as they are.
    #[must_use]
    pub fn rebase(&self, path: &str) -> String {
        if self.above.is_none() || is_absolute(path) {
            return path.to_string();
        }
        let r = relative(&self.root, &resolve(&self.cwd, path));
        if r.is_empty() { ".".to_string() } else { r }
    }

    /// `noteProject`: says which config file is used when it is above the working folder.
    pub fn note(&self, io: &Io) {
        if let Some(above) = &self.above {
            io.err(&format!("Using {above}.\n"));
        }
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
