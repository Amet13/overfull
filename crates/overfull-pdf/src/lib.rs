//! PDF facts and the checks that read only them, ported from `packages/core/src/pdf`.
//!
//! This slice holds the fact types, the `pdffonts` parser, the unresolved reference and
//! citation check (`pdf_output_problems`), the rule registry, the veraPDF report parser and the accessibility check.
//! `extract_pdf_facts` reads the facts from a PDF file (`pdf_oxide`).

#![allow(clippy::missing_panics_doc, clippy::too_many_lines)]

mod accessibility;
#[cfg(feature = "extract")]
mod extract;
mod fonts;
mod images;
mod js;
mod output;
mod rules;
mod small_text;
mod type3;
mod types;
mod verapdf;

pub use accessibility::{
    AccessibilityOptions, CheckLevel, FIGURE_ALT_FIX, VeraPdfInput, VeraPdfNotRun,
    accessibility_check, is_missing_alt, vera_pdf_rule_id,
};
#[cfg(feature = "extract")]
pub use extract::{ExtractError, extract_pdf_facts};
pub use fonts::parse_pdffonts;
pub use images::{
    FigureSeverity, ImageOptions, image_rules, low_resolution_image_problems,
    measured_pdf_problems, parse_pdfimages,
};
pub use output::pdf_output_problems;
pub use rules::{VeraPdfClauseInfo, pdf_rules, vera_pdf_clause_info, vera_pdf_clauses};
pub use small_text::{small_text_problems, small_text_rules};
pub use type3::{type3_font_problems, type3_rules};
pub use types::{
    JsNumber, PdfFacts, PdfFigure, PdfFont, PdfImage, PdfInfo, PdfPage, PdfTextItem, PdfXmp,
    SmallTextItem, TextBox, VeraPdfFailure, VeraPdfResult,
};
pub use verapdf::{context_page, parse_vera_pdf_report};
