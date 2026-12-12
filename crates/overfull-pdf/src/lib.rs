//! PDF facts and the checks that read only them, ported from `packages/core/src/pdf`.
//!
//! This slice holds the fact types, the `pdffonts` parser, the unresolved reference and
//! citation check (`pdf_output_problems`), the rule registry, the veraPDF report parser and the accessibility check.
//! `extract_pdf_facts` reads the facts from a PDF file (`pdf_oxide`).

#![allow(clippy::missing_panics_doc, clippy::too_many_lines)]

mod accessibility;
mod extract;
mod fonts;
mod js;
mod output;
mod rules;
mod types;
mod verapdf;

pub use accessibility::{
    AccessibilityOptions, CheckLevel, FIGURE_ALT_FIX, VeraPdfInput, VeraPdfNotRun,
    accessibility_check, is_missing_alt, vera_pdf_rule_id,
};
pub use extract::{ExtractError, extract_pdf_facts};
pub use fonts::parse_pdffonts;
pub use output::pdf_output_problems;
pub use rules::{VeraPdfClauseInfo, pdf_rules, vera_pdf_clause_info, vera_pdf_clauses};
pub use types::{
    JsNumber, PdfFacts, PdfFigure, PdfFont, PdfInfo, PdfPage, PdfTextItem, PdfXmp, SmallText,
    TextBox, VeraPdfFailure, VeraPdfResult,
};
pub use verapdf::{context_page, parse_vera_pdf_report};
