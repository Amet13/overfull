//! Merging findings that two checks report about the same thing (ported from
//! `report/dedupe.ts`).

use overfull_log::output_summary;
use overfull_model::{CheckId, CheckResult, CheckStatus, Problem, status_of};
use serde_json::Value;
use std::collections::HashSet;

/// `String(value)` for the JSON values a problem's `data` holds.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn key_of(p: &Problem) -> String {
    js_string(p.data.as_ref().and_then(|d| d.get("key")))
}

/// Removes findings that two checks report about the same thing, so each problem appears
/// once. A cited key with no .bib entry is reported by the log (`undefined-citation`,
/// output) and by the bibliography (`citation-key-missing`, references); the second carries
/// the fix, so the log's copy is dropped. The output check's status and summary are
/// recomputed.
pub fn merge_duplicate_findings(checks: &mut [CheckResult]) {
    let Some(refs) = checks.iter().find(|c| c.check == CheckId::References) else {
        return;
    };
    let missing: HashSet<String> = refs
        .problems
        .iter()
        .filter(|p| p.rule == "citation-key-missing")
        .map(key_of)
        .collect();
    if missing.is_empty() {
        return;
    }
    let Some(output) = checks.iter_mut().find(|c| c.check == CheckId::Output) else {
        return;
    };
    let before = output.problems.len();
    output
        .problems
        .retain(|p| !(p.rule == "undefined-citation" && missing.contains(&key_of(p))));
    if output.problems.len() == before {
        return;
    }
    if output.status != CheckStatus::Skipped {
        output.status = status_of(&output.problems);
        output.summary = Some(output_summary(&output.problems));
    }
}

/// Adds the PDF's "??"/"[?]" findings to the output check, except those the log already
/// explains (an undefined reference or citation), to avoid double counting.
pub fn merge_output(output: &CheckResult, pdf_problems: &[Problem]) -> CheckResult {
    let has = |needles: [&str; 2]| {
        output
            .problems
            .iter()
            .any(|p| needles.iter().any(|n| p.rule.contains(n)))
    };
    let extra: Vec<Problem> = pdf_problems
        .iter()
        .filter(|p| {
            if p.rule == "pdf-unresolved-reference" {
                !has(["undefined-reference", "reference-undefined"])
            } else {
                !has(["undefined-citation", "citation-undefined"])
            }
        })
        .cloned()
        .collect();
    if extra.is_empty() {
        return output.clone();
    }
    let mut problems = output.problems.clone();
    problems.extend(extra);
    // The log's summary ("No problems found…") no longer describes the merged list.
    CheckResult {
        status: status_of(&problems),
        summary: Some(output_summary(&problems)),
        problems,
        ..output.clone()
    }
}
