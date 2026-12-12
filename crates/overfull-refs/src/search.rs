//! Cached lookups and the title search across the indexes (`refs/search.ts`).
//!
//! The indexes of one wave are asked one after the other here and their answers visited
//! afterwards in source order, which is what the TypeScript's concurrent wave amounts to:
//! every source of the wave is asked before any answer is read.

use crate::cache::{arxiv_cache_key, doi_cache_key, is_fresh, title_cache_key};
use crate::fetch::{
    DoiResolution, TitleQuery, acl_by_id, arxiv_by_id, arxiv_by_ids, arxiv_search, bare_arxiv_id,
    crossref_search, dblp_search, europepmc_by_pmcid, europepmc_by_pmid, europepmc_search,
    openalex_by_doi, openalex_search, resolve_doi, semantic_scholar_search,
};
use crate::http::{Fallible, HttpClient, RefsError, failure_reason};
use crate::normalize::{fold_name, normalize_title};
use crate::options::{RefsOptions, SearchOutcome, cached, ms_value};
use crate::types::WorkRecord;
use crate::verdict::SourceFailure;
use overfull_bib::tex_to_plain;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// Most sources that answer a title search for one entry before the fallbacks stop.
const MAX_TITLE_ANSWERS: usize = 3;

/// The state of one run: the client, the options and what the lookups gathered.
pub struct Ctx {
    pub client: HttpClient,
    pub opts: RefsOptions,
    /// What `lookup` reached so far (for `RefsOptions.on_search`).
    pub outcome: Option<SearchOutcome>,
    /// Epoch ms after which title searches stop asking further sources.
    pub deadline: Option<f64>,
    /// arXiv records fetched ahead in one batch, by id without version.
    pub arxiv_batch: Option<HashMap<String, WorkRecord>>,
}

impl Ctx {
    #[must_use]
    pub fn new(client: HttpClient, opts: RefsOptions) -> Self {
        Ctx {
            client,
            opts,
            outcome: None,
            deadline: None,
            arxiv_batch: None,
        }
    }

    /// `Date.now()`.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.client.clock().now_ms()
    }

    #[must_use]
    pub fn aborted(&self) -> bool {
        self.client.aborted()
    }

    /// True when the time budget of the lookup is used up.
    #[must_use]
    pub fn past_deadline(&self) -> bool {
        self.deadline.is_some_and(|d| self.now() > d)
    }

    /// `sourceAllowed`.
    #[must_use]
    pub fn allows(&self, source: &str) -> bool {
        self.opts.allows(source)
    }
}

fn record_value(record: &WorkRecord) -> Value {
    serde_json::to_value(record).expect("a record is JSON")
}

