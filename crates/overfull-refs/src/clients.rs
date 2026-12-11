//! The record readers of the other index clients: the arXiv Atom feed
//! (`sources/arxiv.ts`), Europe PMC (`sources/europepmc.ts`), dblp's search hits and the
//! word list of its SPARQL fallback (`sources/dblp.ts`) and the ACL Anthology BibTeX
//! (`sources/acl.ts`). They take the answer text or parsed JSON and give `WorkRecord`s; the
//! HTTP calls stay outside. JavaScript's `\s`, `\b`, UTF-16 slices and `Number(...)` are
//! kept.

use crate::ids::{is_js_space, parse_arxiv_id, re, trim};
use crate::normalize::{decode_numeric_entities, strip_cdata};
use crate::sources::{js_number, nonempty};
use crate::types::{RecordAuthor, WorkRecord};
use overfull_bib::{parse_bib, parse_names, tex_to_plain};
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

fn blank(source: &str, title: String) -> WorkRecord {
    WorkRecord {
        source: source.to_string(),
        title,
        authors: Vec::new(),
        years: Vec::new(),
        venue: None,
        doi: None,
        url: None,
        kind: None,
        arxiv_id: None,
        arxiv_version: None,
        citations: None,
    }
}

/// `.replace(/\s+/g, ' ')`.
fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_js_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// `[...new Set(years)]`.
fn dedupe(years: Vec<f64>) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for y in years {
        if !out.contains(&y) {
            out.push(y);
        }
    }
    out
}

/// The first `n` UTF-16 units of `s` as text, or `None` when the cut splits a surrogate
/// pair (the JavaScript string then holds a lone surrogate, which is no number).
fn slice_units(s: &str, n: usize) -> Option<&str> {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        let next = units + c.len_utf16();
        if next > n {
            return if units == n { Some(&s[..i]) } else { None };
        }
        units = next;
    }
    Some(s)
}

/// `Number(date?.slice(0, 4))` kept when it is an integer above 1990.
fn year_from(date: Option<&str>) -> Option<f64> {
    let head = slice_units(date?, 4)?;
    let y = js_number(&Value::String(head.to_string()))?;
    (y.fract() == 0.0 && y > 1990.0).then_some(y)
}

// ---------------------------------------------------------------------------------------
// arXiv

static XML_ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"&(amp|lt|gt|quot|apos);"));
static ENTRY: LazyLock<Regex> = LazyLock::new(|| re(r"<entry(?-u:\b)[^>]*>((?s:.*?))</entry>"));
static AUTHOR: LazyLock<Regex> = LazyLock::new(|| re(r"<author(?-u:\b)[^>]*>((?s:.*?))</author>"));
static ABS_URL: LazyLock<Regex> = LazyLock::new(|| re(r"^https?://arxiv\.org/abs/"));
static VERSION: LazyLock<Regex> = LazyLock::new(|| re(r"v([0-9]+)$"));
static TAGS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        "id",
        "title",
        "published",
        "updated",
        "name",
        "arxiv:doi",
        "arxiv:journal_ref",
    ]
    .iter()
    .map(|n| (*n, re(&format!("<{n}(?-u:\\b)[^>]*>((?s:.*?))</{n}>"))))
    .collect()
});

fn xml_text(s: &str) -> String {
    let decoded = decode_numeric_entities(&strip_cdata(s));
    let named = XML_ENTITY.replace_all(&decoded, |m: &regex::Captures| {
        match &m[1] {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            _ => "'",
        }
        .to_string()
    });
    trim(&collapse_spaces(&named)).to_string()
}

fn tag(xml: &str, name: &str) -> Option<String> {
    let (_, pattern) = TAGS.iter().find(|(n, _)| *n == name)?;
    pattern.captures(xml).map(|m| xml_text(&m[1]))
}

