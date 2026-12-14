//! `lookup`: turn a DOI, an arXiv id or a title into a `BibEntry` built from real metadata
//! (`refs/lookup.ts`). Title queries only return a near-exact title match; a weak match
//! returns nothing, because an agent must never receive the wrong paper.

use crate::entry::{entry_from_publisher_bibtex, entry_from_record};
use crate::fetch::{DoiResolution, fetch_doi_bibtex};
use crate::http::{Clock, Fallible, HttpClient, HttpGet, RefsError, failure_reason};
use crate::ids::{
    is_js_space, parse_acl_id, parse_arxiv_id, parse_doi, parse_pmcid, parse_pmid, trim,
};
use crate::normalize::{fold_name, names_match, title_similarity};
use crate::options::{LookupHint, RefsOptions, SearchOutcome};
use crate::search::{
    Ctx, EpmcId, TitleSearch, acl_by_id_cached, arxiv_by_id_cached, europepmc_by_id_cached,
    resolve_doi_cached, title_search,
};
use crate::types::WorkRecord;
use crate::verdict::SourceFailure;
use overfull_bib::BibEntry;
use regex::Regex;
use serde::Serialize;
use std::rc::Rc;
use std::sync::LazyLock;

/// Minimum title similarity for a title query to return anything.
pub const LOOKUP_TITLE_THRESHOLD: f64 = 0.95;
/// Below this confidence, lookup returns nothing.
pub const LOOKUP_MIN_CONFIDENCE: f64 = 0.8;
/// Total time a title lookup may spend across sources before it reports (ms).
const TITLE_LOOKUP_BUDGET_MS: f64 = 10_000.0;
/// Short titles ("Literate programming") are shared by many works: require a hint.
const MIN_UNHINTED_TITLE_WORDS: usize = 3;

const PUBLISHED_TYPES: [&str; 15] = [
    "journal-article",
    "article-journal",
    "proceedings-article",
    "paper-conference",
    "book-chapter",
    "chapter",
    "book",
    "monograph",
    "edited-book",
    "dissertation",
    "article",
    "Journal Articles",
    "Conference and Workshop Papers",
    "Parts in Books or Collections",
    "Books and Theses",
];

const STOPWORDS: [&str; 12] = [
    "a", "an", "the", "of", "on", "in", "for", "and", "to", "with", "by", "at",
];

/// What a lookup query is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryKind {
    Doi,
    Arxiv,
    Acl,
    Pmid,
    Pmcid,
    Title,
}

/// One possible work for an ambiguous title query.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupCandidate {
    pub title: String,
    pub authors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arxiv_id: Option<String>,
    pub source: String,
}

/// The entry found, where it came from and how sure the match is (0 to 1).
#[derive(Debug, Clone, PartialEq)]
pub struct LookupResult {
    pub entry: BibEntry,
    pub source: String,
    pub confidence: f64,
}

/// Why a lookup gave no answer.
#[derive(Debug, Clone, PartialEq)]
pub enum LookupError {
    /// A title query matched several distinct works (`AmbiguousLookupError`): show the
    /// candidates and ask for a DOI, or retry with an author or year hint.
    Ambiguous {
        message: String,
        candidates: Vec<LookupCandidate>,
    },
    /// "lookup failed: …": no source could be reached at all.
    Failed(String),
    /// A source gave no answer.
    Source(RefsError),
}

impl From<RefsError> for LookupError {
    fn from(e: RefsError) -> Self {
        LookupError::Source(e)
    }
}

fn significant_words(title: &str) -> usize {
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("regex"));
    SPLIT
        .split(&title.to_lowercase())
        .filter(|w| !w.is_empty() && !STOPWORDS.contains(w))
        .count()
}

/// The last word of a name: `trim().split(/\s+/).pop()`.
fn last_word(s: &str) -> &str {
    trim(s).rsplit(is_js_space).next().unwrap_or("")
}

fn matches_hint(r: &WorkRecord, hint: Option<&LookupHint>) -> bool {
    let Some(hint) = hint else { return true };
    if let Some(author) = hint.author.as_deref().filter(|a| !a.is_empty()) {
        let surname = fold_name(last_word(author));
        if !r
            .authors
            .iter()
            .any(|a| names_match(&fold_name(&a.family), &surname))
        {
            return false;
        }
    }
    if let Some(year) = hint.year
        && !r.years.iter().any(|y| (y - year).abs() <= 1.0)
    {
        return false;
    }
    true
}

