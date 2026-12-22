//! Reference checking, ported from `packages/core/src/refs`
//! This slice holds the text normalization and
//! similarity used to compare bib entries with index records (`normalize.ts`), the
//! identifier parsers and the entry kinds (`kind.ts`), the matcher (`match.ts`), the record readers of the index clients (`sources/csl.ts`, `openalex.ts`, `semanticscholar.ts`) and of arXiv, dblp, Europe PMC and the ACL Anthology (`clients.rs`); dblp's SPARQL requests and rows (`sparql.rs`) and the CrossRef retraction reader (`retraction.rs`); the cache keys, freshness and SHA-256 (`cache.rs`); the verdict decisions that need no network (`verdict.rs`); the Problem builders of `extra.ts` (`problems.rs`); the entries built from index metadata and the provenance marker (`entry.rs`); and the network side: the polite HTTP client over the `HttpGet` and `Clock` traits (`http.rs`), the index fetchers (`fetch.rs`), the cached searches (`search.rs`), `lookup` (`lookup.rs`) and the orchestration `verify_entries` (`verify.rs`).

#![allow(
    clippy::missing_panics_doc,
    clippy::doc_markdown,
    clippy::format_push_string,
    clippy::large_enum_variant,
    clippy::struct_excessive_bools,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    missing_debug_implementations
)]

pub mod cache;
pub mod check;
pub mod clients;
pub mod entry;
pub mod fetch;
pub mod http;
pub mod hygiene;
pub mod ids;
mod jsdate;
mod jsnum;
pub mod kind;
pub mod lookup;
pub mod matching;
pub mod normalize;
pub mod options;
pub mod problems;
pub mod replay;
pub mod retraction;
pub mod reviewer;
pub mod search;
pub mod sources;
pub mod sparql;
pub mod types;
#[cfg(feature = "ureq")]
pub mod ureq_client;
pub mod verdict;
pub mod verify;

pub use cache::{
    CacheMaxAge, MaxAgeOption, arxiv_cache_key, cache_max_age, doi_cache_key, is_fresh, sha256_hex,
    title_cache_key,
};
pub use check::{
    RefsCheckOptions, bib_issue_problems, cite_hint, missing_keys, refs_check, refs_rules,
    source_cited_keys,
};
pub use clients::{from_dblp, from_europe_pmc, parse_acl_bib, parse_arxiv_feed, sparql_words};
pub use entry::{
    PROVENANCE_FIELD, entry_from_publisher_bibtex, entry_from_record, escape_loose_tex, escape_tex,
    generate_key, has_valid_provenance, html_unescape, is_author_provided, is_unproven, mark_cited,
    provenance_canonical, provenance_hash, provenance_of, sanitize_tex_value, strip_pictographs,
};
pub use hygiene::{truncates_authors, unprotected_acronyms};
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
pub use problems::{
    duplicate_problems, inconsistent_venue_problems, missing_venue_doi_problems,
    published_version_problems, retracted_problems, retraction_unchecked_problems,
    truncated_authors_problems, uncited_problems, unprotected_acronym_problems, venue_spelling,
};
pub use retraction::{
    RetractionNotice, TypeError, crossref_updates_url, notices_in, retraction_of,
};
pub use reviewer::{Flag, open_item_places, reviewer_flagged_problems};
pub use sources::{from_csl, from_open_alex, from_semantic_scholar};
pub use sparql::{
    details_from_rows, details_query, sparql_rows, sparql_url, word_hits, word_search_query,
};
pub use types::{RecordAuthor, RefDifference, WorkRecord};
pub use verdict::{
    Ambiguous, Evidence, MatchedRecord, RefResult, Retitled, SourceFailure, VerifyOptions,
    WrongWork, failures_text, from_assessment, is_skipped, last_failures, no_match,
    not_found_quorum, source_name, sources_text, to_matched, with_broken_ids,
};

pub use http::{
    Clock, Fallible, HttpClient, HttpGet, HttpSettings, ManualClock, RawResponse, RefsError,
    Request, RequestOptions, SourceUnavailable, SystemClock, TransportError, get_json,
    retry_after_ms,
};
pub use lookup::{
    LOOKUP_MIN_CONFIDENCE, LOOKUP_TITLE_THRESHOLD, LookupCandidate, LookupError, LookupResult,
    QueryKind, TitlePick, lookup, pick_title_match, query_kind,
};
pub use options::{LookupHint, MemoryCache, RefCache, RefsOptions, SearchOutcome};
pub use verify::{verify_entries, verify_entries_parallel};