/// Parses an arXiv Atom feed with plain string matching (`parseArxivFeed`).
pub fn parse_arxiv_feed(xml: &str) -> Vec<WorkRecord> {
    let mut records = Vec::new();
    for m in ENTRY.captures_iter(xml) {
        let entry = &m[1];
        let id_url = tag(entry, "id").unwrap_or_default();
        let Some(title) = tag(entry, "title").filter(|t| !t.is_empty()) else {
            continue;
        };
        if id_url.contains("/api/errors") {
            continue;
        }
        let arxiv_id = parse_arxiv_id(&ABS_URL.replace(&id_url, ""));
        let authors: Vec<RecordAuthor> = AUTHOR
            .captures_iter(entry)
            .filter_map(|a| {
                let name = tag(&a[1], "name").unwrap_or_default();
                parse_names(Some(name.as_str()))
                    .into_iter()
                    .next()
                    .map(|n| RecordAuthor {
                        given: (!n.given.is_empty()).then_some(n.given),
                        family: n.family,
                    })
            })
            .collect();
        let years = dedupe(
            [
                year_from(tag(entry, "published").as_deref()),
                year_from(tag(entry, "updated").as_deref()),
            ]
            .into_iter()
            .flatten()
            .collect(),
        );
        let mut record = blank("arxiv", title);
        record.authors = authors;
        record.years = years;
        record.kind = Some("arxiv".into());
        if let Some(id) = arxiv_id {
            record.url = Some(format!("https://arxiv.org/abs/{id}"));
            record.arxiv_id = Some(id);
            if let Some(v) = VERSION.captures(&id_url) {
                record.arxiv_version = v[1].parse::<f64>().ok();
            }
        }
        if let Some(doi) = tag(entry, "arxiv:doi").filter(|d| !d.is_empty()) {
            record.doi = Some(doi.to_lowercase());
        }
        if let Some(journal) = tag(entry, "arxiv:journal_ref").filter(|j| !j.is_empty()) {
            record.venue = Some(journal);
        }
        records.push(record);
    }
    records
}

// ---------------------------------------------------------------------------------------
// Europe PMC

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn number_of(v: Option<&Value>) -> Option<f64> {
    v.filter(|v| v.is_number()).and_then(Value::as_f64)
}

static INITIALS: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Z]{1,4}$"));

fn epmc_authors(r: &Value) -> Vec<RecordAuthor> {
    let list = r
        .get("authorList")
        .and_then(|l| l.get("author"))
        .and_then(Value::as_array);
    let named: Vec<RecordAuthor> = list
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let family = if let Some(last) = nonempty(a.get("lastName")) {
                last.to_string()
            } else {
                let name = ["collectiveName", "fullName"]
                    .iter()
                    .find_map(|k| a.get(k).filter(|v| !v.is_null()))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                trim(name).to_string()
            };
            if family.is_empty() {
                return None;
            }
            let given = if nonempty(a.get("lastName")).is_some() {
                nonempty(a.get("firstName")).map(str::to_string)
            } else {
                None
            };
            Some(RecordAuthor { given, family })
        })
        .collect();
    if !named.is_empty() {
        return named;
    }
    // No author list: "Hitchcock DI." / "Sholts SB, Esteban J." (family name, then initials).
    let text = str_of(r, "authorString").unwrap_or("");
    let text = text.strip_suffix('.').unwrap_or(text);
    text.split(',')
        .map(|part| {
            let s = trim(part);
            match s.rfind(' ') {
                Some(at) if at > 0 && INITIALS.is_match(&s[at + 1..]) => trim(&s[..at]).to_string(),
                _ => s.to_string(),
            }
        })
        .filter(|f| !f.is_empty())
        .map(|family| RecordAuthor {
            given: None,
            family,
        })
        .collect()
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// Normalizes one Europe PMC result (`fromEuropePmc`).
pub fn from_europe_pmc(r: &Value) -> Option<WorkRecord> {
    let trimmed = trim(str_of(r, "title")?);
    let title = match trimmed.strip_suffix('.') {
        Some(rest) => rest.trim_end_matches(is_js_space),
        None => trimmed,
    };
    if title.is_empty() {
        return None;
    }
    let journal_info = r.get("journalInfo").filter(|v| !v.is_null());
    let book = r.get("bookOrReportDetails").filter(|v| !v.is_null());
    let first_date = str_of(r, "firstPublicationDate")
        .and_then(|d| slice_units(d, 4))
        .and_then(|d| js_number(&Value::String(d.to_string())));
    let pub_year = r.get("pubYear").and_then(js_number);
    let candidates = [
        pub_year,
        number_of(journal_info.and_then(|j| j.get("yearOfPublication"))),
        first_date,
        number_of(book.and_then(|b| b.get("yearOfPublication"))),
    ];
    let years = dedupe(
        candidates
            .into_iter()
            .flatten()
            .filter(|y| y.fract() == 0.0 && *y > 0.0)
            .collect(),
    );
    let mut record = blank("europepmc", title.to_string());
    record.authors = epmc_authors(r);
    record.years = years;
    let journal = journal_info.and_then(|j| j.get("journal"));
    record.venue = ["title", "medlineAbbreviation"]
        .iter()
        .find_map(|k| journal.and_then(|j| j.get(k)).filter(|v| !v.is_null()))
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    if let Some(doi) = nonempty(r.get("doi")) {
        record.doi = Some(doi.to_lowercase());
    }
    if let (Some(source), Some(id)) = (nonempty(r.get("source")), nonempty(r.get("id"))) {
        record.url = Some(format!("https://europepmc.org/article/{source}/{id}"));
    }
    if str_of(r, "source") == Some("PPR") {
        record.kind = Some("preprint".into());
    } else if truthy(journal_info) {
        record.kind = Some("journal-article".into());
    } else if truthy(book) {
        record.kind = Some("book".into());
    }
    Some(record)
}

