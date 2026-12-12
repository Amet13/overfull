//! The `figure-text-too-small` check, ported from `pdf/small-text.ts`.

use crate::js::{num_text, num_value};
use crate::types::PdfFacts;
use overfull_model::{CheckId, Location, Problem, RuleInfo, Severity};
use serde_json::{Map, json};
use std::cmp::Ordering;

/// The rule of this check, for `overfull explain`.
#[must_use]
pub fn small_text_rules() -> Vec<RuleInfo> {
    vec![RuleInfo {
        id: "figure-text-too-small".into(),
        check: CheckId::Output,
        severity: Severity::Warning,
        title: "Text in a figure is too small to read".into(),
        summary: "Several text items in the PDF are set below 5 pt (axis labels, legends, tick labels). That is unreadable in print and on a laptop at normal zoom, and reviewers notice it. It usually means a wide figure was drawn at full size and then scaled down to the column width.".into(),
        fix: "Draw the figure at its final size (for matplotlib, `figsize` near the column width, about 3.3 in for one column) and set font sizes of 7 pt or more, or enlarge the labels. Check the smallest size with `pdffonts` and a zoomed look at the page.".into(),
        corpus: None,
    }]
}

/// Fewer small items than this are footnote marks and script levels, not a figure problem.
const MIN_ITEMS: usize = 3;

/// One `figure-text-too-small` problem when at least three text items are set below `min_pt`
/// (default 5 pt). Silent when the page text was not measured.
#[must_use]
pub fn small_text_problems(facts: &PdfFacts, min_pt: Option<f64>) -> Vec<Problem> {
    let min_pt = min_pt.unwrap_or(5.0);
    let mut hits: Vec<(f64, &str, u32)> = facts
        .pages
        .iter()
        .flat_map(|p| {
            p.small_text
                .iter()
                .flatten()
                .filter(|t| t.size_pt < min_pt)
                .map(|t| (t.size_pt, t.text.as_str(), p.number))
        })
        .collect();
    if hits.len() < MIN_ITEMS {
        return Vec::new();
    }
    hits.sort_by(|a, b| {
        let d = a.0 - b.0;
        if d == 0.0 || d.is_nan() {
            a.2.cmp(&b.2)
        } else if d < 0.0 {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    });
    let (size, text, page) = hits[0];
    let mut pages: Vec<u32> = hits.iter().map(|h| h.2).collect();
    pages.sort_unstable();
    pages.dedup();
    let shown = pages
        .iter()
        .take(8)
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
        + if pages.len() > 8 { ", …" } else { "" };
    let mut data = Map::new();
    data.insert("minPt".into(), num_value(min_pt));
    data.insert("pages".into(), json!(pages));
    data.insert("smallestPt".into(), num_value(size));
    vec![Problem {
        rule: "figure-text-too-small".into(),
        check: CheckId::Output,
        severity: Severity::Warning,
        location: Some(Location {
            page: Some(page),
            ..Location::default()
        }),
        message: format!(
            "{} text items below {} pt (smallest: {} pt, \"{}\", page {})",
            hits.len(),
            num_text(min_pt),
            num_text(size),
            text,
            page
        ),
        detail: Some(format!("Pages {shown}. Text this small is unreadable at print size; it is usually a figure scaled down to fit the column.")),
        fix: Some("Draw the figure at its final size and use font sizes of 7 pt or more (matplotlib: `figsize` near the column width, `font.size` 7-8).".into()),
        related: None,
        evidence: None,
        data: Some(data),
    }]
}
