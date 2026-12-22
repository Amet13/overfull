//! Verification of the entries of a bibliography against the indexes (`refs/verify.ts`
//! orchestration): identifier lookups, the title search, the verdicts. The network and the
//! clock are the ones the caller passes.

use crate::cache::{arxiv_cache_key, doi_cache_key, title_cache_key};
use crate::entry::is_unproven;
use crate::fetch::DoiResolution;
use crate::http::{Clock, Fallible, HttpClient, HttpGet, RefsError, SystemClock, failure_reason};
use crate::kind::{EntryKind, Identifiers, entry_kind, identifiers_of, not_indexed_reason};
use crate::matching::{
    Assessment, BibFacts, STRONG_TITLE, Verdict, as_mismatch, assess, best_assessment, bib_facts,
    distinctive_title, exact_title, identifying_title, record_author_text, shares_an_author,
};
use crate::normalize::{strip_tags, title_similarity};
use crate::options::{RefCache, RefsOptions};
use crate::retraction::attach_retractions;
use crate::search::{
    Ctx, EpmcId, TitleSearch, acl_by_id_cached, arxiv_by_id_cached, arxiv_version_cached,
    crossref_author_search, europepmc_by_id_cached, openalex_by_doi_cached, prefetch_arxiv,
    resolve_doi_cached, title_search,
};
use crate::types::{RefDifference, WorkRecord};
use crate::verdict::{
    Evidence, RefResult, Retitled, SourceFailure, VerifyOptions, failures_text, from_assessment,
    is_skipped, last_failures, no_match, not_found_quorum, to_matched, with_broken_ids, year_text,
};
use overfull_bib::BibEntry;
use serde_json::{Value, json};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};

fn field<'a>(entry: &'a BibEntry, name: &str) -> Option<&'a str> {
    entry
        .fields
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn skipped(entry: &BibEntry, ignore: &[String]) -> bool {
    is_skipped(
        &entry.key,
        field(entry, "note"),
        field(entry, "annote"),
        ignore,
    )
}

