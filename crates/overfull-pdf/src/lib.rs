//! PDF facts and the checks that read only them, ported from `packages/core/src/pdf`.
//!
//! This slice holds the fact types, the `pdffonts` parser, the unresolved reference and
//! citation check (`pdf_output_problems`) and the rule registry. Extraction from the PDF
//! itself and the accessibility check follow.

#![allow(clippy::missing_panics_doc)]

mod fonts;
mod js;
mod output;
mod rules;
mod types;

pub use fonts::parse_pdffonts;
pub use output::pdf_output_problems;
pub use rules::{VeraPdfClauseInfo, pdf_rules, vera_pdf_clause_info, vera_pdf_clauses};
pub use types::{PdfFacts, PdfFigure, PdfFont, PdfInfo, PdfPage, PdfTextItem, PdfXmp, TextBox};
