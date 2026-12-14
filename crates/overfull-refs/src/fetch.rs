//! The index fetchers of `packages/core/src/refs/sources/*.ts`: the request URLs and the
//! calls through [`HttpClient`], reading the answers with the record readers of
//! `clients.rs`, `sources.rs` and `sparql.rs`.

use crate::clients::{from_dblp, from_europe_pmc, parse_acl_bib, parse_arxiv_feed, sparql_words};
use crate::http::{
    Fallible, HttpClient, RefsError, RequestOptions, SourceUnavailable, get_json, list_in,
    unexpected_data,
};
use crate::ids::{trim, utf16_len};
use crate::normalize::{normalize_title, title_similarity};
use crate::sources::{from_csl, from_open_alex, from_semantic_scholar};
use crate::sparql::{
    details_from_rows, details_query, sparql_rows, sparql_url, word_hits, word_search_query,
};
use crate::types::WorkRecord;
use serde_json::Value;
use std::collections::HashMap;
use url::form_urlencoded::Serializer;

const CSL: &str = "application/vnd.citationstyles.csl+json";
const BIBTEX: &str = "application/x-bibtex";
const JSON: &str = "application/json";

fn params(pairs: &[(&str, &str)]) -> String {
    let mut s = Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

/// `encodeURIComponent`.
#[must_use]
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `/^\s*@/`.
fn starts_with_at(body: &str) -> bool {
    body.trim_start_matches(crate::ids::is_js_space)
        .starts_with('@')
}

fn doi_url(doi: &str) -> String {
    format!(
        "https://doi.org/{}",
        encode_uri_component(doi)
            .replace("%2F", "/")
            .replace("%2f", "/")
    )
}

// ---- doi.org ----

/// What doi.org says about a DOI.
#[derive(Debug, Clone, PartialEq)]
pub enum DoiResolution {
    Found(WorkRecord),
    /// doi.org says the DOI does not exist.
    Missing,
    /// The DOI exists but its registration agency gives no machine-readable metadata.
    NoMetadata,
}

/// Resolves a DOI through doi.org content negotiation (CSL JSON).
///
/// # Errors
/// [`RefsError`] when doi.org cannot answer.
pub fn resolve_doi(client: &mut HttpClient, doi: &str) -> Fallible<DoiResolution> {
    let res = client.get(&doi_url(doi), CSL, &[], RequestOptions::default())?;
    if res.status == 404 || res.status == 410 {
        return Ok(DoiResolution::Missing);
    }
    if res.status == 406 || res.status == 204 {
        return Ok(DoiResolution::NoMetadata);
    }
    if !(200..300).contains(&res.status) {
        return Err(RefsError::Unavailable(SourceUnavailable::new(
            "doi.org",
            format!("doi.org answered HTTP {}", res.status),
        )));
    }
    let Ok(item) = serde_json::from_str::<Value>(&res.body) else {
        return Ok(DoiResolution::NoMetadata);
    };
    if !item.is_object() {
        return Ok(DoiResolution::NoMetadata);
    }
    let Some(mut record) = from_csl(&item, "doi.org") else {
        return Ok(DoiResolution::NoMetadata);
    };
    if record.doi.as_deref().is_none_or(str::is_empty) {
        record.doi = Some(doi.to_string());
    }
    Ok(DoiResolution::Found(record))
}

/// BibTeX for a DOI from doi.org, or `None` when unavailable.
///
/// # Errors
/// Only [`RefsError::Aborted`].
pub fn fetch_doi_bibtex(client: &mut HttpClient, doi: &str) -> Fallible<Option<String>> {
    match client.get(&doi_url(doi), BIBTEX, &[], RequestOptions::default()) {
        Ok(res) => Ok((res.status == 200 && starts_with_at(&res.body)).then_some(res.body)),
        Err(RefsError::Unavailable(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

// ---- CrossRef ----

const CROSSREF_HOST: &str = "api.crossref.org";
const CROSSREF_SELECT: &str = "DOI,URL,type,title,subtitle,author,issued,published-print,published-online,container-title,is-referenced-by-count";

/// A CrossRef title query.
#[derive(Debug, Clone, Default)]
pub struct TitleQuery {
    pub title: String,
    pub first_author: Option<String>,
    pub year: Option<f64>,
    /// Surnames to search the author field for, apart from the title.
    pub authors: Vec<String>,
}

fn truthy_year(year: Option<f64>) -> Option<f64> {
    year.filter(|y| *y != 0.0 && !y.is_nan())
}

fn crossref_search_url(q: &TitleQuery, mailto: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !q.title.is_empty() {
        parts.push(q.title.clone());
    }
    if let Some(a) = q.first_author.as_deref().filter(|a| !a.is_empty()) {
        parts.push(a.to_string());
    }
    if let Some(y) = truthy_year(q.year) {
        parts.push(crate::jsnum::js_string(y));
    }
    let text = parts.join(" ");
    let rows = if q.authors.is_empty() { "5" } else { "10" };
    let mut pairs: Vec<(&str, &str)> = vec![
        ("query.bibliographic", &text),
        ("rows", rows),
        ("select", CROSSREF_SELECT),
    ];
    let authors = q.authors.join(" ");
    if !q.authors.is_empty() {
        pairs.push(("query.author", &authors));
    }
    if let Some(m) = mailto.filter(|m| !m.is_empty()) {
        pairs.push(("mailto", m));
    }
    format!("https://api.crossref.org/works?{}", params(&pairs))
}

/// A record reader that throws on a `null` item (a `TypeError` in the TypeScript).
fn read_items<F>(host: &str, items: &[Value], read: F) -> Fallible<Vec<WorkRecord>>
where
    F: Fn(&Value) -> Option<WorkRecord>,
{
    let mut out = Vec::new();
    for item in items {
        if item.is_null() {
            return Err(unexpected_data(host));
        }
        out.extend(read(item));
    }
    Ok(out)
}

/// CrossRef bibliographic search; up to 5 candidates (10 with `authors`).
///
/// # Errors
/// [`RefsError`] when CrossRef cannot answer.
pub fn crossref_search(
    client: &mut HttpClient,
    q: &TitleQuery,
    mailto: Option<&str>,
) -> Fallible<Vec<WorkRecord>> {
    let (_, data) = get_json(client, &crossref_search_url(q, mailto), JSON, &[])?;
    let Some(data) = data else {
        return Ok(Vec::new());
    };
    let message = data
        .get("message")
        .filter(|m| m.is_object())
        .ok_or_else(|| unexpected_data(CROSSREF_HOST))?;
    let items = list_in(CROSSREF_HOST, message.get("items"), false)?;
    read_items(CROSSREF_HOST, items, |i| from_csl(i, "crossref"))
}

// ---- OpenAlex ----

const OPENALEX_HOST: &str = "api.openalex.org";
const OPENALEX_SELECT: &str =
    "display_name,title,publication_year,doi,type,cited_by_count,authorships,primary_location";

fn with_credentials<'a>(
    pairs: &mut Vec<(&'a str, &'a str)>,
    api_key: Option<&'a str>,
    mailto: Option<&'a str>,
) {
    if let Some(k) = api_key.filter(|k| !k.is_empty()) {
        pairs.push(("api_key", k));
    }
    if let Some(m) = mailto.filter(|m| !m.is_empty()) {
        pairs.push(("mailto", m));
    }
}

/// OpenAlex search; up to 5 candidates.
///
/// # Errors
/// [`RefsError`] when OpenAlex cannot answer.
pub fn openalex_search(
    client: &mut HttpClient,
    title: &str,
    api_key: Option<&str>,
    mailto: Option<&str>,
) -> Fallible<Vec<WorkRecord>> {
    let mut pairs = vec![("search", title), ("per-page", "5")];
    with_credentials(&mut pairs, api_key, mailto);
    let url = format!("https://{OPENALEX_HOST}/works?{}", params(&pairs));
    let (_, data) = get_json(client, &url, JSON, &[])?;
    let Some(data) = data else {
        return Ok(Vec::new());
    };
    let items = list_in(OPENALEX_HOST, data.get("results"), false)?;
    read_items(OPENALEX_HOST, items, from_open_alex)
}

/// The work with this DOI, or `None` when OpenAlex does not know it.
///
/// # Errors
/// [`RefsError`] when OpenAlex cannot answer.
pub fn openalex_by_doi(
    client: &mut HttpClient,
    doi: &str,
    api_key: Option<&str>,
    mailto: Option<&str>,
) -> Fallible<Option<WorkRecord>> {
    let mut pairs = vec![("select", OPENALEX_SELECT)];
    with_credentials(&mut pairs, api_key, mailto);
    let path = encode_uri_component(doi)
        .replace("%2F", "/")
        .replace("%2f", "/");
    let url = format!(
        "https://{OPENALEX_HOST}/works/doi:{path}?{}",
        params(&pairs)
    );
    let (_, data) = get_json(client, &url, JSON, &[])?;
    Ok(data.and_then(|d| from_open_alex(&d)))
}

// ---- Semantic Scholar ----

/// Semantic Scholar title search; up to 5 candidates.
///
/// # Errors
/// [`RefsError`] when Semantic Scholar cannot answer.
pub fn semantic_scholar_search(
    client: &mut HttpClient,
    title: &str,
    api_key: Option<&str>,
) -> Fallible<Vec<WorkRecord>> {
    let fields = "title,authors,year,venue,externalIds,publicationTypes,journal,citationCount";
    let url = format!(
        "https://api.semanticscholar.org/graph/v1/paper/search?{}",
        params(&[("query", title), ("limit", "5"), ("fields", fields)])
    );
    let headers: Vec<(String, String)> = api_key
        .filter(|k| !k.is_empty())
        .map(|k| vec![("x-api-key".to_string(), k.to_string())])
        .unwrap_or_default();
    let (_, data) = get_json(client, &url, JSON, &headers)?;
    let Some(data) = data else {
        return Ok(Vec::new());
    };
    let host = "api.semanticscholar.org";
    // Semantic Scholar leaves `data` out when nothing matches.
    let items = list_in(host, data.get("data"), true)?;
    read_items(host, items, from_semantic_scholar)
}

// ---- Europe PMC ----

const EPMC_HOST: &str = "www.ebi.ac.uk";

fn europepmc_url(query: &str) -> String {
    format!(
        "https://www.ebi.ac.uk/europepmc/webservices/rest/search?{}",
        params(&[
            ("query", query),
            ("format", "json"),
            ("resultType", "core"),
            ("pageSize", "5"),
        ])
    )
}

fn europepmc_query(client: &mut HttpClient, url: &str) -> Fallible<Vec<WorkRecord>> {
    let (_, data) = get_json(client, url, JSON, &[])?;
    let Some(data) = data else {
        return Ok(Vec::new());
    };
    let list = data
        .get("resultList")
        .filter(|l| l.is_object())
        .ok_or_else(|| unexpected_data(EPMC_HOST))?;
    let items = list_in(EPMC_HOST, list.get("result"), true)?;
    read_items(EPMC_HOST, items, from_europe_pmc)
}

/// The record for a PubMed id, or `None` when Europe PMC has none.
///
/// # Errors
/// [`RefsError`] when Europe PMC cannot answer.
pub fn europepmc_by_pmid(client: &mut HttpClient, pmid: &str) -> Fallible<Option<WorkRecord>> {
    let url = europepmc_url(&format!("EXT_ID:{pmid} AND SRC:MED"));
    Ok(europepmc_query(client, &url)?.into_iter().next())
}

/// The record for a PubMed Central id, or `None` when Europe PMC has none.
///
/// # Errors
/// [`RefsError`] when Europe PMC cannot answer.
pub fn europepmc_by_pmcid(client: &mut HttpClient, pmcid: &str) -> Fallible<Option<WorkRecord>> {
    let url = europepmc_url(&format!("PMCID:{pmcid}"));
    Ok(europepmc_query(client, &url)?.into_iter().next())
}

/// Europe PMC title phrase search; up to 5 candidates. `title` is plain text.
///
/// # Errors
/// [`RefsError`] when Europe PMC cannot answer.
pub fn europepmc_search(client: &mut HttpClient, title: &str) -> Fallible<Vec<WorkRecord>> {
    // Words only: Europe PMC's query syntax treats quotes, brackets and colons specially.
    static NON_WORD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"[^\p{L}\p{N}]+").expect("regex"));
    let spaced = NON_WORD.replace_all(title, " ");
    let words = trim(&spaced);
    let url = europepmc_url(&format!("TITLE:\"{words}\""));
    europepmc_query(client, &url)
}

// ---- ACL Anthology ----

/// The record for an Anthology id, or `None` when the Anthology has no such paper.
///
/// # Errors
/// [`RefsError`] when the Anthology cannot answer.
pub fn acl_by_id(client: &mut HttpClient, id: &str) -> Fallible<Option<WorkRecord>> {
    let url = format!("https://aclanthology.org/{id}.bib");
    let res = client.get(&url, "text/plain", &[], RequestOptions::default())?;
    if res.status == 404 || res.status == 410 {
        return Ok(None);
    }
    if res.status != 200 || !starts_with_at(&res.body) {
        return Err(RefsError::Unavailable(SourceUnavailable::new(
            "aclanthology.org",
            format!(
                "aclanthology.org answered HTTP {} without BibTeX",
                res.status
            ),
        )));
    }
    Ok(parse_acl_bib(&res.body))
}

// ---- arXiv ----

const ARXIV_API: &str = "https://export.arxiv.org/api/query";
/// Most ids asked for in one request.
const ARXIV_BATCH: usize = 50;

fn arxiv_query(
    client: &mut HttpClient,
    url: &str,
    opts: RequestOptions,
) -> Fallible<Vec<WorkRecord>> {
    let res = client.get(url, "application/atom+xml", &[], opts)?;
    if res.status != 200 || !res.body.contains("<feed") {
        return Err(RefsError::Unavailable(SourceUnavailable::new(
            "export.arxiv.org",
            format!(
                "export.arxiv.org answered HTTP {} without an Atom feed",
                res.status
            ),
        )));
    }
    Ok(parse_arxiv_feed(&res.body))
}

/// The record for an arXiv id, or `None` when arXiv has no such paper.
///
/// # Errors
/// [`RefsError`] when arXiv cannot answer.
pub fn arxiv_by_id(client: &mut HttpClient, id: &str) -> Fallible<Option<WorkRecord>> {
    let url = format!(
        "{ARXIV_API}?id_list={}&max_results=1",
        encode_uri_component(id)
    );
    Ok(arxiv_query(client, &url, RequestOptions::default())?
        .into_iter()
        .next())
}

/// `id.replace(/v\d+$/, '').toLowerCase()`.
#[must_use]
pub fn bare_arxiv_id(id: &str) -> String {
    let digits = id.trim_end_matches(|c: char| c.is_ascii_digit());
    let stripped = if digits.len() < id.len() {
        digits.strip_suffix('v').unwrap_or(id)
    } else {
        id
    };
    stripped.to_lowercase()
}

/// The records for many arXiv ids in as few requests as possible, keyed by id without
/// version. Ids arXiv did not return are left out.
///
/// # Errors
/// [`RefsError`] when a batch request fails.
pub fn arxiv_by_ids(
    client: &mut HttpClient,
    ids: &[String],
) -> Fallible<HashMap<String, WorkRecord>> {
    let mut found = HashMap::new();
    for chunk in ids.chunks(ARXIV_BATCH) {
        let list: Vec<String> = chunk.iter().map(|i| encode_uri_component(i)).collect();
        let url = format!(
            "{ARXIV_API}?id_list={}&max_results={}",
            list.join(","),
            chunk.len()
        );
        // Waited for as long as asking for the ids one by one would take, at most a minute.
        let opts = RequestOptions {
            timeout_ms: Some(60_000.min(3000 * chunk.len() as u64)),
            best_effort: true,
        };
        for record in arxiv_query(client, &url, opts)? {
            if let Some(id) = &record.arxiv_id {
                found.insert(bare_arxiv_id(id), record);
            }
        }
    }
    Ok(found)
}

/// arXiv title phrase search; up to 5 candidates. `title` is plain text.
///
/// # Errors
/// [`RefsError`] when arXiv cannot answer.
pub fn arxiv_search(client: &mut HttpClient, title: &str) -> Fallible<Vec<WorkRecord>> {
    let phrase = normalize_title(title, false);
    let query = format!("ti:\"{phrase}\"");
    let url = format!(
        "{ARXIV_API}?{}",
        params(&[("search_query", &query), ("max_results", "5")])
    );
    arxiv_query(client, &url, RequestOptions::default())
}

// ---- dblp ----

const DBLP_SEARCH_HOST: &str = "dblp.org";
const SPARQL_HOST: &str = "sparql.dblp.org";
const SPARQL_ACCEPT: &str = "application/sparql-results+json";
const MAX_HITS: usize = 5;
const FIRST_WORDS: usize = 6;
const RETRY_WORDS: usize = 3;
const MIN_SIMILARITY: f64 = 0.5;

fn dblp_search_api(client: &mut HttpClient, title: &str) -> Fallible<Vec<WorkRecord>> {
    let url = format!(
        "https://{DBLP_SEARCH_HOST}/search/publ/api?{}",
        params(&[("q", title), ("format", "json"), ("h", "5")])
    );
    let (_, data) = get_json(client, &url, JSON, &[])?;
    let Some(data) = data else {
        return Ok(Vec::new());
    };
    let hits = data
        .get("result")
        .filter(|r| r.is_object())
        .and_then(|r| r.get("hits"))
        .filter(|h| h.is_object())
        .ok_or_else(|| unexpected_data(DBLP_SEARCH_HOST))?;
    // dblp leaves `hit` out when nothing matches.
    let items = list_in(DBLP_SEARCH_HOST, hits.get("hit"), true)?;
    let mut out = Vec::new();
    for h in items {
        if h.is_null() {
            return Err(unexpected_data(DBLP_SEARCH_HOST));
        }
        if let Some(info) = h.get("info").filter(|i| !is_falsy(i)) {
            out.extend(from_dblp(info));
        }
    }
    Ok(out)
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

fn sparql(client: &mut HttpClient, query: &str) -> Fallible<Vec<Value>> {
    let url = sparql_url(query);
    let headers = [(
        "User-Agent".to_string(),
        "overfull (github.com/Amet13/overfull)".to_string(),
    )];
    let (_, data) = get_json(client, &url, SPARQL_ACCEPT, &headers)?;
    let Some(data) = data else {
        return Err(RefsError::Unavailable(SourceUnavailable::new(
            SPARQL_HOST,
            format!("{SPARQL_HOST} answered HTTP 404"),
        )));
    };
    sparql_rows(&data)
        .map_err(|message| RefsError::Unavailable(SourceUnavailable::new(SPARQL_HOST, message)))
}

fn word_search(
    client: &mut HttpClient,
    words: &[String],
    length: f64,
) -> Fallible<Vec<(String, String)>> {
    Ok(word_hits(&sparql(
        client,
        &word_search_query(words, length),
    )?))
}

/// `a.localeCompare(b)` for the text of IRIs: the order of ICU's root collation for ASCII
/// (punctuation, then digits, then letters ignoring case, lower case first on a tie).
#[must_use]
pub fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    fn primary(c: char) -> (u8, u32) {
        if let Some(i) = PUNCT.find(c) {
            (1, u32::try_from(i).unwrap_or(0))
        } else if c.is_ascii_digit() {
            (2, u32::from(c))
        } else if c.is_ascii_alphabetic() {
            (3, u32::from(c.to_ascii_lowercase()))
        } else {
            (4, u32::from(c))
        }
    }
    let by_primary = a.chars().map(primary).cmp(b.chars().map(primary));
    if by_primary.is_ne() {
        return by_primary;
    }
    // Lower case before upper case at the first difference.
    for (x, y) in a.chars().zip(b.chars()) {
        if x != y {
            return if x.is_ascii_lowercase() {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
    }
    std::cmp::Ordering::Equal
}

/// Title search through SPARQL, in two steps: a word search for candidate titles, then the
/// details of the best few.
fn sparql_search(client: &mut HttpClient, title: &str) -> Fallible<Vec<WorkRecord>> {
    let words = sparql_words(title);
    if words.is_empty() {
        return Ok(Vec::new());
    }
    // dblp's titles end with a full stop.
    #[allow(clippy::cast_precision_loss)]
    let length = (utf16_len(trim(title)) + 1) as f64;
    let mut hits = word_search(client, &words[..FIRST_WORDS.min(words.len())], length)?;
    // One word spelled differently from dblp's finds nothing: try again with the three
    // most distinctive words alone.
    if hits.is_empty() && words.len() > RETRY_WORDS {
        hits = word_search(client, &words[..RETRY_WORDS], length)?;
    }
    // `new Map(hits)`: a later title for the same IRI replaces the earlier one.
    let mut unique: Vec<(String, String)> = Vec::new();
    for (iri, t) in hits {
        match unique.iter_mut().find(|(i, _)| *i == iri) {
            Some(slot) => slot.1 = t,
            None => unique.push((iri, t)),
        }
    }
    let mut best: Vec<(String, f64)> = unique
        .into_iter()
        .map(|(iri, t)| {
            let sim = title_similarity(title, &t);
            (iri, sim)
        })
        .filter(|(_, sim)| *sim >= MIN_SIMILARITY)
        .collect();
    best.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| locale_compare(&a.0, &b.0))
    });
    best.truncate(MAX_HITS);
    if best.is_empty() {
        return Ok(Vec::new());
    }
    let iris: Vec<String> = best.into_iter().map(|(iri, _)| iri).collect();
    let rows = sparql(client, &details_query(&iris))?;
    Ok(details_from_rows(&rows, &iris))
}

fn dblp_fallback(client: &mut HttpClient, title: &str, why: &str) -> Fallible<Vec<WorkRecord>> {
    match sparql_search(client, title) {
        Err(RefsError::Unavailable(e)) => Err(RefsError::Unavailable(SourceUnavailable::new(
            SPARQL_HOST,
            format!("{why}; {}", e.message),
        ))),
        other => other,
    }
}

/// dblp publication search; up to 5 candidates. The search API is asked first; when it
/// cannot answer (a bot wall, or down), dblp's SPARQL service is asked instead.
///
/// # Errors
/// [`RefsError`] when neither can answer.
pub fn dblp_search(client: &mut HttpClient, title: &str) -> Fallible<Vec<WorkRecord>> {
    if let Some(down) = client.down_reason(DBLP_SEARCH_HOST).map(str::to_string) {
        return dblp_fallback(client, title, &down);
    }
    match dblp_search_api(client, title) {
        Err(RefsError::Unavailable(e)) if e.host == DBLP_SEARCH_HOST => {
            dblp_fallback(client, title, &e.message)
        }
        other => other,
    }
}