fn truthy(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

fn add_searched(ev: &mut Evidence, source: &str) {
    if !ev.searched.iter().any(|s| s == source) {
        ev.searched.push(source.to_string());
    }
}

/// The DOI arXiv registers for a paper: `10.48550/arXiv.<id>` (lower case).
fn arxiv_doi(id: &str) -> String {
    format!("10.48550/arxiv.{}", id.to_lowercase())
}

/// Records a source failure (rethrowing when the run was aborted); the entry goes on.
fn source_failed(ctx: &Ctx, ev: &mut Evidence, source: &str, err: RefsError) -> Fallible<()> {
    if ctx.aborted() || err == RefsError::Aborted {
        return Err(err);
    }
    ev.failures.push(SourceFailure {
        source: source.to_string(),
        reason: failure_reason(&err),
    });
    Ok(())
}

/// Assesses the record an entry's own identifier points to. When it is another work, the
/// identifier itself is the first difference (the title difference is implied).
fn assess_identified(
    facts: &BibFacts,
    record: &WorkRecord,
    ev: &mut Evidence,
    field: &str,
    id: &str,
    verb: &str,
) -> Assessment {
    let mut a = assess(facts, record, true);
    if a.different_work {
        let mut differences = vec![RefDifference {
            field: field.to_string(),
            bib: id.to_string(),
            record: format!("{verb} “{}”", record.title),
        }];
        differences.extend(a.differences.iter().filter(|d| d.field != "title").cloned());
        a.differences = differences;
    }
    ev.assessments.push(a.clone());
    a
}

fn check_doi(
    ctx: &mut Ctx,
    doi: &str,
    facts: &BibFacts,
    ev: &mut Evidence,
) -> Fallible<Option<Assessment>> {
    ev.queries.push(doi_cache_key(doi));
    match resolve_doi_cached(ctx, doi) {
        Ok(res) => {
            add_searched(ev, "doi.org");
            return Ok(match res {
                DoiResolution::Missing => {
                    ev.doi_missing = true;
                    None
                }
                DoiResolution::NoMetadata => None,
                DoiResolution::Found(record) => Some(assess_identified(
                    facts,
                    &record,
                    ev,
                    "doi",
                    doi,
                    "resolves to",
                )),
            });
        }
        Err(err) => source_failed(ctx, ev, "doi.org", err)?,
    }
    // doi.org could not answer: OpenAlex knows most DOIs, and a lookup by DOI is a single
    // record. A DOI OpenAlex does not know proves nothing either way.
    let via = check_openalex_doi(ctx, doi, facts, ev, "doi", doi)?;
    if via.is_none() {
        ev.doi_unchecked = true;
    }
    Ok(via)
}

/// The OpenAlex record for a DOI, as a fallback when doi.org or arXiv cannot answer or may
/// not be asked.
fn check_openalex_doi(
    ctx: &mut Ctx,
    doi: &str,
    facts: &BibFacts,
    ev: &mut Evidence,
    field: &str,
    id: &str,
) -> Fallible<Option<Assessment>> {
    if !ctx.allows("openalex") {
        return Ok(None);
    }
    match openalex_by_doi_cached(ctx, doi) {
        Ok(None) => Ok(None),
        Ok(Some(record)) => {
            add_searched(ev, "openalex");
            let verb = if field == "doi" { "resolves to" } else { "is" };
            Ok(Some(assess_identified(facts, &record, ev, field, id, verb)))
        }
        Err(err) => {
            source_failed(ctx, ev, "openalex", err)?;
            Ok(None)
        }
    }
}

/// arXiv answers with a paper's newest version, and papers get retitled. When the newest
/// title is not the entry's, the version the entry names is asked for, or else v1 and the
/// one before the newest: the version whose title the entry has, or `None`.
fn titled_arxiv_version(
    ctx: &mut Ctx,
    id: &str,
    facts: &BibFacts,
    newest: &WorkRecord,
    cited: Option<f64>,
    ev: &mut Evidence,
) -> Fallible<Option<WorkRecord>> {
    let last = newest.arxiv_version.unwrap_or(1.0);
    let Some(title) = facts.title.as_deref().filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if last < 2.0 || title_similarity(title, &newest.title) >= STRONG_TITLE {
        return Ok(None);
    }
    let versions: Vec<f64> = match cited.filter(|c| *c != 0.0) {
        Some(c) if c < last => vec![c],
        Some(_) => Vec::new(),
        None if (last - 1.0 - 1.0).abs() < f64::EPSILON => vec![1.0],
        None => vec![1.0, last - 1.0],
    };
    for v in versions {
        match arxiv_version_cached(ctx, id, v) {
            Ok(Some(record)) if title_similarity(title, &record.title) >= STRONG_TITLE => {
                return Ok(Some(record));
            }
            Ok(_) => {}
            Err(err) => {
                source_failed(ctx, ev, "arxiv", err)?;
                ev.versions_unchecked = true;
                return Ok(None);
            }
        }
    }
    Ok(None)
}

/// The record of the entry's arXiv id lists the entry's authors under another title, and
/// arXiv could not say whether an earlier version had the entry's title.
fn retitle_unsettled(a: &Assessment, ids: &Identifiers, ev: &Evidence) -> bool {
    if ids.arxiv_id.as_deref().is_none_or(str::is_empty)
        || !a.different_work
        || a.differences.first().map(|d| d.field.as_str()) != Some("eprint")
    {
        return false;
    }
    if a.record.source == "arxiv" && !ev.versions_unchecked {
        return false;
    }
    a.author_overlap.unwrap_or(0.0) >= 0.5 && !a.differences.iter().any(|d| d.field == "author")
}

fn arxiv_lookup(
    ctx: &mut Ctx,
    id: &str,
    facts: &BibFacts,
    ev: &mut Evidence,
    cited: Option<f64>,
) -> Fallible<Option<Assessment>> {
    let Some(record) = arxiv_by_id_cached(ctx, id)? else {
        add_searched(ev, "arxiv");
        ev.arxiv_missing = true;
        return Ok(None);
    };
    add_searched(ev, "arxiv");
    let earlier = titled_arxiv_version(ctx, id, facts, &record, cited, ev)?;
    if let Some(e) = &earlier {
        ev.retitled = Some(Retitled {
            record: e.clone(),
            newest: record.clone(),
        });
    }
    Ok(Some(assess_identified(
        facts,
        earlier.as_ref().unwrap_or(&record),
        ev,
        "eprint",
        id,
        "is",
    )))
}

fn check_arxiv(
    ctx: &mut Ctx,
    id: &str,
    facts: &BibFacts,
    ev: &mut Evidence,
    cited: Option<f64>,
) -> Fallible<Option<Assessment>> {
    ev.queries.push(arxiv_cache_key(id));
    match arxiv_lookup(ctx, id, facts, ev, cited) {
        Ok(a) => Ok(a),
        Err(err) => {
            source_failed(ctx, ev, "arxiv", err)?;
            check_openalex_doi(ctx, &arxiv_doi(id), facts, ev, "eprint", id)
        }
    }
}

/// arXiv may not be asked: doi.org answers for its DataCite DOI, and OpenAlex when doi.org
/// cannot answer or does not know the DOI. Neither answer proves the id wrong.
fn check_arxiv_doi(
    ctx: &mut Ctx,
    id: &str,
    facts: &BibFacts,
    ev: &mut Evidence,
) -> Fallible<Option<Assessment>> {
    let doi = arxiv_doi(id);
    if ctx.allows("doi.org") {
        match resolve_doi_cached(ctx, &doi) {
            Ok(res) => {
                add_searched(ev, "doi.org");
                if let DoiResolution::Found(record) = res {
                    return Ok(Some(assess_identified(
                        facts, &record, ev, "eprint", id, "is",
                    )));
                }
            }
            Err(err) => source_failed(ctx, ev, "doi.org", err)?,
        }
    }
    check_openalex_doi(ctx, &doi, facts, ev, "eprint", id)
}

/// The entry's ACL Anthology, PubMed or PubMed Central id. The record found is final like
/// for a DOI; an id the index does not know is no evidence either way.
fn check_other_id(
    ctx: &mut Ctx,
    source: &str,
    label: String,
    fetch: impl FnOnce(&mut Ctx) -> Fallible<Option<WorkRecord>>,
    facts: &BibFacts,
    ev: &mut Evidence,
) -> Fallible<Option<Assessment>> {
    ev.queries.push(label);
    match fetch(ctx) {
        Ok(record) => {
            add_searched(ev, source);
            let Some(record) = record else {
                return Ok(None);
            };
            let a = assess(facts, &record, true);
            ev.assessments.push(a.clone());
            Ok(Some(a))
        }
        Err(err) => {
            source_failed(ctx, ev, source, err)?;
            Ok(None)
        }
    }
}

fn check_other_ids(
    ctx: &mut Ctx,
    ids: &Identifiers,
    facts: &BibFacts,
    ev: &mut Evidence,
) -> Fallible<Option<Assessment>> {
    if let Some(id) = truthy(ids.acl_id.as_deref())
        && ctx.allows("acl")
    {
        let a = check_other_id(
            ctx,
            "acl",
            format!("acl:{id}"),
            |c| acl_by_id_cached(c, id),
            facts,
            ev,
        )?;
        if a.is_some() {
            return Ok(a);
        }
    }
    if ctx.allows("europepmc") {
        if let Some(pmid) = truthy(ids.pmid.as_deref()) {
            let a = check_other_id(
                ctx,
                "europepmc",
                format!("pmid:{pmid}"),
                |c| europepmc_by_id_cached(c, EpmcId::Pmid(pmid)),
                facts,
                ev,
            )?;
            if a.is_some() {
                return Ok(a);
            }
        }
        if let Some(pmcid) = truthy(ids.pmcid.as_deref()) {
            return check_other_id(
                ctx,
                "europepmc",
                format!("pmcid:{pmcid}"),
                |c| europepmc_by_id_cached(c, EpmcId::Pmcid(pmcid)),
                facts,
                ev,
            );
        }
    }
    Ok(None)
}

fn search_by_title(
    ctx: &mut Ctx,
    facts: &BibFacts,
    kind: EntryKind,
    ev: &mut Evidence,
) -> Fallible<()> {
    let Some(title) = facts.title.as_deref().filter(|t| !t.is_empty()) else {
        return Ok(());
    };
    ev.queries
        .push(title_cache_key(title, facts.year.map(f64::from), true));
    let first_author = if facts.first_is_personal {
        facts.surnames.first().cloned()
    } else {
        None
    };
    let query = TitleSearch {
        title: title.to_string(),
        is_tex: true,
        first_author,
        year: facts.year.filter(|y| *y != 0).map(f64::from),
        hinted: false,
        skip: Vec::new(),
    };
    let outcome = title_search(ctx, &query, &mut |records, _source| {
        // For books, theses and misc entries a same-title record from another year is
        // usually another edition, a review or a re-deposit: only a full match counts. An
        // exact title is remembered for the wrong-authors decision.
        let found: Vec<Assessment> = records
            .iter()
            .map(|r| assess(facts, r, false))
            .filter_map(|mut a| {
                if kind != EntryKind::Scholarly && a.verdict == Verdict::Mismatch {
                    if !exact_title(title, &a.record) {
                        return None;
                    }
                    a.verdict = Verdict::None;
                }
                Some(a)
            })
            .collect();
        let verified = found.iter().any(|a| a.verdict == Verdict::Verified);
        ev.assessments.extend(found);
        verified
    })?;
    for s in &outcome.searched {
        add_searched(ev, s);
    }
    ev.failures.extend(outcome.failures);
    Ok(())
}

fn with_query(mut r: RefResult, ev: &Evidence) -> RefResult {
    r.query = Some(ev.queries.first().cloned().unwrap_or_default());
    r
}

/// Best assessment, preferring a record that carries the entry's own DOI.
fn best_for_doi(list: &[Assessment], doi: Option<&str>) -> Option<Assessment> {
    let same: Vec<Assessment> = list
        .iter()
        .filter(|a| {
            doi.is_some_and(|d| {
                !d.is_empty()
                    && a.record.doi.as_deref().map(str::to_lowercase).as_deref() == Some(d)
            })
        })
        .cloned()
        .collect();
    best_assessment(&same)
        .or_else(|| best_assessment(list))
        .cloned()
}

fn unique_sources(failures: &[SourceFailure]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in failures {
        if !out.contains(&f.source) {
            out.push(f.source.clone());
        }
    }
    out
}

/// doi.org could not answer, so the entry's DOI was not checked, and the work was found
/// another way. The record found settles the DOI only when it carries one.
fn with_unchecked_doi(
    result: RefResult,
    a: &Assessment,
    ids: &Identifiers,
    ev: &Evidence,
) -> RefResult {
    let Some(doi) = truthy(ids.doi.as_deref()) else {
        return result;
    };
    if !ev.doi_unchecked {
        return result;
    }
    let record_doi = a
        .record
        .doi
        .as_deref()
        .filter(|d| !d.is_empty())
        .map(str::to_lowercase);
    if record_doi.as_deref() == Some(doi) {
        return result;
    }
    let failures = last_failures(&ev.failures);
    if let Some(record_doi) = record_doi {
        let mut differences = vec![RefDifference {
            field: "doi".to_string(),
            bib: doi.to_string(),
            record: record_doi.clone(),
        }];
        differences.extend(
            result
                .differences
                .iter()
                .flatten()
                .filter(|d| d.field != "doi")
                .cloned(),
        );
        let mut r = result;
        r.status = "mismatch".to_string();
        r.differences = Some(differences);
        r.reason = Some(format!(
            "doi.org could not be reached, and the record found for this entry has DOI {record_doi}, not {doi}"
        ));
        return r;
    }
    if result.status != "verified" {
        return result;
    }
    let mut r = result;
    r.status = "error".to_string();
    r.failed = Some(unique_sources(&ev.failures));
    r.reason = Some(format!(
        "a matching record exists, but the DOI {doi} could not be checked: {}",
        failures_text(&failures)
    ));
    r.failures = Some(failures);
    r
}

/// Books and theses share their titles with reviews of them by other people.
fn reviewed_under_its_title(entry_type: &str) -> bool {
    matches!(entry_type, "book" | "inbook" | "booklet") || entry_type.ends_with("thesis")
}

/// No record confirmed the entry. When records have exactly its title (or, for a long title,
/// nearly) and none of them lists any of its authors, the authors are wrong: the most common
/// invented reference. One CrossRef query for the title and the authors looks for the entry's
/// own record first.
fn settle_exact_title(
    ctx: &mut Ctx,
    facts: &BibFacts,
    ev: &mut Evidence,
) -> Fallible<Option<(Assessment, Option<String>)>> {
    let Some(title) = facts.title.as_deref().filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    // One index alone proves too little: the entry's own record may be in the one that failed.
    if facts.surnames.is_empty()
        || !identifying_title(title)
        || !not_found_quorum(&ev.searched)
        || title_matches(title, ev).is_empty()
    {
        return Ok(None);
    }
    let surnames: Vec<String> = facts.surnames.iter().take(5).cloned().collect();
    if ctx.allows("crossref") && !ctx.past_deadline() {
        match crossref_author_search(ctx, title, &surnames) {
            Ok(records) => {
                add_searched(ev, "crossref");
                let found: Vec<Assessment> =
                    records.iter().map(|r| assess(facts, r, false)).collect();
                ev.assessments.extend(found.iter().cloned());
                if let Some(own) = best_assessment(&found)
                    && shares_an_author(facts, &own.record)
                {
                    return Ok(Some((own.clone(), None)));
                }
            }
            Err(err) => {
                if ctx.aborted() || err == RefsError::Aborted {
                    return Err(err);
                }
                return Ok(None);
            }
        }
    }
    let same = title_matches(title, ev);
    if same.iter().any(|a| shares_an_author(facts, &a.record)) {
        return Ok(None);
    }
    // The first publication of a title is the work people cite.
    let first_year = |a: &Assessment| a.record.years.iter().copied().fold(f64::INFINITY, f64::min);
    let Some(original) = same
        .iter()
        .min_by(|a, b| first_year(a).total_cmp(&first_year(b)))
    else {
        return Ok(None);
    };
    let assessment = as_mismatch(facts, original);
    let authors = record_author_text(&original.record);
    let year = year_text(original.record.years.first().copied());
    Ok(Some((
        assessment,
        Some(format!(
            "no record with this title lists any of the entry's authors ({}); it is by {authors} ({year})",
            surnames.join(", ")
        )),
    )))
}

/// The records with authors that have the entry's title exactly; for a distinctive title with
/// no exact one, those with nearly it.
fn title_matches<'a>(title: &str, ev: &'a Evidence) -> Vec<&'a Assessment> {
    let found = || {
        ev.assessments
            .iter()
            .filter(|a| a.title_score > 0.0 && !a.record.authors.is_empty())
    };
    let exact: Vec<&Assessment> = found().filter(|a| exact_title(title, &a.record)).collect();
    if !exact.is_empty() || !distinctive_title(title) {
        return exact;
    }
    found().filter(|a| a.title_score >= STRONG_TITLE).collect()
}