fn truthy(s: Option<&String>) -> Option<String> {
    s.filter(|s| !s.is_empty()).cloned()
}

fn display_name(a: &crate::types::RecordAuthor) -> String {
    match a.given.as_deref().filter(|g| !g.is_empty()) {
        Some(given) => format!("{given} {}", a.family),
        None => a.family.clone(),
    }
}

fn first_year(r: &WorkRecord) -> f64 {
    r.years.iter().copied().reduce(f64::min).unwrap_or(9999.0)
}

fn to_candidate(r: &WorkRecord) -> LookupCandidate {
    LookupCandidate {
        title: r.title.clone(),
        authors: r.authors.iter().map(display_name).collect(),
        year: (!r.years.is_empty()).then(|| first_year(r)),
        venue: truthy(r.venue.as_ref()),
        doi: truthy(r.doi.as_ref()),
        arxiv_id: truthy(r.arxiv_id.as_ref()),
        source: r.source.clone(),
    }
}

/// Classifies a lookup query.
#[must_use]
pub fn query_kind(query: &str) -> (QueryKind, String) {
    if let Some(id) = parse_arxiv_id(query) {
        return (QueryKind::Arxiv, id);
    }
    if let Some(doi) = parse_doi(query) {
        return (QueryKind::Doi, doi);
    }
    if let Some(id) = parse_acl_id(query) {
        return (QueryKind::Acl, id);
    }
    if let Some(id) = parse_pmid(query) {
        return (QueryKind::Pmid, id);
    }
    if let Some(id) = parse_pmcid(query) {
        return (QueryKind::Pmcid, id);
    }
    (QueryKind::Title, trim(query).to_string())
}

/// Published versions outrank preprints, which outrank posted content and odds and ends.
fn type_rank(r: &WorkRecord) -> u8 {
    let kind = r.kind.as_deref().unwrap_or("");
    if r.source == "arxiv" || kind == "Informal and Other Publications" {
        2
    } else if PUBLISHED_TYPES.contains(&kind) {
        3
    } else {
        u8::from(kind == "posted-content" || kind == "preprint")
    }
}

fn shares_author(a: &WorkRecord, b: &WorkRecord) -> bool {
    a.authors.iter().any(|x| {
        b.authors
            .iter()
            .any(|y| names_match(&fold_name(&x.family), &fold_name(&y.family)))
    })
}

/// The record `pick_title_match` chose, and how sure the match is.
#[derive(Debug, Clone, PartialEq)]
pub enum TitlePick {
    Pick {
        record: WorkRecord,
        confidence: f64,
    },
    /// Several distinct works share the title; the caller must ask, never guess.
    Ambiguous(Vec<WorkRecord>),
}

struct Strong<'a> {
    index: usize,
    record: &'a WorkRecord,
    sim: f64,
}

