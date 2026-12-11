//! The record readers of the index clients: CrossRef and CSL JSON (`sources/csl.ts`),
//! OpenAlex (`sources/openalex.ts`) and Semantic Scholar (`sources/semanticscholar.ts`).
//! They take the parsed JSON answer and give a `WorkRecord`; the HTTP calls stay outside.
//! Numbers follow JavaScript (`Number(...)`, truthiness); JavaScript's ASCII-only `/i` and
//! `\b` are spelled out.

use crate::ids::trim;
use crate::types::{RecordAuthor, WorkRecord};
use overfull_bib::parse_names;
use serde_json::Value;

#[allow(clippy::cast_precision_loss)]
fn radix_number(digits: &str, radix: u32) -> Option<f64> {
    u64::from_str_radix(digits, radix).ok().map(|n| n as f64)
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// `first(v)`: the first string of a string or string list, trimmed, `None` when empty.
fn first(v: Option<&Value>) -> Option<String> {
    let s = match v? {
        Value::String(s) => s.as_str(),
        Value::Array(a) => a.first()?.as_str()?,
        _ => return None,
    };
    let s = trim(s);
    (!s.is_empty()).then(|| s.to_string())
}

/// `Number(value)` for a JSON value of a CSL date part; `None` is NaN.
pub(crate) fn js_number(v: &Value) -> Option<f64> {
    match v {
        Value::Null => Some(0.0),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let s = trim(s);
            if s.is_empty() {
                return Some(0.0);
            }
            let lower = s.to_ascii_lowercase();
            for (prefix, base) in [("0x", 16), ("0o", 8), ("0b", 2)] {
                if let Some(digits) = lower.strip_prefix(prefix) {
                    return radix_number(digits, base);
                }
            }
            let plain = s
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
            if plain {
                return s.parse::<f64>().ok().filter(|n| n.is_finite());
            }
            // `Infinity` and other words are not integers either way.
            None
        }
        _ => None,
    }
}

fn year_of(date: Option<&Value>) -> Option<f64> {
    let part = date?.get("date-parts")?.get(0)?.get(0)?;
    let y = js_number(part)?;
    (y.fract() == 0.0 && y > 0.0).then_some(y)
}

pub(crate) fn nonempty(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Normalizes a CrossRef/CSL record. The subtitle is appended as `Title: Subtitle`.
pub fn from_csl(item: &Value, source: &str) -> Option<WorkRecord> {
    let main = first(item.get("title"))?;
    let title = match first(item.get("subtitle")) {
        Some(sub) if !main.to_lowercase().contains(&sub.to_lowercase()) => {
            format!("{main}: {sub}")
        }
        _ => main,
    };
    let mut years: Vec<f64> = Vec::new();
    for key in ["issued", "published-print", "published-online", "published"] {
        if let Some(y) = year_of(item.get(key))
            && !years.contains(&y)
        {
            years.push(y);
        }
    }
    let authors = item
        .get("author")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    let family = ["family", "name", "literal"]
                        .iter()
                        .find_map(|k| a.get(k).filter(|v| !v.is_null()))
                        .and_then(Value::as_str)
                        .map_or("", trim)
                        .to_string();
                    if family.is_empty() {
                        return None;
                    }
                    let given = nonempty(a.get("given")).map(|g| trim(g).to_string());
                    Some(RecordAuthor { given, family })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut record = WorkRecord {
        source: source.to_string(),
        title,
        authors,
        years,
        venue: first(item.get("container-title")),
        doi: None,
        url: None,
        kind: None,
        arxiv_id: None,
        arxiv_version: None,
        citations: None,
    };
    if let Some(doi) = nonempty(item.get("DOI")) {
        record.doi = Some(doi.to_lowercase());
    }
    if let Some(url) = nonempty(item.get("URL")) {
        record.url = Some(url.to_string());
    }
    if let Some(kind) = nonempty(item.get("type")) {
        record.kind = Some(kind.to_string());
    }
    if let Some(n) = item
        .get("is-referenced-by-count")
        .filter(|v| v.is_number())
        .and_then(Value::as_f64)
    {
        record.citations = Some(n);
    }
    Some(record)
}

/// The first name of a display name, as an index record author.
pub(crate) fn person(name: &str) -> Option<RecordAuthor> {
    let n = parse_names(Some(name)).into_iter().next()?;
    Some(RecordAuthor {
        given: (!n.given.is_empty()).then_some(n.given),
        family: n.family,
    })
}

/// `s.replace(/^https?:\/\/doi\.org\//i, '')` and a lower-case.
fn doi_without_resolver(doi: &str) -> String {
    let lower = doi.to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("https://doi.org/")
        .or_else(|| lower.strip_prefix("http://doi.org/"));
    match stripped {
        Some(_) => {
            let skip = if lower.starts_with("https") { 16 } else { 15 };
            doi[skip..].to_lowercase()
        }
        None => doi.to_lowercase(),
    }
}

fn truthy_year(v: Option<&Value>) -> Option<f64> {
    v.filter(|v| v.is_number())
        .and_then(Value::as_f64)
        .filter(|y| *y != 0.0)
}

/// Normalizes an OpenAlex work (`fromOpenAlex`).
pub fn from_open_alex(w: &Value) -> Option<WorkRecord> {
    let title = ["display_name", "title"]
        .iter()
        .find_map(|k| w.get(k).filter(|v| !v.is_null()))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())?;
    let authors = w
        .get("authorships")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    person(
                        text(a.get("author").unwrap_or(&Value::Null), "display_name").unwrap_or(""),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let location = w.get("primary_location");
    let venue = location
        .and_then(|l| l.get("source"))
        .and_then(|s| text(s, "display_name"))
        .filter(|v| !v.is_empty());
    let mut record = WorkRecord {
        source: "openalex".into(),
        title: title.to_string(),
        authors,
        years: truthy_year(w.get("publication_year")).into_iter().collect(),
        venue: venue.map(str::to_string),
        doi: None,
        url: None,
        kind: None,
        arxiv_id: None,
        arxiv_version: None,
        citations: None,
    };
    if let Some(doi) = nonempty(w.get("doi")) {
        record.doi = Some(doi_without_resolver(doi));
    }
    if let Some(url) = location.and_then(|l| nonempty(l.get("landing_page_url"))) {
        record.url = Some(url.to_string());
    }
    // Without a venue an OpenAlex "article" is often a repository deposit or a preprint.
    if let Some(kind) = nonempty(w.get("type"))
        && (venue.is_some() || kind != "article")
    {
        record.kind = Some(kind.to_string());
    }
    if let Some(n) = w
        .get("cited_by_count")
        .filter(|v| v.is_number())
        .and_then(Value::as_f64)
    {
        record.citations = Some(n);
    }
    Some(record)
}

fn s2_type(name: &str) -> Option<&'static str> {
    match name {
        "JournalArticle" => Some("journal-article"),
        "Conference" => Some("proceedings-article"),
        "Book" => Some("book"),
        "BookSection" => Some("book-chapter"),
        _ => None,
    }
}