/// A near-title record by other authors must not stand in for one with the exact title.
fn is_stand_in(facts: &BibFacts, best: &Assessment, ev: &Evidence) -> bool {
    let Some(title) = facts.title.as_deref() else {
        return false;
    };
    best.verdict == Verdict::Mismatch
        && !exact_title(title, &best.record)
        && !shares_an_author(facts, &best.record)
        && ev.assessments.iter().any(|a| exact_title(title, &a.record))
}

fn location(entry: &BibEntry) -> Option<serde_json::Value> {
    (entry.line != 0).then(|| match &entry.file {
        Some(file) if !file.is_empty() => json!({"line": entry.line, "file": file}),
        _ => json!({"line": entry.line}),
    })
}

/// Verifies one entry. Network problems become `error` results, never an `Err`.
#[allow(clippy::too_many_lines)]
fn verify_entry(entry: &BibEntry, ctx: &mut Ctx, ignore: &[String]) -> Fallible<RefResult> {
    let mut base = RefResult::new(&entry.key, "unverifiable");
    base.location = location(entry);
    if skipped(entry, ignore) {
        base.reason = Some("skipped by author".to_string());
        return Ok(base);
    }
    let ids = identifiers_of(entry);
    let kind = entry_kind(entry, &ids);
    if kind == EntryKind::NotIndexed {
        base.reason = Some(not_indexed_reason(entry).to_string());
        return Ok(base);
    }
    let facts = bib_facts(entry);
    let has_title = facts.title.as_deref().is_some_and(|t| !t.is_empty());
    if !has_title
        && truthy(ids.doi.as_deref()).is_none()
        && truthy(ids.arxiv_id.as_deref()).is_none()
    {
        base.reason = Some(
            if facts.has_title_field == Some(true) {
                "the title has no letters or digits to look up, and there is no DOI or arXiv id"
            } else {
                "no title, DOI or arXiv id to look up"
            }
            .to_string(),
        );
        return Ok(base);
    }

    let mut ev = Evidence::default();
    // The entry's own identifiers are authoritative: their verdict is final.
    let mut via_id: Option<Assessment> = None;
    if let Some(doi) = truthy(ids.doi.as_deref())
        && ctx.allows("doi.org")
    {
        via_id = check_doi(ctx, doi, &facts, &mut ev)?;
    }
    if via_id.is_none()
        && let Some(id) = truthy(ids.arxiv_id.as_deref())
    {
        via_id = if ctx.allows("arxiv") {
            check_arxiv(ctx, id, &facts, &mut ev, ids.arxiv_version)?
        } else {
            check_arxiv_doi(ctx, id, &facts, &mut ev)?
        };
    }
    if via_id.is_none() {
        via_id = check_other_ids(ctx, &ids, &facts, &mut ev)?;
    }
    let found = |a: &Assessment, ev: &Evidence| {
        with_query(
            with_broken_ids(
                &with_unchecked_doi(from_assessment(&base, a, ev), a, &ids, ev),
                &ids,
                ev,
            ),
            ev,
        )
    };
    if let Some(via) = &via_id
        && retitle_unsettled(via, &ids, &ev)
    {
        let title = strip_tags(&via.record.title);
        let arxiv_failed = ev.failures.iter().any(|f| f.source == "arxiv");
        let failed = unique_sources(&ev.failures);
        let mut r = base.clone();
        r.status = "error".to_string();
        r.source = Some(via.record.source.clone());
        r.matched = Some(to_matched(&via.record));
        r.searched = Some(ev.searched.clone());
        if !failed.is_empty() {
            r.failed = Some(failed);
            r.failures = Some(last_failures(&ev.failures));
        }
        let eprint = ids.arxiv_id.clone().unwrap_or_default();
        r.retitled = Some(json!({"eprint": eprint, "title": title}));
        r.reason = Some(format!(
            "arXiv:{eprint} is now titled “{title}”, by the same authors; arXiv {} whether an earlier version had the entry's title",
            if arxiv_failed {
                "did not answer"
            } else {
                "was not asked"
            }
        ));
        return Ok(with_query(r, &ev));
    }
    if let Some(via) = &via_id {
        return Ok(found(via, &ev));
    }

    search_by_title(ctx, &facts, kind, &mut ev)?;
    let best = if ev.doi_unchecked {
        best_for_doi(&ev.assessments, ids.doi.as_deref())
    } else {
        best_assessment(&ev.assessments).cloned()
    };
    if let Some(best) = &best
        && !is_stand_in(&facts, best, &ev)
    {
        return Ok(found(best, &ev));
    }
    let options = VerifyOptions {
        sources: ctx.opts.sources.clone(),
    };
    let none = no_match(&options, &base, &entry.kind, kind, &ids, &ev);
    let settled = if none.status == "unverifiable" && !reviewed_under_its_title(&entry.kind) {
        settle_exact_title(ctx, &facts, &mut ev)?
    } else {
        None
    };
    if let Some((assessment, reason)) = settled {
        let mut r = found(&assessment, &ev);
        if reason.is_some() {
            r.reason = reason;
        }
        return Ok(r);
    }
    Ok(with_query(none, &ev))
}

