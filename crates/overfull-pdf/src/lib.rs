//! PDF facts and the checks that read only them, ported from `packages/core/src/pdf`.
//!
//! This slice holds the fact types, the `pdffonts` parser, the unresolved reference and
//! citation check (`pdf_output_problems`), the rule registry and the veraPDF report parser.
//! Extraction from the PDF itself and the accessibility check follow.

#![allow(clippy::missing_panics_doc)]

mod fonts;
mod js;
mod output;
mod rules;
mod types;
mod verapdf;

pub use fonts::parse_pdffonts;
pub use output::pdf_output_problems;
pub use rules::{VeraPdfClauseInfo, pdf_rules, vera_pdf_clause_info, vera_pdf_clauses};
pub use types::{
    JsNumber, PdfFacts, PdfFigure, PdfFont, PdfInfo, PdfPage, PdfTextItem, PdfXmp, TextBox,
    VeraPdfFailure, VeraPdfResult,
};
pub use verapdf::{context_page, parse_vera_pdf_report};
