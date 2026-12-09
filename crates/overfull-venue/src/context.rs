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
}
