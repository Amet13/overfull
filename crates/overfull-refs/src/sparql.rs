//! dblp's SPARQL fallback without the HTTP: the request URL and queries, and the readers of
//! the answer rows (`sources/dblp.ts`: `sparqlUrl`, `wordSearchQuery`, `wordHits`,
//! `detailsQuery`, `detailsFromRows`, `sparqlRows`). A row is a JSON object of
//! `{"type": …, "value": "…"}` bindings, as the service sends them; a binding without a
//! string `value` counts as absent. JavaScript's default `sort()` (UTF-16 code unit order of
//! the text), `Number(...)`, `\s` and the ASCII-only `/i` are kept.

use crate::clients::from_dblp;
use crate::ids::{is_js_space, re};
use crate::jsnum::js_string;
use crate::sources::js_number;
use crate::types::WorkRecord;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::cmp::Ordering;
use std::sync::LazyLock;
use url::form_urlencoded::Serializer;

const SPARQL_URL: &str = "https://sparql.dblp.org/sparql";
const SPARQL_HOST: &str = "sparql.dblp.org";
const PREFIXES: &str = "PREFIX dblp: <https://dblp.org/rdf/schema#> PREFIX ql: <http://qlever.cs.uni-freiburg.de/builtin-functions/> ";
const WORD_SEARCH_LIMIT: u32 = 100;
const SCHEMA: &str = "https://dblp.org/rdf/schema#";

/// The request URL of a SPARQL query.
pub fn sparql_url(query: &str) -> String {
    let params = Serializer::new(String::new())
        .append_pair("query", &format!("{PREFIXES}{query}"))
        .finish();
    format!("{SPARQL_URL}?{params}")
}

/// The result rows of a SPARQL answer; `Err` holds the "unexpected data" message.
pub fn sparql_rows(data: &Value) -> Result<Vec<Value>, String> {
    let unexpected = || format!("{SPARQL_HOST} returned unexpected data");
    let bindings = data
        .get("results")
        .filter(|r| r.is_object())
        .and_then(|r| r.get("bindings"))
        .and_then(Value::as_array)
        .ok_or_else(unexpected)?;
    bindings
        .iter()
        .map(|row| {
            if row.is_object() {
                Ok(row.clone())
            } else {
                Err(unexpected())
            }
        })
        .collect()
}

/// A string for inside a SPARQL "…" literal.
fn literal(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\\' | '"')).collect()
}

/// The query of a word search for titles with all `words`, closest to `length` first.
pub fn word_search_query(words: &[String], length: f64) -> String {
    format!(
        "SELECT ?p ?t WHERE {{ ?p dblp:title ?t . ?text ql:contains-entity ?t . \
         ?text ql:contains-word \"{}\" }} ORDER BY ASC(ABS(STRLEN(?t) - {})) LIMIT {WORD_SEARCH_LIMIT}",
        literal(&words.join(" ")),
        js_string(length)
    )
}

/// The text of a row's binding for `key`, when it has a string `value`.
fn value<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key)?.get("value")?.as_str()
}

/// `[publication IRI, title]` of each row of a word search that has both.
pub fn word_hits(rows: &[Value]) -> Vec<(String, String)> {
    rows.iter()
        .filter_map(|r| {
            let (p, t) = (value(r, "p")?, value(r, "t")?);
            (!p.is_empty() && !t.is_empty()).then(|| (p.to_string(), t.to_string()))
        })
        .collect()
}

/// The query for the details of these publications.
pub fn details_query(iris: &[String]) -> String {
    let values: Vec<String> = iris
        .iter()
        .map(|iri| {
            let clean: String = iri
                .chars()
                .filter(|c| !matches!(c, '<' | '>' | '"') && !is_js_space(*c))
                .collect();
            format!("<{clean}>")
        })
        .collect();
    format!(
        "SELECT ?p ?title ?year ?venue ?doi ?ee ?class ?o ?n WHERE {{ VALUES ?p {{ {} }} \
         ?p dblp:title ?title . \
         OPTIONAL {{ ?p dblp:yearOfPublication ?year }} OPTIONAL {{ ?p dblp:publishedIn ?venue }} \
         OPTIONAL {{ ?p dblp:doi ?doi }} OPTIONAL {{ ?p dblp:primaryDocumentPage ?ee }} \
         OPTIONAL {{ ?p a ?class }} \
         OPTIONAL {{ ?p dblp:hasSignature ?s . ?s dblp:signatureOrdinal ?o ; dblp:signatureDblpName ?n }} }}",
        values.join(" ")
    )
}

/// dblp's record classes, as the search API names them in `type`.
const TYPE_NAMES: [(&str, &str); 9] = [
    ("Withdrawn", "Withdrawn Items"),
    ("Informal", "Informal and Other Publications"),
    ("Article", "Journal Articles"),
    ("Inproceedings", "Conference and Workshop Papers"),
    ("Incollection", "Parts in Books or Collections"),
    ("Book", "Books and Theses"),
    ("Editorship", "Editorship"),
    ("Reference", "Reference Works"),
    ("Data", "Data and Artifacts"),
];