// ---------------------------------------------------------------------------------------
// dblp

static DBLP_HOMONYM: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]+[0-9]{4}$"));
static DBLP_DOI_ARXIV: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?i-u:10\.48550/arxiv\.)([^\n\r\x{2028}\x{2029}]+)$"));
static DBLP_EE_ARXIV: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?i-u:https?://arxiv\.org/abs/)([^\n\r\x{2028}\x{2029}]+?)(?i-u:(?:v[0-9]+)?)$")
});

/// "Jane Doe 0002" → Jane Doe (dblp's homonym suffix dropped).
fn dblp_person(text: &str) -> RecordAuthor {
    let clean = DBLP_HOMONYM.replace(text, "");
    match parse_names(Some(clean.as_ref())).into_iter().next() {
        None => RecordAuthor {
            given: None,
            family: clean.to_string(),
        },
        Some(n) => RecordAuthor {
            given: (!n.given.is_empty()).then_some(n.given),
            family: n.family,
        },
    }
}

/// An array's elements, or a present non-null value as a one-element list.
fn list_or_one(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) if truthy(Some(v)) => vec![v],
        _ => Vec::new(),
    }
}

/// `Array.isArray(v) ? v[0] : v`.
fn first_or_self(v: Option<&Value>) -> Option<&Value> {
    match v {
        Some(Value::Array(a)) => a.first(),
        other => other,
    }
}

fn dblp_arxiv_id(info: &Value) -> Option<String> {
    let doi = str_of(info, "doi").unwrap_or("");
    if let Some(m) = DBLP_DOI_ARXIV.captures(doi) {
        return Some(m[1].to_string());
    }
    for ee in list_or_one(info.get("ee")) {
        if let Some(m) = ee.as_str().and_then(|s| DBLP_EE_ARXIV.captures(s)) {
            return Some(m[1].to_string());
        }
    }
    None
}

/// Normalizes one hit of dblp's search API (`fromDblp`, given its `info` object).
pub fn from_dblp(info: &Value) -> Option<WorkRecord> {
    let title = nonempty(info.get("title"))?;
    let title = title.strip_suffix('.').unwrap_or(title);
    let authors = list_or_one(info.get("authors").and_then(|a| a.get("author")))
        .into_iter()
        .map(|a| dblp_person(str_of(a, "text").unwrap_or("")))
        .filter(|a| !a.family.is_empty())
        .collect();
    let years = match info.get("year").map(js_number) {
        Some(Some(y)) if y.fract() == 0.0 => vec![y],
        _ => Vec::new(),
    };
    let mut record = blank("dblp", title.to_string());
    record.authors = authors;
    record.years = years;
    if let Some(venue) = nonempty(first_or_self(info.get("venue"))) {
        record.venue = Some(venue.to_string());
    }
    if let Some(doi) = nonempty(info.get("doi")) {
        record.doi = Some(doi.to_lowercase());
    }
    let ee = first_or_self(info.get("ee")).filter(|v| !v.is_null());
    if let Some(url) = nonempty(ee.or_else(|| info.get("url").filter(|v| !v.is_null()))) {
        record.url = Some(url.to_string());
    }
    if let Some(kind) = nonempty(info.get("type")) {
        record.kind = Some(kind.to_string());
    }
    record.arxiv_id = dblp_arxiv_id(info);
    Some(record)
}