/// Among near-exact title matches (filtered by the hint), the earliest record anchors the
/// work (copies and spam re-deposits come later); within the anchor's author family the
/// published version wins. If another author family also has a published or arXiv record
/// with the same title, the query is ambiguous.
#[must_use]
pub fn pick_title_match(
    query: &str,
    records: &[WorkRecord],
    hint: Option<&LookupHint>,
) -> Option<TitlePick> {
    let strong: Vec<Strong<'_>> = records
        .iter()
        .enumerate()
        .map(|(index, record)| Strong {
            index,
            record,
            sim: title_similarity(query, &record.title),
        })
        .filter(|c| c.sim >= LOOKUP_TITLE_THRESHOLD && matches_hint(c.record, hint))
        .collect();
    let cmp_f = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
    let anchor = strong.iter().min_by(|a, b| {
        cmp_f(first_year(a.record), first_year(b.record))
            .then_with(|| type_rank(b.record).cmp(&type_rank(a.record)))
    })?;
    let anchor_year = first_year(anchor.record);
    let family: Vec<&Strong<'_>> = strong
        .iter()
        .filter(|c| c.index == anchor.index || shares_author(c.record, anchor.record))
        .collect();
    let effective_rank = |r: &WorkRecord| {
        if first_year(r) - anchor_year > 2.0 {
            type_rank(r).min(1)
        } else {
            type_rank(r)
        }
    };
    let has_doi = |r: &WorkRecord| u8::from(r.doi.as_deref().is_some_and(|d| !d.is_empty()));
    let best = family.iter().copied().min_by(|a, b| {
        effective_rank(b.record)
            .cmp(&effective_rank(a.record))
            .then_with(|| {
                cmp_f(
                    b.record.citations.unwrap_or(0.0),
                    a.record.citations.unwrap_or(0.0),
                )
            })
            .then_with(|| has_doi(b.record).cmp(&has_doi(a.record)))
            .then_with(|| cmp_f(first_year(a.record), first_year(b.record)))
    })?;
    let rivals: Vec<&Strong<'_>> = strong
        .iter()
        .filter(|c| !family.iter().any(|f| f.index == c.index) && effective_rank(c.record) >= 2)
        .collect();
    let unhinted_short = hint
        .is_none_or(|h| h.author.as_deref().is_none_or(str::is_empty) && h.year.is_none())
        && significant_words(query) < MIN_UNHINTED_TITLE_WORDS;
    if !rivals.is_empty() || unhinted_short {
        let mut seen: Vec<(usize, &WorkRecord)> = vec![(best.index, best.record)];
        for c in rivals.iter().copied().chain(strong.iter()) {
            if !seen
                .iter()
                .any(|(i, r)| *i == c.index || shares_author(r, c.record))
            {
                seen.push((c.index, c.record));
            }
        }
        // A short title is too generic to trust even with a single match.
        if seen.len() > 1 || unhinted_short {
            return Some(TitlePick::Ambiguous(
                seen.into_iter().take(5).map(|(_, r)| r.clone()).collect(),
            ));
        }
    }
    Some(TitlePick::Pick {
        record: best.record.clone(),
        confidence: best.sim,
    })
}

// ---- the lookups ----

fn track(ctx: &mut Ctx) -> &mut SearchOutcome {
    ctx.outcome.get_or_insert_with(SearchOutcome::default)
}

/// Runs a lookup of one source, recording whether it answered or failed.
fn tracked<T>(
    ctx: &mut Ctx,
    source: &str,
    run: impl FnOnce(&mut Ctx) -> Fallible<T>,
) -> Fallible<T> {
    track(ctx);
    match run(ctx) {
        Ok(v) => {
            let o = track(ctx);
            if !o.searched.iter().any(|s| s == source) {
                o.searched.push(source.to_string());
            }
            Ok(v)
        }
        Err(err) => {
            if !ctx.aborted() {
                let reason = failure_reason(&err);
                track(ctx).failures.push(SourceFailure {
                    source: source.to_string(),
                    reason,
                });
            }
            Err(err)
        }
    }
}

fn result(entry: BibEntry, source: &str, confidence: f64) -> LookupResult {
    LookupResult {
        entry,
        source: source.to_string(),
        confidence,
    }
}

fn lookup_doi(ctx: &mut Ctx, doi: &str) -> Fallible<Option<LookupResult>> {
    let res = tracked(ctx, "doi.org", |c| resolve_doi_cached(c, doi))?;
    let DoiResolution::Found(record) = res else {
        return Ok(None);
    };
    let bibtex = fetch_doi_bibtex(&mut ctx.client, doi)?;
    let entry = bibtex
        .and_then(|b| entry_from_publisher_bibtex(&b, doi))
        .unwrap_or_else(|| entry_from_record(&record));
    Ok(Some(result(entry, "doi.org", 1.0)))
}

fn set_field(entry: &mut BibEntry, name: &str, value: &str) {
    match entry.fields.iter_mut().find(|(k, _)| k == name) {
        Some(slot) => slot.1 = value.to_string(),
        None => entry.fields.push((name.to_string(), value.to_string())),
    }
}

fn has_field(entry: &BibEntry, name: &str) -> bool {
    entry.fields.iter().any(|(k, _)| k == name)
}

fn field_truthy(entry: &BibEntry, name: &str) -> bool {
    entry.fields.iter().any(|(k, v)| k == name && !v.is_empty())
}