/// With `requireProvenance`: marks an entry that is not verified and that nothing vouches for.
fn mark_unproven(entry: &BibEntry, result: RefResult, opts: &RefsOptions) -> RefResult {
    if opts.require_provenance && is_unproven(entry, &result.status, result.reason.as_deref()) {
        let mut r = result;
        r.unproven = Some(true);
        r
    } else {
        result
    }
}

fn offline_results(entries: &[BibEntry], opts: &RefsOptions) -> Vec<RefResult> {
    entries
        .iter()
        .map(|e| {
            let mut r = RefResult::new(&e.key, "unverifiable");
            r.reason = Some(
                if skipped(e, &opts.ignore) {
                    "skipped by author"
                } else {
                    "offline"
                }
                .to_string(),
            );
            r.location = location(e);
            // Offline nothing is re-verified, so nothing but provenance vouches for an entry.
            mark_unproven(e, r, opts)
        })
        .collect()
}

/// The context of a run, with the arXiv records of all entries fetched in one batch.
fn start(
    entries: &[BibEntry],
    opts: &RefsOptions,
    transport: Box<dyn HttpGet>,
    clock: Rc<dyn Clock>,
) -> Fallible<Ctx> {
    let client = HttpClient::new(transport, clock, &opts.http_settings());
    let mut ctx = Ctx::new(client, opts.clone());
    let arxiv_ids: Vec<String> = entries
        .iter()
        .filter(|e| !skipped(e, &opts.ignore))
        .filter_map(|e| identifiers_of(e).arxiv_id)
        .collect();
    prefetch_arxiv(&mut ctx, &arxiv_ids)?;
    Ok(ctx)
}

