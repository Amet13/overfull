//! What a venue check can read, a part of `VenueContext` in `venue/types.ts`.

use crate::tex::TexFile;
use overfull_pdf::PdfFacts;
use serde::Deserialize;

/// A proofback round file the caller read (`VenueContext.reviewRounds`).
#[derive(Debug, Clone, Deserialize)]
pub struct ReviewRound {
    pub path: String,
    pub text: String,
}

/// The `.bbl` named like the main file.
#[derive(Debug, Clone, Copy)]
pub struct Bbl<'a> {
    pub path: &'a str,
    pub text: &'a str,
}

/// The inputs of the page and margin checks: facts of the built PDF and the `.aux` content.
#[derive(Debug, Clone, Copy, Default)]
pub struct VenueContext<'a> {
    pub facts: Option<&'a PdfFacts>,
    /// Concatenated `.aux` content (main aux plus included chapter aux files).
    pub aux: Option<&'a str>,
    /// The project's TeX sources.
    pub tex_files: Option<&'a [TexFile]>,
    /// Project-relative file list.
    pub files: Option<&'a [String]>,
    /// Text of the proofback round files.
    pub review_rounds: Option<&'a [ReviewRound]>,
    /// The main file, project-relative.
    pub main: Option<&'a str>,
    /// Build log text, used to detect the engine.
    pub log: Option<&'a str>,
    pub bbl: Option<Bbl<'a>>,
    /// Owners of the project's git remotes.
    pub repo_owners: Option<&'a [String]>,
    /// `user.name` values from the project's git config.
    pub git_user_names: Option<&'a [String]>,
    /// Bytes of the figure files (PNG, JPEG, PDF) in the project.
    pub images: Option<&'a [ImageFile]>,
}

/// A figure file the caller read (`VenueContext.images`).
#[derive(Debug, Clone)]
pub struct ImageFile {
    pub path: String,
    pub bytes: Vec<u8>,
}