const STOP_WORDS: &str = "the and for with from into onto upon via its are was were has have had \
this that these those their our your his her not but nor than then there here which who whom \
whose what when where why how can may might will shall should would could does did been being \
about over under between through toward towards using based";

/// The words to search dblp's SPARQL service for, longest first (`sparqlWords`).
pub fn sparql_words(title: &str) -> Vec<String> {
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("valid"));
    let stop: HashSet<&str> = STOP_WORDS.split(' ').collect();
    let lower = title.to_lowercase();
    let mut seen = HashSet::new();
    let mut words: Vec<String> = SPLIT
        .split(&lower)
        .filter(|w| {
            w.len() >= 3
                && w.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                && !stop.contains(w)
        })
        .filter(|w| seen.insert(*w))
        .map(str::to_string)
        .collect();
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    words
}

// ---------------------------------------------------------------------------------------
// ACL Anthology

static YEAR: LazyLock<Regex> = LazyLock::new(|| re(r"(?-u:\b)([0-9]{4})(?-u:\b)"));

fn acl_type(entry_type: &str) -> Option<&'static str> {
    Some(match entry_type {
        "inproceedings" => "proceedings-article",
        "article" => "journal-article",
        "book" => "book",
        "incollection" => "book-chapter",
        "phdthesis" => "dissertation",
        _ => return None,
    })
}

/// Normalizes the Anthology's BibTeX for one paper (`parseAclBib`).
pub fn parse_acl_bib(bib: &str) -> Option<WorkRecord> {
    let entry = parse_bib(bib).into_iter().next()?;
    let title = entry.get("title").filter(|t| !t.is_empty())?;
    let plain = |s: &str| trim(&collapse_spaces(&tex_to_plain(s))).to_string();
    let mut record = blank("acl", plain(title));
    record.authors = parse_names(entry.get("author"))
        .into_iter()
        .filter(|n| !n.corporate)
        .map(|n| RecordAuthor {
            given: (!n.given.is_empty()).then_some(n.given),
            family: n.family,
        })
        .collect();
    record.years = YEAR
        .captures(entry.get("year").unwrap_or(""))
        .and_then(|m| m[1].parse::<f64>().ok())
        .into_iter()
        .collect();
    if let Some(venue) = entry
        .get("booktitle")
        .or_else(|| entry.get("journal"))
        .filter(|v| !v.is_empty())
    {
        record.venue = Some(plain(venue));
    }
    if let Some(doi) = entry.get("doi").filter(|d| !d.is_empty()) {
        record.doi = Some(doi.to_lowercase());
    }
    if let Some(url) = entry.get("url").filter(|u| !u.is_empty()) {
        record.url = Some(url.to_string());
    }
    record.kind = acl_type(&entry.kind.to_lowercase()).map(str::to_string);
    Some(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_an_arxiv_entry() {
        let xml = "<feed><entry><id>http://arxiv.org/abs/1706.03762v7</id>\
            <published>2017-06-12T17:57:34Z</published><updated>2023-08-02T00:41:18Z</updated>\
            <title>Attention  Is All\n You Need</title>\
            <author><name>Ashish Vaswani</name></author></entry></feed>";
        let r = &parse_arxiv_feed(xml)[0];
        assert_eq!(r.title, "Attention Is All You Need");
        assert_eq!(r.arxiv_id.as_deref(), Some("1706.03762"));
        assert_eq!(r.arxiv_version, Some(7.0));
        assert_eq!(r.years, vec![2017.0, 2023.0]);
    }

    #[test]
    fn dblp_words_and_hits() {
        assert_eq!(
            sparql_words("Long Short-Term Memory and Gödel"),
            vec!["memory", "short", "long", "term"]
        );
        let hit = json!({"title": "A b.", "authors": {"author": {"text": "Jane Doe 0002"}},
            "year": "2020", "ee": ["https://arxiv.org/abs/1234.5678v2"]});
        let r = from_dblp(&hit).unwrap();
        assert_eq!(r.title, "A b");
        assert_eq!(r.authors[0].family, "Doe");
        assert_eq!(r.arxiv_id.as_deref(), Some("1234.5678"));
    }

    #[test]
    fn europe_pmc_author_strings() {
        let r = from_europe_pmc(&json!({"title": "T.", "authorString": "Sholts SB, Esteban J."}));
        let families: Vec<String> = r.unwrap().authors.into_iter().map(|a| a.family).collect();
        assert_eq!(families, vec!["Sholts", "Esteban"]);
    }
}
