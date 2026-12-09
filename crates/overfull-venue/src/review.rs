//! `review-records-in-source`, ported from `review-records.ts`: review records in a project
//! prepared for submission. Only paths are reported, never reviewer text or names.

use crate::context::VenueContext;
use crate::types::{ReviewRecords, VenueProfile};
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value};

/// The most of one round file the rule reads; a larger file is not parsed.
pub const MAX_ROUND_BYTES: usize = 2 * 1024 * 1024;

const NOTES: [&str; 2] = ["notes/reviews.md", "notes/response.md"];

/// A proofback round file, whose text the caller passes in `VenueContext.review_rounds`.
#[must_use]
pub fn is_review_round_file(path: &str) -> bool {
    path.strip_prefix(".proofback/rounds/")
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

/// The paths to report, in a stable order: `.proofback/` once, then the files.
#[must_use]
pub fn review_record_paths(files: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if files.iter().any(|f| f.starts_with(".proofback/")) {
        out.push(".proofback/".to_string());
    }
    for n in NOTES {
        if files.iter().any(|f| f == n) {
            out.push(n.to_string());
        }
    }
    for f in files {
        if f.to_ascii_lowercase().ends_with("-answered.pdf") {
            out.push(f.clone());
        }
    }
    out
}

/// True when a round file names reviewers: `round.anonymized` is not true and at least one
/// item has a non-blank `author`. A file that is too big or is not JSON names nobody.
#[must_use]
pub fn round_names_reviewers(text: &str) -> bool {
    if text.encode_utf16().count() > MAX_ROUND_BYTES {
        return false;
    }
    let Ok(doc) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    if doc.get("round").and_then(|r| r.get("anonymized")) == Some(&Value::Bool(true)) {
        return false;
    }
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return false;
    };
    items.iter().any(|i| {
        i.get("author")
            .and_then(Value::as_str)
            .is_some_and(|a| !a.trim_matches(crate::tex::is_js_space).is_empty())
    })
}

/// `review-records-in-source` problems.
#[must_use]
pub fn review_record_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    if profile.review_records == Some(ReviewRecords::Ignore) {
        return Vec::new();
    }
    let arxiv = profile.arxiv == Some(true);
    let anonymous = profile.anonymous == Some(true);
    if !arxiv && !anonymous {
        return Vec::new();
    }
    let paths = review_record_paths(ctx.files.unwrap_or(&[]));
    if paths.is_empty() {
        return Vec::new();
    }
    let named = anonymous
        && ctx
            .review_rounds
            .unwrap_or(&[])
            .iter()
            .any(|r| round_names_reviewers(&r.text));
    paths
        .into_iter()
        .map(|path| {
            let error = named && path == ".proofback/";
            let place = if arxiv {
                "Leave it out of the source you upload to arXiv"
            } else {
                "Leave it out of the source you submit"
            };
            let fix = if error {
                "A round in `.proofback/` names its reviewers. Build the upload from a clean copy without `.proofback/`, or re-import with `proofback import --anonymize-authors`."
            } else {
                "Build the upload from a list of files that leaves this path out, or set `venue.reviewRecords: ignore` in overfull.yml if it is not a review record."
            };
            let mut data = Map::new();
            data.insert("path".into(), Value::String(path.clone()));
            Problem {
                rule: "review-records-in-source".into(),
                check: CheckId::Venue,
                severity: if error {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                message: format!("{path} holds review records. {place}"),
                location: Some(Location {
                    file: Some(path),
                    ..Location::default()
                }),
                detail: None,
                fix: Some(fix.into()),
                related: None,
                evidence: None,
                data: Some(data),
            }
        })
        .collect()
}