/// `/^(arxiv|corr)\b/i` with ASCII-only case folding and `\b`.
fn is_preprint_venue(venue: &str) -> bool {
    let lower = venue.to_ascii_lowercase();
    for word in ["arxiv", "corr"] {
        if let Some(rest) = lower.strip_prefix(word) {
            let next = rest.chars().next();
            if next.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_')) {
                return true;
            }
        }
    }
    false
}

/// `s.replace(/v\d+$/, '')`.
fn without_version(id: &str) -> &str {
    let digits = id.bytes().rev().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return id;
    }
    let head = &id[..id.len() - digits];
    head.strip_suffix('v').unwrap_or(id)
}

/// Normalizes a Semantic Scholar paper (`fromSemanticScholar`).
pub fn from_semantic_scholar(p: &Value) -> Option<WorkRecord> {
    let title = trim(text(p, "title").unwrap_or(""));
    if title.is_empty() {
        return None;
    }
    let authors = p
        .get("authors")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|a| person(text(a, "name").unwrap_or("")))
                .collect()
        })
        .unwrap_or_default();
    let mut record = WorkRecord {
        source: "semanticscholar".into(),
        title: title.to_string(),
        authors,
        years: p
            .get("year")
            .filter(|v| v.is_number())
            .and_then(Value::as_f64)
            .into_iter()
            .collect(),
        venue: None,
        doi: None,
        url: None,
        kind: None,
        arxiv_id: None,
        arxiv_version: None,
        citations: None,
    };
    let external = p.get("externalIds").filter(|v| v.is_object());
    let arxiv_id = external.and_then(|e| nonempty(e.get("ArXiv")));
    let venue = nonempty(p.get("venue"))
        .or_else(|| nonempty(p.get("journal").and_then(|j| j.get("name"))))
        .map_or("", trim);
    let preprint = is_preprint_venue(venue);
    if !venue.is_empty() && !preprint {
        record.venue = Some(venue.to_string());
    }
    if let Some(doi) = external.and_then(|e| nonempty(e.get("DOI"))) {
        record.doi = Some(doi.to_lowercase());
    }
    if let Some(id) = arxiv_id {
        record.arxiv_id = Some(without_version(id).to_string());
    }
    if let Some(id) = nonempty(p.get("paperId")) {
        record.url = Some(format!("https://www.semanticscholar.org/paper/{id}"));
    }
    let kind = p
        .get("publicationTypes")
        .and_then(Value::as_array)
        .and_then(|list| list.iter().find_map(|t| t.as_str().and_then(s2_type)));
    if preprint && arxiv_id.is_some() {
        record.kind = Some("preprint".into());
    } else if let Some(k) = kind {
        record.kind = Some(k.into());
    }
    if let Some(n) = p
        .get("citationCount")
        .filter(|v| v.is_number())
        .and_then(Value::as_f64)
    {
        record.citations = Some(n);
    }
    Some(record)
}
