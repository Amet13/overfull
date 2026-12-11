//! Retractions and withdrawals from CrossRef's `updated-by` field (`refs/retraction.ts`),
//! without the HTTP and the cache: the reader of a work (`retraction_of`), the reader of an
//! answer (`notices_in`) and the request URL (`crossref_updates_url`). Where the TypeScript
//! throws a `TypeError` (a field of another type than the API documents), these give
//! `Err(TypeError)`; `notices_in` turns that into "unexpected data", as `readAnswer` does.

use crate::jsnum::js_string;
use serde::Serialize;
use serde_json::Value;
use url::form_urlencoded::Serializer;

/// One retraction or withdrawal recorded in the `updated-by` field of a work.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetractionNotice {
    /// `retraction` or `withdrawal`.
    pub kind: String,
    /// DOI of the work this notice belongs to, lowercase.
    pub doi: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice_doi: Option<String>,
    /// `YYYY-MM-DD`, as far as CrossRef gives it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// CrossRef's `source`, copied as it came.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asserted_by: Option<Value>,
}

/// A JavaScript `TypeError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeError;

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `padStart(width, '0')` for ASCII text.
fn pad(s: String, width: usize) -> String {
    if s.len() >= width {
        s
    } else {
        format!("{}{s}", "0".repeat(width - s.len()))
    }
}

/// `dateOf(u)`: `None` where it gives `undefined` or an empty text.
fn date_of(update: &Value) -> Result<Option<String>, TypeError> {
    let parts = match update.get("updated") {
        Some(Value::Object(o)) => o.get("date-parts"),
        _ => None,
    };
    let first = match parts {
        Some(Value::Array(a)) => a.first(),
        Some(Value::Object(o)) => o.get("0"),
        // A text is taken apart by letters: none of them is a number.
        _ => None,
    };
    let list = match first {
        None | Some(Value::Null | Value::String(_)) => return Ok(None),
        Some(Value::Array(a)) => a,
        // Not iterable.
        Some(_) => return Err(TypeError),
    };
    if !truthy(list.first()) {
        return Ok(None);
    }
    let numbers: Vec<String> = (0..3)
        .filter_map(|i| list.get(i))
        .filter_map(|v| v.as_f64().filter(|_| v.is_number()))
        .enumerate()
        .map(|(i, n)| pad(js_string(n), if i == 0 { 4 } else { 2 }))
        .collect();
    let date = numbers.join("-");
    Ok((!date.is_empty()).then_some(date))
}

/// The text of a truthy field that must be a string (`.toLowerCase()` on anything else throws).
fn lower(v: Option<&Value>) -> Result<Option<String>, TypeError> {
    if !truthy(v) {
        return Ok(None);
    }
    v.and_then(Value::as_str)
        .map(|s| Some(s.to_lowercase()))
        .ok_or(TypeError)
}

fn find<'a>(updates: &'a [Value], kind: &str) -> Result<Option<&'a Value>, TypeError> {
    for u in updates {
        if u.is_null() {
            return Err(TypeError);
        }
        if u.get("type").and_then(Value::as_str) == Some(kind) {
            return Ok(Some(u));
        }
    }
    Ok(None)
}

/// The retraction (preferred) or withdrawal in a work's `updated-by`, if any.
pub fn retraction_of(work: &Value) -> Result<Option<RetractionNotice>, TypeError> {
    if work.is_null() {
        return Err(TypeError);
    }
    let updates: &[Value] = match work.get("updated-by") {
        None | Some(Value::Null) => &[],
        Some(Value::Array(a)) => a,
        Some(_) => return Err(TypeError),
    };
    let pick = match find(updates, "retraction")? {
        Some(p) => Some(p),
        None => find(updates, "withdrawal")?,
    };
    let Some(pick) = pick else { return Ok(None) };
    if !truthy(work.get("DOI")) {
        return Ok(None);
    }
    let kind = if pick.get("type").and_then(Value::as_str) == Some("withdrawal") {
        "withdrawal"
    } else {
        "retraction"
    };
    let doi = lower(work.get("DOI"))?.expect("truthy");
    let notice_doi = lower(pick.get("DOI"))?;
    let date = date_of(pick)?;
    let source = pick.get("source").filter(|s| truthy(Some(s))).cloned();
    Ok(Some(RetractionNotice {
        kind: kind.to_string(),
        doi,
        notice_doi,
        date,
        asserted_by: source,
    }))
}

/// The notices in one CrossRef answer, by DOI in the order of first appearance (a later
/// notice for the same DOI replaces the earlier one). `Err` holds the "unexpected data"
/// message.
pub fn notices_in(data: &Value) -> Result<Vec<(String, RetractionNotice)>, String> {
    let unexpected = || "api.crossref.org returned unexpected data".to_string();
    let message = data
        .get("message")
        .filter(|m| m.is_object())
        .ok_or_else(unexpected)?;
    let items = message
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(unexpected)?;
    let mut by_doi: Vec<(String, RetractionNotice)> = Vec::new();
    for item in items {
        if let Some(notice) = retraction_of(item).map_err(|TypeError| unexpected())? {
            match by_doi.iter_mut().find(|(d, _)| *d == notice.doi) {
                Some(slot) => slot.1 = notice,
                None => by_doi.push((notice.doi.clone(), notice)),
            }
        }
    }
    Ok(by_doi)
}

/// The request for the notices of up to 40 DOIs.
pub fn crossref_updates_url(dois: &[String], mailto: Option<&str>) -> String {
    let filter: Vec<String> = dois.iter().map(|d| format!("doi:{d}")).collect();
    let mut params = Serializer::new(String::new());
    params
        .append_pair("filter", &filter.join(","))
        .append_pair("select", "DOI,updated-by")
        .append_pair("rows", &dois.len().to_string());
    if let Some(mailto) = mailto.filter(|m| !m.is_empty()) {
        params.append_pair("mailto", mailto);
    }
    format!("https://api.crossref.org/works?{}", params.finish())
}
