//! Reference checking, ported from `packages/core/src/refs`
//! (docs/design/rust-rewrite.md, phase 4). This slice holds the text normalization and
//! similarity used to compare bib entries with index records (`normalize.ts`), the
//! identifier parsers and the entry kinds (`kind.ts`), the matcher (`match.ts`), the record readers of the index clients (`sources/csl.ts`, `openalex.ts`, `semanticscholar.ts`) and of arXiv, dblp, Europe PMC and the ACL Anthology (`clients.rs`); the verdicts follow.

#![allow(clippy::missing_panics_doc, clippy::doc_markdown)]

pub mod clients;
pub mod ids;
pub mod kind;
pub mod matching;
pub mod normalize;
pub mod sources;
pub mod types;

pub use clients::{from_dblp, from_europe_pmc, parse_acl_bib, parse_arxiv_feed, sparql_words};
pub use ids::{parse_acl_id, parse_arxiv_id, parse_doi, parse_pmcid, parse_pmid};
pub use kind::{
    EntryKind, Identifiers, entry_kind, identifiers_of, is_standard, not_indexed_reason,
    parse_openreview_id, unescape_tex_id,
};
pub use matching::{
    Assessment, BibFacts, DISTINCTIVE_TITLE_WORDS, STRONG_TITLE, Verdict, as_mismatch, assess,
    best_assessment, bib_facts, bib_year, distinctive_title, shares_an_author,
};
pub use normalize::{
    ascii_normalize_title, code_point_text, decode_numeric_entities, fold_name, fold_text,
    names_match, normalize_title, strip_cdata, strip_markup, strip_tags, title_similarity,
};
pub use sources::{from_csl, from_open_alex, from_semantic_scholar};
pub use types::{RecordAuthor, RefDifference, WorkRecord};
