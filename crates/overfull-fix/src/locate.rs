//! Source locations for PDF findings (`packages/core/src/locate.ts`). The core does not
//! import a locator: the caller passes one in as a closure.

use overfull_model::{Problem, Report};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

use crate::is_js_space;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocateQuery {
    /// 1-based page.
    pub page: u32,
    /// `[x0, y0, x1, y1]` in PDF points, origin at the bottom left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f64; 4]>,
    /// The text at that position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocateResult {
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub column: Option<u32>,
    #[serde(default)]
    pub end_line: Option<u32>,
    #[serde(default)]
    pub end_column: Option<u32>,
    /// `exact`, `line`, `region` or `page`.
    pub confidence: String,
    pub reason: String,
}

fn is_page_only(p: &Problem) -> bool {
    p.location
        .as_ref()
        .is_some_and(|l| l.page.is_some() && l.file.as_deref().is_none_or(str::is_empty))
}

/// Problems with a page and no source file, as `(check index, problem index)`: the ones
/// a locator can place.
pub fn page_only_problems(report: &Report) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (c, check) in report.checks.iter().enumerate() {
        for (i, p) in check.problems.iter().enumerate() {
            if is_page_only(p) {
                out.push((c, i));
            }
        }
    }
    out
}

static SPACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]+")
        .expect("valid pattern")
});

/// The longest run of words in a snippet, without the `…` that marks a cut.
fn query_text(evidence: Option<&str>) -> Option<String> {
    let evidence = evidence.filter(|e| !e.is_empty())?;
    let cut = evidence.strip_prefix('…').unwrap_or(evidence);
    let cut = cut.strip_suffix('…').unwrap_or(cut);
    let text = SPACE.replace_all(cut, " ");
    let text = text.trim_matches(is_js_space);
    if text.encode_utf16().count() < 3 {
        return None;
    }
    let units: Vec<u16> = text.encode_utf16().take(200).collect();
    Some(String::from_utf16_lossy(&units))
}

fn rect_of(p: &Problem) -> Option<[f64; 4]> {
    let Value::Array(items) = p.data.as_ref()?.get("rect")? else {
        return None;
    };
    if items.len() != 4 {
        return None;
    }
    let mut r = [0.0; 4];
    for (slot, v) in r.iter_mut().zip(items) {
        *slot = v.as_f64()?;
    }
    Some(r)
}

/// The query for a page-only problem: its page, its rectangle when the check measured
/// one (`data.rect`, PDF points), and the text the PDF shows there (`data.locate`, else
/// `evidence`). `None` when the problem has neither: a page alone says nothing about the
/// source.
pub fn locate_query(p: &Problem) -> Option<LocateQuery> {
    let page = p.location.as_ref()?.page?;
    let rect = rect_of(p);
    let locate = p
        .data
        .as_ref()
        .and_then(|d| d.get("locate"))
        .and_then(Value::as_str);
    let text = query_text(locate.or(p.evidence.as_deref()));
    if rect.is_none() && text.is_none() {
        return None;
    }
    Some(LocateQuery { page, rect, text })
}

/// Adds `file` and `line` to each page-only problem the locator places with confidence
/// `exact` or `line` (with `exact` also the columns). `page` stays; a `file` set by
/// another rule is never replaced. Returns how many problems got a location.
pub fn locate_problems(
    report: &mut Report,
    locate: &dyn Fn(&[LocateQuery]) -> Vec<LocateResult>,
) -> usize {
    let mut asked: Vec<((usize, usize), LocateQuery)> = Vec::new();
    for at in page_only_problems(report) {
        if let Some(q) = locate_query(&report.checks[at.0].problems[at.1]) {
            asked.push((at, q));
        }
    }
    if asked.is_empty() {
        return 0;
    }
    let queries: Vec<LocateQuery> = asked.iter().map(|a| a.1.clone()).collect();
    let results = locate(&queries);
    let mut placed = 0;
    for (i, ((c, k), _)) in asked.iter().enumerate() {
        let Some(r) = results.get(i) else { continue };
        let Some(loc) = report.checks[*c].problems[*k].location.as_mut() else {
            continue;
        };
        if loc.file.as_deref().is_some_and(|f| !f.is_empty()) {
            continue;
        }
        let (Some(file), Some(line)) = (
            r.file.as_ref().filter(|f| !f.is_empty()),
            r.line.filter(|&l| l != 0),
        ) else {
            continue;
        };
        if r.confidence != "exact" && r.confidence != "line" {
            continue;
        }
        loc.file = Some(file.clone());
        loc.line = Some(line);
        if r.confidence == "exact" {
            if let Some(col) = r.column.filter(|&c| c != 0) {
                loc.column = Some(col);
            }
            if let Some(end_line) = r.end_line.filter(|&l| l != 0) {
                loc.end_line = Some(end_line);
            }
            if let (Some(_), Some(end_col)) = (
                r.end_line.filter(|&l| l != 0),
                r.end_column.filter(|&c| c != 0),
            ) {
                loc.end_column = Some(end_col);
            }
        }
        placed += 1;
    }
    placed
}
