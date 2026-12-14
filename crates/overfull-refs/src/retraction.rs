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

// ---- the CrossRef request and the cache (`findRetractions`, `attachRetractions`) ----

use crate::cache::is_fresh;
use crate::http::{RefsError, SourceUnavailable, failure_reason, get_json};
use crate::options::ms_value;
use crate::search::Ctx;
use crate::verdict::RefResult;
use serde_json::json;
use std::collections::HashMap;

/// DOIs asked about in one CrossRef request.
const BATCH: usize = 40;

/// The outcome of asking CrossRef about a set of DOIs.
#[derive(Debug, Clone, Default)]
pub struct RetractionCheck {
    /// Retracted or withdrawn works among the DOIs asked about, by lowercase DOI (notice as
    /// JSON, the form it has in the results).
    pub found: HashMap<String, Value>,
    /// DOIs CrossRef could not be asked about (a request failed).
    pub unchecked: Vec<String>,
    /// Why some DOIs were not checked: the last request error.
    pub incomplete: Option<String>,
}

/// Asks CrossRef which of these DOIs are retracted or withdrawn. Answers are cached for one
/// day. Each request of 40 DOIs stands alone: when one fails, the others still count, and
/// the DOIs it covered are listed as unchecked.
///
/// # Errors
/// Only [`RefsError::Aborted`].
pub fn find_retractions(ctx: &mut Ctx, dois: &[String]) -> Result<RetractionCheck, RefsError> {
    let mut check = RetractionCheck::default();
    let mut max_age = ctx.opts.max_age();
    max_age.negative = max_age.negative.min(1.0);
    max_age.positive = max_age.positive.min(1.0);
    let mut todo: Vec<String> = Vec::new();
    let mut seen: Vec<&String> = Vec::new();
    for doi in dois {
        if seen.contains(&doi) {
            continue;
        }
        seen.push(doi);
        // DOIs with a comma would split the filter; they are left unchecked.
        if doi.contains(',') {
            continue;
        }
        let hit = if ctx.opts.refresh {
            None
        } else {
            ctx.opts
                .cache
                .as_ref()
                .and_then(|c| c.get(&format!("retraction:{doi}")))
        };
        match hit {
            Some(Value::Object(stored))
                if is_fresh(
                    stored.get("cachedAt").and_then(Value::as_f64),
                    false,
                    max_age,
                    ctx.now(),
                ) =>
            {
                if let Some(notice) = stored.get("notice").filter(|n| !n.is_null()) {
                    check.found.insert(doi.clone(), notice.clone());
                }
            }
            _ => todo.push(doi.clone()),
        }
    }
    for chunk in todo.chunks(BATCH) {
        let url = crossref_updates_url(chunk, ctx.opts.mailto.as_deref());
        let answer =
            get_json(&mut ctx.client, &url, "application/json", &[]).and_then(|(_, data)| {
                notices_in(&data.unwrap_or(Value::Null)).map_err(|message| {
                    RefsError::Unavailable(SourceUnavailable::new("api.crossref.org", message))
                })
            });
        let by_doi = match answer {
            Ok(by_doi) => by_doi,
            Err(err) => {
                if ctx.aborted() {
                    return Err(err);
                }
                check.unchecked.extend(chunk.iter().cloned());
                check.incomplete = Some(failure_reason(&err));
                continue;
            }
        };
        for doi in chunk {
            let notice = by_doi
                .iter()
                .find(|(d, _)| d == doi)
                .map(|(_, n)| serde_json::to_value(n).expect("notice is JSON"));
            if let Some(n) = &notice {
                check.found.insert(doi.clone(), n.clone());
            }
            if let Some(cache) = &ctx.opts.cache {
                let mut stored = json!({"cachedAt": ms_value(ctx.client.clock().now_ms())});
                if let Some(n) = notice {
                    stored["notice"] = n;
                }
                cache.set(&format!("retraction:{doi}"), stored);
            }
        }
    }
    Ok(check)
}

/// Adds `retraction` to results whose matched work CrossRef records as retracted or
/// withdrawn. Best effort: the works CrossRef could not answer for get `retractionUnchecked`.
///
/// # Errors
/// Only [`RefsError::Aborted`].
pub fn attach_retractions(ctx: &mut Ctx, results: &mut [RefResult]) -> Result<(), RefsError> {
    if !ctx.opts.check_retractions || !ctx.allows("crossref") {
        return Ok(());
    }
    let mut candidates: Vec<(usize, String)> = Vec::new();
    for (i, r) in results.iter().enumerate() {
        let doi = r
            .matched
            .as_ref()
            .and_then(|m| m.doi.as_deref())
            .filter(|d| !d.is_empty())
            .map(str::to_lowercase);
        if (r.status == "verified" || r.status == "mismatch")
            && r.wrong_work.is_none()
            && let Some(doi) = doi
            && !doi.starts_with("10.48550/")
        {
            candidates.push((i, doi));
        }
    }
    if candidates.is_empty() {
        return Ok(());
    }
    let dois: Vec<String> = candidates.iter().map(|(_, d)| d.clone()).collect();
    let check = find_retractions(ctx, &dois)?;
    for (i, doi) in candidates {
        if let Some(notice) = check.found.get(&doi) {
            results[i].retraction = Some(notice.clone());
        } else if check.unchecked.contains(&doi) {
            results[i].retraction_unchecked = Some(
                check
                    .incomplete
                    .clone()
                    .unwrap_or_else(|| "request failed".to_string()),
            );
        }
    }
    Ok(())
}
