//! The decisions of `packages/core/src/refs/verify.ts` that do not touch the network: how
//! an assessment becomes a result (`from_assessment`), what a broken identifier changes
//! (`with_broken_ids`), and why nothing matched (`no_match`: not-found, unverifiable or
//! error), with the helpers they use. The HTTP-driven orchestration follows with the
//! index clients.
//!
//! One difference from the TypeScript: `from_assessment` finds out whether the assessed
//! record is the record of the retitled arXiv version by value, where the TypeScript
//! compares object identity (both come from the same list there).

use crate::jsnum::js_string;
use crate::kind::{EntryKind, Identifiers};
use crate::matching::{Assessment, STRONG_TITLE, Verdict};
use crate::normalize::strip_tags;
use crate::types::{RefDifference, WorkRecord};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Indexes whose answer can confirm CrossRef's "no match" (any one is enough).
const SECOND_OPINION: [&str; 3] = ["openalex", "semanticscholar", "dblp"];

/// The indexes `no_match` names when the `sources` allow-list left them out.
const GENERAL: [&str; 3] = ["crossref", "openalex", "dblp"];

/// True when enough indexes answered for "no similar title anywhere" to mean `not-found`:
/// CrossRef plus at least one other general index.
#[must_use]
pub fn not_found_quorum(searched: &[String]) -> bool {
    searched.iter().any(|s| s == "crossref")
        && searched
            .iter()
            .any(|s| SECOND_OPINION.contains(&s.as_str()))
}

/// The display name of an index; an unknown source name stays as it is.
#[must_use]
pub fn source_name(source: &str) -> String {
    match source {
        "doi.org" => "doi.org",
        "crossref" => "CrossRef",
        "dblp" => "dblp",
        "arxiv" => "arXiv",
        "openalex" => "OpenAlex",
        "semanticscholar" => "Semantic Scholar",
        "acl" => "ACL Anthology",
        "europepmc" => "Europe PMC",
        other => other,
    }
    .to_string()
}

/// One index that could not answer, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFailure {
    pub source: String,
    pub reason: String,
}

/// The matched work as reported (`MatchedRecord`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchedRecord {
    pub title: String,
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// An entry's own DOI (`field` `doi`) or arXiv id (`eprint`) that names another work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrongWork {
    pub field: String,
    pub id: String,
    pub title: String,
}

/// An index has a work with (nearly) the entry's title that did not match the entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ambiguous {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
}

/// One entry's result (`RefResult`); the fields the verdict logic never sets are kept as
/// they came in. Retraction and the `retitled` hint belong to later stages and travel as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefResult {
    pub key: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<MatchedRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub differences: Option<Vec<RefDifference>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_work: Option<WrongWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambiguous: Option<Ambiguous>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unproven: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retitled: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failures: Option<Vec<SourceFailure>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searched: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retraction: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retraction_unchecked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Value>,
}

/// The entry with a different title for an earlier arXiv version.
#[derive(Debug, Clone, PartialEq)]
pub struct Retitled {
    pub record: WorkRecord,
    pub newest: WorkRecord,
}

/// Evidence gathered for one entry across identifier lookups and title searches.
#[derive(Debug, Clone, Default)]
pub struct Evidence {
    pub assessments: Vec<Assessment>,
    /// The indexes that answered, in the order they first did.
    pub searched: Vec<String>,
    pub failures: Vec<SourceFailure>,
    pub doi_missing: bool,
    pub arxiv_missing: bool,
    pub queries: Vec<String>,
    pub retitled: Option<Retitled>,
    /// doi.org could not answer for the entry's DOI, and no other index confirmed it.
    pub doi_unchecked: bool,
    /// arXiv failed when asked for an earlier version of the entry's paper.
    pub versions_unchecked: bool,
}

/// The settings `no_match` reads: the `sources` allow-list (`None`: all indexes).
#[derive(Debug, Clone, Default)]
pub struct VerifyOptions {
    pub sources: Option<Vec<String>>,
}

impl VerifyOptions {
    fn allows(&self, source: &str) -> bool {
        self.sources
            .as_ref()
            .is_none_or(|list| list.iter().any(|s| s == source))
    }
}

impl RefResult {
    #[must_use]
    pub fn new(key: &str, status: &str) -> Self {
        RefResult {
            key: key.to_string(),
            status: status.to_string(),
            source: None,
            matched: None,
            differences: None,
            reason: None,
            wrong_work: None,
            ambiguous: None,
            unproven: None,
            query: None,
            failed: None,
            retitled: None,
            failures: None,
            searched: None,
            retraction: None,
            retraction_unchecked: None,
            location: None,
        }
    }
}

/// `toMatched`: the record as the report shows it.
#[must_use]
pub fn to_matched(record: &WorkRecord) -> MatchedRecord {
    let truthy = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    let year = record.years.iter().copied().reduce(|a, b| {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else {
            a.min(b)
        }
    });
    MatchedRecord {
        title: strip_tags(&record.title),
        authors: record
            .authors
            .iter()
            .map(|a| match a.given.as_deref().filter(|g| !g.is_empty()) {
                Some(given) => format!("{given} {}", a.family),
                None => a.family.clone(),
            })
            .collect(),
        year,
        venue: truthy(&record.venue),
        doi: truthy(&record.doi),
        url: truthy(&record.url),
        kind: truthy(&record.kind),
    }
}