/// Adds the arXiv id of the preprint to the entry of its published version.
fn keep_eprint(mut entry: BibEntry, arxiv_id: Option<&str>) -> BibEntry {
    if let Some(id) = arxiv_id.filter(|i| !i.is_empty())
        && !field_truthy(&entry, "eprint")
    {
        set_field(&mut entry, "eprint", id);
        if !has_field(&entry, "archiveprefix") {
            set_field(&mut entry, "archiveprefix", "arXiv");
        }
    }
    entry
}

/// Whether `r` is the published version of the work `preprint` stands for.
fn is_published_version_of(r: &WorkRecord, preprint: &WorkRecord) -> bool {
    type_rank(r) == 3
        && title_similarity(&preprint.title, &r.title) >= LOOKUP_TITLE_THRESHOLD
        && shares_author(r, preprint)
}

/// Among `records`, the published version of `preprint` closest to it in year, one with a
/// DOI first.
fn closest_published(records: &[WorkRecord], preprint: &WorkRecord) -> Option<WorkRecord> {
    let year = first_year(preprint);
    let has_doi = |r: &WorkRecord| u8::from(r.doi.as_deref().is_some_and(|d| !d.is_empty()));
    records
        .iter()
        .filter(|r| is_published_version_of(r, preprint))
        .min_by(|a, b| {
            (first_year(a) - year)
                .abs()
                .partial_cmp(&(first_year(b) - year).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| has_doi(b).cmp(&has_doi(a)))
        })
        .cloned()
}

/// The entry for a record: the publisher's BibTeX from doi.org when the record has a DOI and
/// that DOI names `title`, else an entry built from the record.
fn entry_for(
    ctx: &mut Ctx,
    record: &WorkRecord,
    title: &str,
    arxiv_id: Option<&str>,
    confidence: f64,
) -> Fallible<LookupResult> {
    if let Some(doi) = record
        .doi
        .as_deref()
        .filter(|d| !d.is_empty() && !d.starts_with("10.48550/"))
        && let Some(via) = lookup_doi(ctx, doi).unwrap_or(None)
        && title_similarity(title, field_of(&via.entry, "title")) >= LOOKUP_TITLE_THRESHOLD
    {
        return Ok(LookupResult {
            entry: keep_eprint(via.entry, arxiv_id),
            source: record.source.clone(),
            confidence,
        });
    }
    Ok(LookupResult {
        entry: keep_eprint(entry_from_record(record), arxiv_id),
        source: record.source.clone(),
        confidence,
    })
}

fn field_of<'a>(entry: &'a BibEntry, name: &str) -> &'a str {
    entry
        .fields
        .iter()
        .find(|(k, _)| k == name)
        .map_or("", |(_, v)| v.as_str())
}

/// The published version of an arXiv preprint whose arXiv record names no DOI, as most
/// conference papers do: a title search with the first author (arXiv itself not asked).
fn published_by_title(ctx: &mut Ctx, preprint: &WorkRecord) -> Fallible<Option<LookupResult>> {
    if preprint.source != "arxiv" || preprint.title.is_empty() {
        return Ok(None);
    }
    if ctx.deadline.is_none() {
        ctx.deadline = Some(ctx.now() + ctx.opts.title_budget_ms.unwrap_or(TITLE_LOOKUP_BUDGET_MS));
    }
    let mut found: Option<WorkRecord> = None;
    let query = TitleSearch {
        title: preprint.title.clone(),
        is_tex: false,
        first_author: preprint
            .authors
            .first()
            .map(|a| a.family.clone())
            .filter(|f| !f.is_empty()),
        year: None,
        hinted: false,
        skip: vec!["arxiv".to_string()],
    };
    // A failed search leaves the preprint to be written as it is.
    let _ = title_search(ctx, &query, &mut |records, _| {
        found = closest_published(records, preprint);
        found.is_some()
    });
    match found {
        Some(published) => Ok(Some(entry_for(
            ctx,
            &published,
            &preprint.title,
            preprint.arxiv_id.as_deref(),
            1.0,
        )?)),
        None => Ok(None),
    }
}

