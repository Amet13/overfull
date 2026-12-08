//! Limiting a report to fewer problems (ported from `report/limit.ts`).

use overfull_model::{CheckResult, Omitted, Problem, Report};
use std::collections::{HashMap, HashSet};

/// The report with at most `max` problems of each rule in each check: the first ones, in the
/// check's order. Each check lists what it left out in `omitted`. Statuses are not
/// recomputed, and `tally` counts the omitted problems too, so the result says the same as
/// the full report in fewer words. `max` below 1 keeps every problem. With `above`, only
/// rules with more than `above` problems in a check are cut down to `max`.
pub fn limit_problems(report: &Report, max: f64, above: Option<u32>) -> Report {
    if max.is_nan() || max < 1.0 {
        return report.clone();
    }
    let above = above.unwrap_or(0);
    Report {
        checks: report
            .checks
            .iter()
            .map(|c| {
                let counts = count_rules(&c.problems);
                omit(c, |p, n| {
                    f64::from(n) > max && counts.get(p.rule.as_str()).copied().unwrap_or(0) > above
                })
            })
            .collect(),
        ..report.clone()
    }
}

/// The report with only the problems of `rules`; each check counts the others in `omitted`,
/// so the status, the tally and the exit code still say the same as the full report.
pub fn only_rules(report: &Report, rules: &[String]) -> Report {
    let wanted: HashSet<&str> = rules.iter().map(String::as_str).collect();
    Report {
        checks: report
            .checks
            .iter()
            .map(|c| omit(c, |p, _| !wanted.contains(p.rule.as_str())))
            .collect(),
        ..report.clone()
    }
}

fn count_rules(problems: &[Problem]) -> HashMap<&str, u32> {
    let mut counts = HashMap::new();
    for p in problems {
        *counts.entry(p.rule.as_str()).or_insert(0) += 1;
    }
    counts
}

/// The check without the problems `drop` picks (`n`: the problem's place in its rule).
fn omit(check: &CheckResult, drop: impl Fn(&Problem, u32) -> bool) -> CheckResult {
    let mut seen: HashMap<&str, u32> = HashMap::new();
    let mut kept: Vec<Problem> = Vec::new();
    let mut omitted: Vec<Omitted> = Vec::new();
    for p in &check.problems {
        let n = seen.entry(p.rule.as_str()).or_insert(0);
        *n += 1;
        if !drop(p, *n) {
            kept.push(p.clone());
            continue;
        }
        match omitted.iter_mut().find(|o| o.rule == p.rule) {
            Some(o) => o.count += 1,
            None => omitted.push(Omitted {
                rule: p.rule.clone(),
                severity: p.severity,
                count: 1,
            }),
        }
    }
    if omitted.is_empty() {
        return check.clone();
    }
    let mut all = check.omitted.clone().unwrap_or_default();
    all.extend(omitted);
    CheckResult {
        problems: kept,
        omitted: Some(all),
        ..check.clone()
    }
}

/// "25 more undefined-reference" lines for a check, one per rule left out.
pub fn omitted_lines(check: &CheckResult, code: impl Fn(&str) -> String) -> Vec<String> {
    check
        .omitted
        .iter()
        .flatten()
        .map(|o| format!("{} more {} in {}", o.count, code(&o.rule), id_name(check)))
        .collect()
}

fn id_name(check: &CheckResult) -> String {
    serde_json::to_value(check.check)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}