/// `/overfull\s*:\s*skip/i` on `note annote`. JavaScript's `\s` is `ids::WS`; `/i` without
/// the `u` flag folds ASCII letters only.
#[must_use]
pub fn is_skipped(key: &str, note: Option<&str>, annote: Option<&str>, ignore: &[String]) -> bool {
    use crate::ids::{WS, re};
    use regex::Regex;
    use std::sync::LazyLock;
    static SKIP: LazyLock<Regex> =
        LazyLock::new(|| re(&format!(r"(?i-u:overfull)[{WS}]*:[{WS}]*(?i-u:skip)")));
    if ignore.iter().any(|k| k == key) {
        return true;
    }
    let text = format!("{} {}", note.unwrap_or(""), annote.unwrap_or(""));
    SKIP.is_match(&text)
}

pub(crate) fn year_text(year: Option<f64>) -> String {
    year.map_or_else(|| "year unknown".to_string(), js_string)
}

/// `fromAssessment`: an assessed record becomes `verified` or `mismatch`.
#[must_use]
pub fn from_assessment(base: &RefResult, a: &Assessment, ev: &Evidence) -> RefResult {
    let mut result = base.clone();
    result.status = if a.verdict == Verdict::Verified {
        "verified"
    } else {
        "mismatch"
    }
    .to_string();
    result.source = Some(a.record.source.clone());
    let matched = to_matched(&a.record);
    result.matched = Some(matched.clone());
    result.searched = Some(ev.searched.clone());
    if !a.differences.is_empty() {
        result.differences = Some(a.differences.clone());
    }
    if a.different_work
        && let Some(first) = a.differences.first()
    {
        let wrong = |field: &str| WrongWork {
            field: field.to_string(),
            id: first.bib.clone(),
            title: matched.title.clone(),
        };
        if first.field == "doi" && a.record.source == "doi.org" {
            result.wrong_work = Some(wrong("doi"));
        }
        if first.field == "eprint" && a.record.source == "arxiv" {
            result.wrong_work = Some(wrong("eprint"));
        }
    }
    if a.verdict == Verdict::Verified && a.year_diff == Some(1.0) {
        result.reason = Some(
            "year differs by one (common between preprint, online and print versions)".to_string(),
        );
    }
    if a.verdict == Verdict::Verified
        && let Some(r) = &ev.retitled
        && a.record == r.record
    {
        let version = |w: &WorkRecord| w.arxiv_version.map_or("undefined".to_string(), js_string);
        result.reason = Some(format!(
            "the title of arXiv v{}; v{} is titled “{}”",
            version(&r.record),
            version(&r.newest),
            strip_tags(&r.newest.title)
        ));
    }
    result
}

/// `sourcesText`: "A", "A or B", "A, B or C".
#[must_use]
pub fn sources_text(sources: &[String]) -> String {
    let names: Vec<String> = sources.iter().map(|s| source_name(s)).collect();
    match names.split_last() {
        None => String::new(),
        Some((only, [])) => only.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    }
}

/// `lastFailures`: one entry per source (its last error), in the order the sources first failed.
#[must_use]
pub fn last_failures(failures: &[SourceFailure]) -> Vec<SourceFailure> {
    let mut out: Vec<SourceFailure> = Vec::new();
    for f in failures {
        match out.iter_mut().find(|o| o.source == f.source) {
            Some(slot) => slot.reason.clone_from(&f.reason),
            None => out.push(f.clone()),
        }
    }
    out
}