#[derive(Default)]
struct Details {
    title: Option<String>,
    years: Vec<f64>,
    venues: Vec<String>,
    dois: Vec<String>,
    ees: Vec<String>,
    classes: Vec<String>,
    authors: Vec<(f64, String)>,
}

/// JavaScript's `a < b` for strings (UTF-16 code units), which is what `sort()` uses.
fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The first of a set in `sort()` order.
fn first(values: &[String]) -> Option<&String> {
    values.iter().min_by(|a, b| utf16_cmp(a, b))
}

fn add<T: PartialEq>(set: &mut Vec<T>, v: T) {
    if !set.contains(&v) {
        set.push(v);
    }
}

fn integer(row: &Value, key: &str) -> Option<f64> {
    let n = js_number(&Value::String(value(row, key)?.to_string()))?;
    // `+ 0.0` turns -0 into 0 (a Set holds one zero).
    (n.fract() == 0.0).then_some(n + 0.0)
}

fn is_doi_link(s: &str) -> bool {
    static LINK: LazyLock<Regex> = LazyLock::new(|| re(r"^(?i-u:https?://(?:dx\.)?doi\.org/)"));
    LINK.is_match(s)
}

fn from_sparql(iri: &str, d: &Details) -> Option<WorkRecord> {
    static DOI_PREFIX: LazyLock<Regex> =
        LazyLock::new(|| re(r"^(?i-u:https?://(?:dx\.)?doi\.org/)"));
    let doi = first(&d.dois).map(|doi| DOI_PREFIX.replace(doi, "").into_owned());
    let doi_link = d.ees.iter().find(|ee| is_doi_link(ee));
    // The default sort compares the text of the numbers.
    let year = d
        .years
        .iter()
        .map(|y| js_string(*y))
        .min_by(|a, b| utf16_cmp(a, b));
    let mut authors = d.authors.clone();
    authors.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut info = Map::new();
    info.insert(
        "authors".into(),
        json!({ "author": authors.iter().map(|(_, text)| json!({ "text": text })).collect::<Vec<_>>() }),
    );
    info.insert("url".into(), json!(iri));
    if let Some(title) = d.title.as_ref().filter(|t| !t.is_empty()) {
        info.insert("title".into(), json!(title));
    }
    if let Some(year) = year {
        info.insert("year".into(), json!(year));
    }
    if let Some(venue) = first(&d.venues) {
        info.insert("venue".into(), json!(venue));
    }
    if let Some(doi) = doi.filter(|d| !d.is_empty()) {
        info.insert("doi".into(), json!(doi));
    }
    if let Some(ee) = doi_link.or_else(|| first(&d.ees)) {
        info.insert("ee".into(), json!(ee));
    }
    if let Some((_, name)) = TYPE_NAMES
        .iter()
        .find(|(class, _)| d.classes.iter().any(|c| c == class))
    {
        info.insert("type".into(), json!(name));
    }
    from_dblp(&Value::Object(info))
}

/// The records in the rows of `details_query`, in the order of `iris`.
pub fn details_from_rows(rows: &[Value], iris: &[String]) -> Vec<WorkRecord> {
    // One row per combination of values (one per author at least): gather them per record.
    let mut by_iri: Vec<(String, Details)> = Vec::new();
    for r in rows {
        let Some(iri) = value(r, "p").filter(|s| !s.is_empty()) else {
            continue;
        };
        let at = if let Some(at) = by_iri.iter().position(|(i, _)| i == iri) {
            at
        } else {
            by_iri.push((iri.to_string(), Details::default()));
            by_iri.len() - 1
        };
        let d = &mut by_iri[at].1;
        if d.title.is_none() {
            d.title = value(r, "title").map(str::to_string);
        }
        if let Some(year) = integer(r, "year") {
            add(&mut d.years, year);
        }
        for (key, set) in [
            ("venue", &mut d.venues),
            ("doi", &mut d.dois),
            ("ee", &mut d.ees),
        ] {
            if let Some(v) = value(r, key).filter(|s| !s.is_empty()) {
                add(set, v.to_string());
            }
        }
        if let Some(class) = value(r, "class").and_then(|c| c.strip_prefix(SCHEMA)) {
            add(&mut d.classes, class.to_string());
        }
        if let (Some(ordinal), Some(name)) =
            (integer(r, "o"), value(r, "n").filter(|s| !s.is_empty()))
        {
            match d
                .authors
                .iter_mut()
                .find(|(o, _)| o.total_cmp(&ordinal).is_eq())
            {
                Some(slot) => slot.1 = name.to_string(),
                None => d.authors.push((ordinal, name.to_string())),
            }
        }
    }
    iris.iter()
        .filter_map(|iri| {
            let (_, d) = by_iri.iter().find(|(i, _)| i == iri)?;
            from_sparql(iri, d)
        })
        .collect()
}