/// The published version of an arXiv preprint whose arXiv record names a DOI (and that
/// DOI's record has the same title): the publisher's entry, with the arXiv id kept as
/// `eprint`.
fn published_version(ctx: &mut Ctx, record: &WorkRecord) -> Fallible<Option<LookupResult>> {
    let Some(doi) = record
        .doi
        .as_deref()
        .filter(|d| record.source == "arxiv" && !d.is_empty() && !d.starts_with("10.48550/"))
    else {
        return Ok(None);
    };
    let Some(mut via) = lookup_doi(ctx, doi).unwrap_or(None) else {
        return Ok(None);
    };
    if title_similarity(&record.title, field_of(&via.entry, "title")) < LOOKUP_TITLE_THRESHOLD {
        return Ok(None);
    }
    if let Some(id) = record.arxiv_id.as_deref().filter(|i| !i.is_empty()) {
        if !has_field(&via.entry, "eprint") {
            set_field(&mut via.entry, "eprint", id);
        }
        if !has_field(&via.entry, "archiveprefix") {
            set_field(&mut via.entry, "archiveprefix", "arXiv");
        }
    }
    Ok(Some(via))
}

fn lookup_arxiv(ctx: &mut Ctx, id: &str) -> Fallible<Option<LookupResult>> {
    let Some(record) = tracked(ctx, "arxiv", |c| arxiv_by_id_cached(c, id))? else {
        return Ok(None);
    };
    let published = match published_version(ctx, &record)? {
        Some(p) => Some(p),
        None => published_by_title(ctx, &record)?,
    };
    Ok(Some(match published {
        Some(p) => LookupResult {
            source: "arxiv".to_string(),
            confidence: 1.0,
            ..p
        },
        None => result(entry_from_record(&record), "arxiv", 1.0),
    }))
}

/// An entry for a record found by an identifier of its own index (ACL Anthology, Europe PMC).
fn entry_from_id_record(ctx: &mut Ctx, record: &WorkRecord) -> Fallible<LookupResult> {
    if let Some(doi) = record
        .doi
        .as_deref()
        .filter(|d| !d.is_empty() && !d.starts_with("10.48550/"))
        && let Some(via) = lookup_doi(ctx, doi).unwrap_or(None)
        && title_similarity(&record.title, field_of(&via.entry, "title")) >= LOOKUP_TITLE_THRESHOLD
    {
        return Ok(LookupResult {
            source: record.source.clone(),
            confidence: 1.0,
            ..via
        });
    }
    Ok(result(entry_from_record(record), &record.source, 1.0))
}

fn lookup_acl(ctx: &mut Ctx, id: &str) -> Fallible<Option<LookupResult>> {
    match tracked(ctx, "acl", |c| acl_by_id_cached(c, id))? {
        Some(record) => Ok(Some(entry_from_id_record(ctx, &record)?)),
        None => Ok(None),
    }
}

fn lookup_europepmc(ctx: &mut Ctx, id: EpmcId<'_>) -> Fallible<Option<LookupResult>> {
    match tracked(ctx, "europepmc", |c| europepmc_by_id_cached(c, id))? {
        Some(record) => Ok(Some(entry_from_id_record(ctx, &record)?)),
        None => Ok(None),
    }
}