/// Verifies every entry against the indexes. Results are in input order. Network failures
/// yield `error`, never `not-found`.
///
/// # Errors
/// Only [`RefsError::Aborted`] (the run was cancelled).
pub fn verify_entries(
    entries: &[BibEntry],
    opts: &RefsOptions,
    transport: Box<dyn HttpGet>,
    clock: Rc<dyn Clock>,
) -> Fallible<Vec<RefResult>> {
    if opts.offline {
        return Ok(offline_results(entries, opts));
    }
    let mut ctx = start(entries, opts, transport, clock)?;
    let mut results = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        let result = verify_entry(e, &mut ctx, &opts.ignore)?;
        if let Some(progress) = &opts.on_progress {
            progress(i + 1, entries.len());
        }
        results.push(mark_unproven(e, result, opts));
    }
    attach_retractions(&mut ctx, &mut results)?;
    Ok(results)
}

/// What a worker asks of the caller's thread, which owns the cache and the callbacks.
enum FromWorker {
    Get(String, Sender<Option<Value>>),
    Set(String, Value),
    Unavailable(String, String),
    Done(usize, Box<Fallible<RefResult>>),
}

struct RemoteCache(Sender<FromWorker>);

impl RefCache for RemoteCache {
    fn get(&self, key: &str) -> Option<Value> {
        let (tx, rx) = channel();
        self.0.send(FromWorker::Get(key.to_string(), tx)).ok()?;
        rx.recv().ok().flatten()
    }
    fn set(&self, key: &str, value: Value) {
        // The caller stops listening only after every worker is done.
        let _ = self.0.send(FromWorker::Set(key.to_string(), value));
    }
}

