//! `reviewer-flagged-reference` (`refs/reviewer.ts`): an open proofback note on a citation
//! whose reference could not be confirmed. Reviewer text is never read, only places.
//!
//! One difference from the TypeScript: a line number past `u32::MAX` is clamped, because
//! the location type of the result model holds `u32`.

use crate::verdict::RefResult;
use overfull_bib::BibEntry;
use overfull_model::{CheckId, Location, Problem, Severity};
use overfull_venue::{TexFile, cite_locations};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// The most lines of one note's range that are searched for `\cite`.
const MAX_RANGE_LINES: f64 = 20.0;
/// The most items read from one round file.
const MAX_ITEMS: usize = 5000;

/// The place of an open reviewer note.
#[derive(Debug, Clone, PartialEq)]
pub struct Flag {
    pub file: String,
    pub line: f64,
    pub end_line: f64,
}

fn integer(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite() && n.fract() == 0.0)
}

/// The place of each open item in a round file; unreadable text gives none.
#[must_use]
pub fn open_item_places(text: &str) -> Vec<Flag> {
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for it in items.iter().take(MAX_ITEMS) {
        let status = match it.get("status") {
            None | Some(Value::Null) => Some("open"),
            Some(Value::String(s)) => Some(s.as_str()),
            Some(_) => None,
        };
        let Some(t) = it.get("target").filter(|t| t.is_object()) else {
            continue;
        };
        if !matches!(status, Some("open" | "discuss")) {
            continue;
        }
        let Some(file) = t.get("file").and_then(Value::as_str) else {
            continue;
        };
        let Some(line) = integer(t.get("line")).filter(|l| *l >= 1.0) else {
            continue;
        };
        let end = integer(t.get("end_line")).map_or(line, |e| e.max(line));
        out.push(Flag {
            file: file.to_string(),
            line,
            end_line: end.min(line + MAX_RANGE_LINES - 1.0),
        });
    }
    out
}

fn is_bib(file: &str) -> bool {
    let b = file.as_bytes();
    b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".bib")
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn index(n: f64) -> usize {
    n.clamp(0.0, 1e15) as usize
}

fn keys_at(flag: &Flag, tex_files: &[TexFile], entries: &[BibEntry]) -> Vec<String> {
    if is_bib(&flag.file) {
        return entries
            .iter()
            .filter(|e| e.file.as_deref() == Some(flag.file.as_str()) && e.line != 0)
            .filter(|e| f64::from(e.line) >= flag.line && f64::from(e.line) <= flag.end_line)
            .map(|e| e.key.clone())
            .collect();
    }
    let Some(file) = tex_files.iter().find(|f| f.path == flag.file) else {
        return Vec::new();
    };
    let start = index(flag.line - 1.0);
    let end = index(flag.end_line);
    let lines: Vec<&str> = file
        .content
        .split('\n')
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    let one = [TexFile {
        path: file.path.clone(),
        content: lines.join("\n"),
    }];
    cite_locations(&one, None)
        .into_iter()
        .map(|c| c.key)
        .collect()
}

fn what(status: &str) -> &'static str {
    match status {
        "mismatch" => "differs from its record",
        "not-found" => "was not found in any index",
        _ => "could not be verified",
    }
}

/// One warning per (note, key) where the key's reference is mismatched, not found or
/// unverifiable. Offline results are skipped.
#[must_use]
pub fn reviewer_flagged_problems(
    rounds: &[(String, String)],
    tex_files: &[TexFile],
    entries: &[BibEntry],
    results: &[RefResult],
) -> Vec<Problem> {
    let mut by_key = std::collections::HashMap::new();
    for r in results {
        by_key.insert(r.key.as_str(), r);
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (_, text) in rounds {
        for flag in open_item_places(text) {
            for key in keys_at(&flag, tex_files, entries) {
                let Some(r) = by_key.get(key.as_str()) else {
                    continue;
                };
                let id = format!("{}:{}:{key}", flag.file, crate::jsnum::js_string(flag.line));
                if !matches!(r.status.as_str(), "mismatch" | "not-found" | "unverifiable")
                    || r.reason.as_deref() == Some("offline")
                    || !seen.insert(id)
                {
                    continue;
                }
                let mut data = Map::new();
                data.insert("key".into(), Value::String(key.clone()));
                data.insert("status".into(), Value::String(r.status.clone()));
                out.push(Problem {
                    rule: "reviewer-flagged-reference".to_string(),
                    check: CheckId::References,
                    severity: Severity::Warning,
                    message: format!(
                        "A reviewer note is open on `{key}`, and the reference {}",
                        what(&r.status)
                    ),
                    location: Some(Location {
                        file: Some(flag.file.clone()),
                        line: Some(u32::try_from(index(flag.line)).unwrap_or(u32::MAX)),
                        ..Location::default()
                    }),
                    detail: Some("proofback placed an open reviewer note on this line. Overfull never prints reviewer text; read the note with `proofback show`.".to_string()),
                    fix: Some("Check the entry against the publisher page and fix it with `overfull cite <doi>`, then mark the note done with `proofback resolve`.".to_string()),
                    related: None,
                    evidence: None,
                    data: Some(data),
                });
            }
        }
    }
    out
}