fn record_from(value: Option<&Value>) -> Option<WorkRecord> {
    value
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

fn no_record(v: &Value) -> bool {
    v.get("record").is_none_or(is_falsy)
}

fn is_falsy(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n == 0.0),
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// Fetches the arXiv records of many entries in one request, for the ids without a usable
/// cache entry. Best effort: when the batch fails or returns nothing, every id is looked up
/// on its own as before.
///
/// # Errors
/// Only [`RefsError::Aborted`].
pub fn prefetch_arxiv(ctx: &mut Ctx, ids: &[String]) -> Fallible<()> {
    if !ctx.allows("arxiv") {
        return Ok(());
    }
    let max_age = ctx.opts.max_age();
    let now = ctx.now();
    let mut wanted: Vec<String> = Vec::new();
    let mut seen: Vec<&String> = Vec::new();
    for id in ids {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let hit = if ctx.opts.refresh {
            None
        } else {
            ctx.opts
                .cache
                .as_ref()
                .and_then(|c| c.get(&arxiv_cache_key(id)))
        };
        let usable = match &hit {
            Some(Value::Object(stored)) => is_fresh(
                stored.get("cachedAt").and_then(Value::as_f64),
                stored.get("record").is_none_or(is_falsy),
                max_age,
                now,
            ),
            _ => false,
        };
        if !usable {
            wanted.push(id.clone());
        }
    }
    if wanted.len() < 2 {
        return Ok(());
    }
    match arxiv_by_ids(&mut ctx.client, &wanted) {
        Ok(batch) => ctx.arxiv_batch = Some(batch),
        Err(e) => {
            if ctx.aborted() {
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Resolves a DOI (cached).
///
/// # Errors
/// [`RefsError`] when doi.org cannot answer.
pub fn resolve_doi_cached(ctx: &mut Ctx, doi: &str) -> Fallible<DoiResolution> {
    let clock = ctx.client.clock().clone();
    let value = cached(
        &ctx.opts,
        &clock,
        &doi_cache_key(doi),
        |v| v.get("kind").and_then(Value::as_str) != Some("found"),
        || {
            Ok(match resolve_doi(&mut ctx.client, doi)? {
                DoiResolution::Found(record) => {
                    json!({"kind": "found", "record": record_value(&record)})
                }
                DoiResolution::Missing => json!({"kind": "missing"}),
                DoiResolution::NoMetadata => json!({"kind": "no-metadata"}),
            })
        },
    )?;
    Ok(match value.get("kind").and_then(Value::as_str) {
        Some("found") => {
            record_from(value.get("record")).map_or(DoiResolution::NoMetadata, DoiResolution::Found)
        }
        Some("missing") => DoiResolution::Missing,
        _ => DoiResolution::NoMetadata,
    })
}

fn record_cached(
    ctx: &mut Ctx,
    key: &str,
    compute: impl FnOnce(&mut Ctx) -> Fallible<Option<WorkRecord>>,
) -> Fallible<Option<WorkRecord>> {
    // `cached` borrows the options and the clock; the computation needs the whole context.
    let clock = ctx.client.clock().clone();
    let opts = ctx.opts.clone();
    let value = cached(&opts, &clock, key, no_record, || {
        let record = compute(ctx)?;
        Ok(json!({"record": record.as_ref().map(record_value)}))
    })?;
    Ok(record_from(value.get("record")))
}

/// The arXiv record by id (cached); `None` when arXiv has no such paper.
///
/// # Errors
/// [`RefsError`] when arXiv cannot answer.
pub fn arxiv_by_id_cached(ctx: &mut Ctx, id: &str) -> Fallible<Option<WorkRecord>> {
    record_cached(ctx, &arxiv_cache_key(id), |ctx| {
        if let Some(r) = ctx
            .arxiv_batch
            .as_ref()
            .and_then(|b| b.get(&bare_arxiv_id(id)))
        {
            return Ok(Some(r.clone()));
        }
        arxiv_by_id(&mut ctx.client, id)
    })
}

/// The record of one version of an arXiv paper (cached apart from the newest version).
///
/// # Errors
/// [`RefsError`] when arXiv cannot answer.
pub fn arxiv_version_cached(ctx: &mut Ctx, id: &str, version: f64) -> Fallible<Option<WorkRecord>> {
    let v = crate::jsnum::js_string(version);
    let key = format!("{}v{v}", arxiv_cache_key(id));
    record_cached(ctx, &key, |ctx| {
        let record = arxiv_by_id(&mut ctx.client, &format!("{id}v{v}"))?;
        Ok(record.map(|mut r| {
            r.arxiv_version = Some(version);
            r
        }))
    })
}

/// The OpenAlex record for a DOI (cached); `None` when OpenAlex does not know it.
///
/// # Errors
/// [`RefsError`] when OpenAlex cannot answer.
pub fn openalex_by_doi_cached(ctx: &mut Ctx, doi: &str) -> Fallible<Option<WorkRecord>> {
    record_cached(ctx, &format!("openalex:{}", doi_cache_key(doi)), |ctx| {
        let key = ctx.opts.openalex_key.clone();
        let mailto = ctx.opts.mailto.clone();
        openalex_by_doi(&mut ctx.client, doi, key.as_deref(), mailto.as_deref())
    })
}

/// An ACL Anthology paper by id (cached).
///
/// # Errors
/// [`RefsError`] when the Anthology cannot answer.
pub fn acl_by_id_cached(ctx: &mut Ctx, id: &str) -> Fallible<Option<WorkRecord>> {
    record_cached(ctx, &format!("acl:{id}"), |ctx| {
        acl_by_id(&mut ctx.client, id)
    })
}

/// A Europe PMC id: a PubMed id or a PubMed Central id.
#[derive(Debug, Clone, Copy)]
pub enum EpmcId<'a> {
    Pmid(&'a str),
    Pmcid(&'a str),
}

/// A Europe PMC record by PubMed id or PubMed Central id (cached).
///
/// # Errors
/// [`RefsError`] when Europe PMC cannot answer.
pub fn europepmc_by_id_cached(ctx: &mut Ctx, id: EpmcId<'_>) -> Fallible<Option<WorkRecord>> {
    let key = match id {
        EpmcId::Pmid(p) => format!("pmid:{p}"),
        EpmcId::Pmcid(p) => format!("pmcid:{p}"),
    };
    record_cached(ctx, &key, |ctx| match id {
        EpmcId::Pmid(p) => europepmc_by_pmid(&mut ctx.client, p),
        EpmcId::Pmcid(p) => europepmc_by_pmcid(&mut ctx.client, p),
    })
}

/// What a title search looks for.
#[derive(Debug, Clone, Default)]
pub struct TitleSearch {
    /// As written: TeX for bib titles, plain text for user queries.
    pub title: String,
    pub is_tex: bool,
    pub first_author: Option<String>,
    pub year: Option<f64>,
    /// A user-supplied author hint narrows results.
    pub hinted: bool,
    /// Indexes not to ask.
    pub skip: Vec<String>,
}

fn run_title_source(
    client: &mut HttpClient,
    opts: &RefsOptions,
    source: &str,
    q: &TitleSearch,
    plain: &str,
) -> Fallible<Vec<WorkRecord>> {
    let mailto = opts.mailto.as_deref();
    match source {
        "crossref" => {
            let query = TitleQuery {
                title: plain.to_string(),
                first_author: q.first_author.clone().filter(|a| !a.is_empty()),
                year: q.year,
                authors: Vec::new(),
            };
            crossref_search(client, &query, mailto)
        }
        "dblp" => dblp_search(client, plain),
        "arxiv" => arxiv_search(client, plain),
        "openalex" => openalex_search(client, plain, opts.openalex_key.as_deref(), mailto),
        "semanticscholar" => {
            semantic_scholar_search(client, plain, opts.semantic_scholar_key.as_deref())
        }
        _ => europepmc_search(client, plain),
    }
}

fn plain_title(q: &TitleSearch) -> String {
    if q.is_tex {
        tex_to_plain(&q.title)
    } else {
        q.title.clone()
    }
}

fn title_sources(ctx: &Ctx, q: &TitleSearch) -> Vec<&'static str> {
    let mut list = vec!["crossref", "dblp", "arxiv"];
    if ctx
        .opts
        .openalex_key
        .as_deref()
        .is_some_and(|k| !k.is_empty())
    {
        list.push("openalex");
    }
    list.into_iter()
        .filter(|s| ctx.allows(s) && !q.skip.iter().any(|k| k == s))
        .collect()
}

/// One source's answer, cached with the other sources' answers for the same title.
fn search_one(
    ctx: &mut Ctx,
    cache_key: &str,
    source: &str,
    q: &TitleSearch,
    plain: &str,
) -> Fallible<Vec<WorkRecord>> {
    search_one_with(ctx, cache_key, source, &mut |client, opts| {
        run_title_source(client, opts, source, q, plain)
    })
}

/// CrossRef records with this title whose author field matches any of `surnames`: one
/// targeted query, cached like a title search.
///
/// # Errors
/// [`RefsError`] when CrossRef cannot answer.
pub fn crossref_author_search(
    ctx: &mut Ctx,
    title: &str,
    surnames: &[String],
) -> Fallible<Vec<WorkRecord>> {
    let plain = tex_to_plain(title);
    let key = format!(
        "{}|authors:{}",
        title_cache_key(title, None, true),
        surnames.join(" ")
    );
    let authors = surnames.to_vec();
    search_one_with(ctx, &key, "crossref", &mut |client, opts| {
        crossref_search(
            client,
            &TitleQuery {
                title: plain.clone(),
                first_author: None,
                year: None,
                authors: authors.clone(),
            },
            opts.mailto.as_deref(),
        )
    })
}

fn search_one_with(
    ctx: &mut Ctx,
    cache_key: &str,
    source: &str,
    run: &mut dyn FnMut(&mut HttpClient, &RefsOptions) -> Fallible<Vec<WorkRecord>>,
) -> Fallible<Vec<WorkRecord>> {
    let cache = ctx.opts.cache.clone();
    let hit = if ctx.opts.refresh {
        None
    } else {
        cache.as_ref().and_then(|c| c.get(cache_key))
    };
    if let Some(Value::Array(stored)) = hit.as_ref().and_then(|h| h.get(source)) {
        let at = hit
            .as_ref()
            .and_then(|h| h.get("cachedAt"))
            .and_then(|c| c.get(source))
            .and_then(Value::as_f64);
        if is_fresh(at, stored.is_empty(), ctx.opts.max_age(), ctx.now()) {
            let records: Option<Vec<WorkRecord>> = stored
                .iter()
                .map(|r| serde_json::from_value(r.clone()).ok())
                .collect();
            if let Some(records) = records {
                return Ok(records);
            }
        }
    }
    let records = run(&mut ctx.client, &ctx.opts)?;
    if let Some(cache) = cache {
        let mut latest: Map<String, Value> = match cache.get(cache_key) {
            Some(Value::Object(o)) => o,
            _ => Map::new(),
        };
        let mut at: Map<String, Value> = match latest.get("cachedAt") {
            Some(Value::Object(o)) => o.clone(),
            _ => Map::new(),
        };
        at.insert(source.to_string(), ms_value(ctx.now()));
        latest.insert(
            source.to_string(),
            Value::Array(records.iter().map(record_value).collect()),
        );
        latest.insert("cachedAt".to_string(), Value::Object(at));
        cache.set(cache_key, Value::Object(latest));
    }
    Ok(records)
}

enum Answer {
    Records(Vec<WorkRecord>),
    Skipped(String),
    Failed(RefsError),
}

/// Searches CrossRef, then dblp, then arXiv (and OpenAlex with a key), each wave only when
/// the earlier ones did not settle the entry. `visit` sees each source's candidates in
/// source order and returns true to stop early.
///
/// # Errors
/// Only [`RefsError::Aborted`].
pub fn title_search(
    ctx: &mut Ctx,
    q: &TitleSearch,
    visit: &mut dyn FnMut(&[WorkRecord], &str) -> bool,
) -> Fallible<SearchOutcome> {
    let mut outcome = SearchOutcome::default();
    // A title with no letter or digit has nothing to search for.
    if normalize_title(&q.title, q.is_tex).is_empty() {
        return Ok(outcome);
    }
    // CrossRef is asked with the first author, so the author is part of the key.
    let author = q
        .first_author
        .as_deref()
        .filter(|a| !a.is_empty())
        .map(fold_name)
        .unwrap_or_default();
    let mut cache_key = title_cache_key(&q.title, q.year, q.is_tex);
    if !author.is_empty() {
        cache_key.push_str(&format!("|author:{author}"));
    }
    let plain = plain_title(q);
    let sources = title_sources(ctx, q);
    let waves: Vec<Vec<&str>> = vec![
        sources
            .iter()
            .copied()
            .filter(|s| *s == "crossref")
            .collect(),
        sources.iter().copied().filter(|s| *s == "dblp").collect(),
        sources
            .iter()
            .copied()
            .filter(|s| *s != "crossref" && *s != "dblp")
            .collect(),
    ]
    .into_iter()
    .filter(|w: &Vec<&str>| !w.is_empty())
    .collect();
    for wave in waves {
        let over = ctx.past_deadline();
        let answers: Vec<(&str, Answer)> = wave
            .iter()
            .map(|source| {
                if over {
                    return (
                        *source,
                        Answer::Skipped(format!("{source} not asked: lookup time budget used up")),
                    );
                }
                match search_one(ctx, &cache_key, source, q, &plain) {
                    Ok(records) => (*source, Answer::Records(records)),
                    Err(e) => (*source, Answer::Failed(e)),
                }
            })
            .collect();
        for (source, answer) in answers {
            match answer {
                Answer::Records(records) => {
                    outcome.searched.push(source.to_string());
                    if visit(&records, source) {
                        return Ok(outcome);
                    }
                }
                Answer::Skipped(reason) => outcome.failures.push(SourceFailure {
                    source: source.to_string(),
                    reason,
                }),
                Answer::Failed(err) => {
                    if ctx.aborted() || err == RefsError::Aborted {
                        return Err(err);
                    }
                    outcome.failures.push(SourceFailure {
                        source: source.to_string(),
                        reason: failure_reason(&err),
                    });
                }
            }
        }
    }
    // Keyless fallback: when dblp could not answer and no OpenAlex key is configured, ask
    // OpenAlex without a key.
    if !ctx.past_deadline()
        && ctx.opts.openalex_key.as_deref().is_none_or(str::is_empty)
        && ctx.allows("openalex")
        && !outcome.searched.iter().any(|s| s == "dblp")
    {
        let mailto = ctx.opts.mailto.clone();
        let result = search_one_with(ctx, &cache_key, "openalex", &mut |client, _| {
            openalex_search(client, &plain, None, mailto.as_deref())
        });
        match result {
            Ok(records) => {
                outcome.searched.push("openalex".to_string());
                if visit(&records, "openalex") {
                    return Ok(outcome);
                }
            }
            Err(err) => {
                if ctx.aborted() || err == RefsError::Aborted {
                    return Err(err);
                }
                outcome.failures.push(SourceFailure {
                    source: "openalex".to_string(),
                    reason: failure_reason(&err),
                });
            }
        }
    }
    // Fallbacks, one at a time and only while fewer than MAX_TITLE_ANSWERS sources have
    // answered. Semantic Scholar first, then Europe PMC.
    for source in ["semanticscholar", "europepmc"] {
        if outcome.searched.len() >= MAX_TITLE_ANSWERS || ctx.past_deadline() {
            break;
        }
        if !ctx.allows(source) {
            continue;
        }
        match search_one(ctx, &cache_key, source, q, &plain) {
            Ok(records) => {
                outcome.searched.push(source.to_string());
                if visit(&records, source) {
                    return Ok(outcome);
                }
            }
            Err(err) => {
                if ctx.aborted() || err == RefsError::Aborted {
                    return Err(err);
                }
                // These two are extras: their failure is not reported as a reason for `error`.
            }
        }
    }
    Ok(outcome)
}