/// [`verify_entries`] with up to `workers` entries looked up at once, so requests to
/// different indexes overlap. Each index still gets one request at a time, spaced as
/// before. `transport` makes one network connection per worker.
///
/// # Errors
/// Only [`RefsError::Aborted`] (the run was cancelled).
pub fn verify_entries_parallel(
    entries: &[BibEntry],
    opts: &RefsOptions,
    transport: &(dyn Fn() -> Box<dyn HttpGet> + Sync),
    workers: usize,
) -> Fallible<Vec<RefResult>> {
    if opts.offline {
        return Ok(offline_results(entries, opts));
    }
    let mut ctx = start(entries, opts, transport(), Rc::new(SystemClock))?;
    let hosts = ctx.client.hosts();
    let batch = ctx.arxiv_batch.clone();
    let next = AtomicUsize::new(0);
    // Only the plain settings cross to the workers.
    let RefsOptions {
        mailto,
        openalex_key,
        semantic_scholar_key,
        cache,
        cache_max_age_days,
        refresh,
        on_progress,
        timeout_ms,
        sources,
        ignore,
        signal,
        arxiv_interval_ms,
        crossref_interval_ms,
        dblp_sparql_interval_ms,
        retry_delay_ms,
        title_budget_ms,
        on_unavailable,
        ..
    } = opts;
    let cached = cache.is_some();
    let settings = || RefsOptions {
        mailto: mailto.clone(),
        openalex_key: openalex_key.clone(),
        semantic_scholar_key: semantic_scholar_key.clone(),
        cache_max_age_days: *cache_max_age_days,
        refresh: *refresh,
        timeout_ms: *timeout_ms,
        sources: sources.clone(),
        ignore: ignore.clone(),
        signal: signal.clone(),
        arxiv_interval_ms: *arxiv_interval_ms,
        crossref_interval_ms: *crossref_interval_ms,
        dblp_sparql_interval_ms: *dblp_sparql_interval_ms,
        retry_delay_ms: *retry_delay_ms,
        title_budget_ms: *title_budget_ms,
        ..RefsOptions::default()
    };
    let (tx, rx) = channel::<FromWorker>();
    let mut slots: Vec<Option<Fallible<RefResult>>> = entries.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers.clamp(1, entries.len().max(1)) {
            let tx = tx.clone();
            let (hosts, batch, next, settings) = (hosts.clone(), batch.clone(), &next, &settings);
            scope.spawn(move || {
                let mut own = settings();
                if cached {
                    own.cache = Some(Rc::new(RemoteCache(tx.clone())));
                }
                let report = tx.clone();
                own.on_unavailable = Some(Rc::new(move |host: &str, why: &str| {
                    let _ = report.send(FromWorker::Unavailable(host.into(), why.into()));
                }));
                let mut client =
                    HttpClient::new(transport(), Rc::new(SystemClock), &own.http_settings());
                client.set_hosts(hosts);
                let mut ctx = Ctx::new(client, own);
                ctx.arxiv_batch = batch;
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(e) = entries.get(i) else { break };
                    let ignore = ctx.opts.ignore.clone();
                    let result = verify_entry(e, &mut ctx, &ignore);
                    if tx.send(FromWorker::Done(i, Box::new(result))).is_err() {
                        break;
                    }
                }
            });
        }
        // The loop below ends when the last worker drops its sender.
        drop(tx);
        let mut done = 0;
        for message in rx {
            match message {
                FromWorker::Get(key, reply) => {
                    let _ = reply.send(cache.as_ref().and_then(|c| c.get(&key)));
                }
                FromWorker::Set(key, value) => {
                    if let Some(c) = cache {
                        c.set(&key, value);
                    }
                }
                FromWorker::Unavailable(host, why) => {
                    if let Some(f) = on_unavailable {
                        f(&host, &why);
                    }
                }
                FromWorker::Done(i, result) => {
                    slots[i] = Some(*result);
                    done += 1;
                    if let Some(progress) = on_progress {
                        progress(done, entries.len());
                    }
                }
            }
        }
    });
    let mut results = Vec::with_capacity(entries.len());
    for (e, slot) in entries.iter().zip(slots) {
        let result = slot.ok_or(RefsError::Aborted)??;
        results.push(mark_unproven(e, result, opts));
    }
    attach_retractions(&mut ctx, &mut results)?;
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arxiv_dois_are_lower_case() {
        assert_eq!(arxiv_doi("2401.12345"), "10.48550/arxiv.2401.12345");
        assert_eq!(arxiv_doi("Hep-Th/9901001"), "10.48550/arxiv.hep-th/9901001");
    }
}