/// `failuresText`: the reasons, joined.
#[must_use]
pub fn failures_text(failures: &[SourceFailure]) -> String {
    failures
        .iter()
        .map(|f| f.reason.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

/// `withBrokenIds`: the entry's own DOI or arXiv id did not resolve, but a title search found
/// the work, so the entry cannot be `verified`.
#[must_use]
pub fn with_broken_ids(result: &RefResult, ids: &Identifiers, ev: &Evidence) -> RefResult {
    let mut broken: Vec<RefDifference> = Vec::new();
    let mut what: Vec<String> = Vec::new();
    // JavaScript truthiness: an empty id is no id.
    if ev.doi_missing
        && let Some(doi) = ids.doi.as_deref().filter(|d| !d.is_empty())
    {
        broken.push(RefDifference {
            field: "doi".to_string(),
            bib: doi.to_string(),
            record: "does not resolve".to_string(),
        });
        what.push(format!("DOI {doi}"));
    }
    if ev.arxiv_missing
        && let Some(id) = ids.arxiv_id.as_deref().filter(|d| !d.is_empty())
    {
        broken.push(RefDifference {
            field: "eprint".to_string(),
            bib: id.to_string(),
            record: "does not resolve".to_string(),
        });
        what.push(format!("arXiv id {id}"));
    }
    if broken.is_empty() {
        return result.clone();
    }
    let mut differences = broken;
    differences.extend(result.differences.clone().unwrap_or_default());
    let mut out = result.clone();
    out.status = "mismatch".to_string();
    out.differences = Some(differences);
    out.reason = Some(format!(
        "the {} does not resolve, but a record with this title exists",
        what.join(" and the ")
    ));
    out
}

/// `noMatch`: no candidate matched, so decide between not-found, unverifiable and error.
/// `entry_type` is the lowercased BibTeX type of the entry.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn no_match(
    options: &VerifyOptions,
    base: &RefResult,
    entry_type: &str,
    kind: EntryKind,
    ids: &Identifiers,
    ev: &Evidence,
) -> RefResult {
    let searched = ev.searched.clone();
    let mut with_searched = base.clone();
    with_searched.searched = Some(searched.clone());
    let finish = |status: &str, reason: String| {
        let mut r = with_searched.clone();
        r.status = status.to_string();
        r.reason = Some(reason);
        r
    };
    // Indexes left out by the `sources` allow-list were not asked; say so in the reason.
    let skipped: Vec<String> = GENERAL
        .iter()
        .filter(|s| !options.allows(s))
        .map(|s| (*s).to_string())
        .collect();
    let skipped_note = if skipped.is_empty() {
        String::new()
    } else {
        format!(
            "({} {} not searched)",
            sources_text(&skipped).replacen(" or ", " and ", 1),
            if skipped.len() == 1 { "was" } else { "were" }
        )
    };
    let title_note = if ev.queries.iter().any(|q| q.starts_with("title:")) {
        " and no record has a similar title"
    } else {
        ""
    };
    let id_text = |id: &Option<String>| id.clone().unwrap_or_else(|| "undefined".to_string());
    if ev.arxiv_missing {
        return finish(
            "not-found",
            format!("arXiv has no paper {}{title_note}", id_text(&ids.arxiv_id)),
        );
    }
    if ev.doi_missing {
        if kind == EntryKind::Scholarly {
            return finish(
                "not-found",
                format!("the DOI {} does not exist{title_note}", id_text(&ids.doi)),
            );
        }
        let mut r = finish(
            "mismatch",
            format!("the DOI {} does not exist", id_text(&ids.doi)),
        );
        r.differences = Some(vec![RefDifference {
            field: "doi".to_string(),
            bib: ids.doi.clone().unwrap_or_default(),
            record: "does not resolve at doi.org".to_string(),
        }]);
        return r;
    }
    if kind != EntryKind::Scholarly {
        let why = if entry_type == "book" || entry_type == "inbook" {
            "books are often not indexed"
        } else if entry_type.ends_with("thesis") {
            "theses are often not indexed"
        } else {
            "this kind of entry is often not indexed"
        };
        let failed = if ev.failures.is_empty() {
            String::new()
        } else {
            format!(" (lookup incomplete: {})", failures_text(&ev.failures))
        };
        let mut r = finish("unverifiable", format!("no match found, but {why}{failed}"));
        if !ev.failures.is_empty() {
            r.failures = Some(last_failures(&ev.failures));
        }
        return r;
    }
    if !not_found_quorum(&searched) {
        // Indexes were left out on purpose and nothing failed: absence proves nothing.
        if !skipped.is_empty() && ev.failures.is_empty() {
            return finish(
                "unverifiable",
                format!("could not be checked here {skipped_note}"),
            );
        }
        let mut failed: Vec<String> = Vec::new();
        for f in &ev.failures {
            if !failed.contains(&f.source) {
                failed.push(f.source.clone());
            }
        }
        let text = failures_text(&ev.failures);
        let mut r = finish(
            "error",
            format!(
                "lookup incomplete: {}",
                if text.is_empty() {
                    "too few indexes answered"
                } else {
                    &text
                }
            ),
        );
        if !failed.is_empty() {
            r.failed = Some(failed);
            r.failures = Some(last_failures(&ev.failures));
        }
        return r;
    }
    // An index knows a work with (nearly) this exact title: that is no evidence of absence.
    if let Some(same) = ev
        .assessments
        .iter()
        .find(|a| a.title_score >= STRONG_TITLE)
    {
        let year = same.record.years.first().copied();
        let title = strip_tags(&same.record.title);
        let mut r = finish(
            "unverifiable",
            format!(
                "other works share this title (such as “{title}”, {}), and the indexes did not single out this one; add its DOI or arXiv id to check it",
                year_text(year)
            ),
        );
        r.ambiguous = Some(Ambiguous { title, year });
        return r;
    }
    // A paper known only from its OpenReview page may not be indexed yet.
    if let Some(forum) = ids.openreview_id.as_deref().filter(|f| !f.is_empty()) {
        return finish(
            "unverifiable",
            format!(
                "no index has it yet, and OpenReview (forum {forum}) cannot be checked automatically; open the link to confirm"
            ),
        );
    }
    let named: Vec<String> = searched.into_iter().filter(|s| s != "doi.org").collect();
    finish(
        "not-found",
        format!("no record with a similar title in {}", sources_text(&named)),
    )
}