fn lookup_title(
    ctx: &mut Ctx,
    title: &str,
    hint: Option<&LookupHint>,
) -> Result<Option<LookupResult>, LookupError> {
    if ctx.deadline.is_none() {
        ctx.deadline = Some(ctx.now() + ctx.opts.title_budget_ms.unwrap_or(TITLE_LOOKUP_BUDGET_MS));
    }
    let mut records: Vec<WorkRecord> = Vec::new();
    let surname = hint
        .and_then(|h| h.author.as_deref())
        .map(|a| last_word(a).to_string())
        .filter(|s| !s.is_empty());
    let query = TitleSearch {
        title: title.to_string(),
        is_tex: false,
        hinted: surname.is_some(),
        first_author: surname,
        year: hint.and_then(|h| h.year),
        skip: Vec::new(),
    };
    let outcome = title_search(ctx, &query, &mut |found, _| {
        records.extend(found.iter().cloned());
        false
    })?;
    let o = track(ctx);
    for s in &outcome.searched {
        if !o.searched.contains(s) {
            o.searched.push(s.clone());
        }
    }
    o.failures.extend(outcome.failures.iter().cloned());
    let picked = pick_title_match(title, &records, hint);
    let (record, confidence) = match picked {
        Some(TitlePick::Ambiguous(found)) => {
            let candidates: Vec<LookupCandidate> = found.iter().map(to_candidate).collect();
            let message = if candidates.len() > 1 {
                format!(
                    "\"{title}\" matches {} different works. Use a DOI or arXiv id, or narrow it with an author or year.",
                    candidates.len()
                )
            } else {
                format!(
                    "\"{title}\" is too short to identify one work. Use a DOI or arXiv id, or add an author or year."
                )
            };
            return Err(LookupError::Ambiguous {
                message,
                candidates,
            });
        }
        Some(TitlePick::Pick { record, confidence }) if confidence >= LOOKUP_MIN_CONFIDENCE => {
            (record, confidence)
        }
        _ => {
            if outcome.searched.is_empty() && !outcome.failures.is_empty() {
                let reasons: Vec<&str> =
                    outcome.failures.iter().map(|f| f.reason.as_str()).collect();
                return Err(LookupError::Failed(format!(
                    "lookup failed: {}",
                    reasons.join("; ")
                )));
            }
            return Ok(None);
        }
    };
    if let Some(published) = published_version(ctx, &record)? {
        return Ok(Some(LookupResult {
            source: record.source.clone(),
            confidence,
            ..published
        }));
    }
    // A preprint picked (the earliest record wins): its published version, when an index
    // has one, is the one to cite.
    let version =
        if record.arxiv_id.as_deref().is_some_and(|i| !i.is_empty()) && type_rank(&record) < 3 {
            closest_published(&records, &record)
        } else {
            None
        };
    if let Some(version) = version {
        return Ok(Some(entry_for(
            ctx,
            &version,
            title,
            record.arxiv_id.as_deref(),
            confidence,
        )?));
    }
    // A published record keeps the arXiv id of its preprint.
    let arxiv_id = record
        .arxiv_id
        .clone()
        .filter(|i| !i.is_empty())
        .or_else(|| {
            records
                .iter()
                .find(|r| {
                    r.arxiv_id.as_deref().is_some_and(|i| !i.is_empty())
                        && is_published_version_of(&record, r)
                })
                .and_then(|r| r.arxiv_id.clone())
        });
    Ok(Some(entry_for(
        ctx,
        &record,
        title,
        arxiv_id.as_deref(),
        confidence,
    )?))
}

/// Looks up a DOI (bare or doi.org URL), an arXiv id, an ACL Anthology id, a PubMed id, a
/// PubMed Central id or a title. `Ok(None)` when nothing confident is found.
///
/// # Errors
/// [`LookupError::Ambiguous`] when a title matches several works, [`LookupError::Failed`]
/// when no source could be reached at all, [`LookupError::Source`] for an identifier whose
/// index gave no answer.
pub fn lookup(
    query: &str,
    opts: &RefsOptions,
    transport: Box<dyn HttpGet>,
    clock: Rc<dyn Clock>,
) -> Result<Option<LookupResult>, LookupError> {
    if opts.offline {
        return Ok(None);
    }
    let client = HttpClient::new(transport, clock, &opts.http_settings());
    let mut ctx = Ctx::new(client, opts.clone());
    let (kind, value) = query_kind(query);
    let out = match kind {
        QueryKind::Doi => lookup_doi(&mut ctx, &value).map_err(LookupError::from),
        QueryKind::Arxiv => lookup_arxiv(&mut ctx, &value).map_err(LookupError::from),
        QueryKind::Acl => lookup_acl(&mut ctx, &value).map_err(LookupError::from),
        QueryKind::Pmid => {
            lookup_europepmc(&mut ctx, EpmcId::Pmid(&value)).map_err(LookupError::from)
        }
        QueryKind::Pmcid => {
            lookup_europepmc(&mut ctx, EpmcId::Pmcid(&value)).map_err(LookupError::from)
        }
        QueryKind::Title => lookup_title(&mut ctx, &value, opts.hint.as_ref()),
    };
    let o = track(&mut ctx).clone();
    if let Some(report) = &opts.on_search {
        // A source that failed once but answered later counts as answered.
        report(&SearchOutcome {
            failures: o
                .failures
                .iter()
                .filter(|f| !o.searched.contains(&f.source))
                .cloned()
                .collect(),
            searched: o.searched,
        });
    }
    out
}
