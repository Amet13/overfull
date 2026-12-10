//! The record and difference types shared by the index clients and the matcher
//! (`refs/types.ts`).

use serde::{Deserialize, Serialize};

/// One author of an index record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordAuthor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<String>,
    pub family: String,
}

/// A normalized record from any index. `source` is the `RefSource` name (`crossref`, `dblp`, …).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkRecord {
    pub source: String,
    pub title: String,
    pub authors: Vec<RecordAuthor>,
    /// Every year the record carries (print, online, issued, preprint v1, latest version).
    pub years: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Index-specific type (`journal-article`, `proceedings-article`, `arxiv`, …).
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arxiv_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arxiv_version: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citations: Option<f64>,
}

/// One field where the entry and the record differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefDifference {
    /// `title`, `author`, `year`, `doi` or `eprint`.
    pub field: String,
    pub bib: String,
    pub record: String,
}
