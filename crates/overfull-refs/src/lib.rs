//! Reference checking, ported from `packages/core/src/refs`
//! (docs/design/rust-rewrite.md, phase 4). This slice holds the text normalization and
//! similarity used to compare bib entries with index records (`normalize.ts`); entry
//! kinds, matching, the index clients and the verdicts follow.

#![allow(clippy::missing_panics_doc, clippy::doc_markdown)]

pub mod normalize;

pub use normalize::{
    ascii_normalize_title, code_point_text, decode_numeric_entities, fold_name, fold_text,
    names_match, normalize_title, strip_cdata, strip_markup, strip_tags, title_similarity,
};
