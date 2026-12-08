//! SARIF 2.1.0 for GitHub code scanning (ported from `report/sarif.ts`).
//!
//! GitHub's requirements: a result needs at least one location with a physicalLocation, a
//! relative artifactLocation.uri and a region.startLine, or code scanning does not show it.
//! So a problem without a file (PDF, venue and most reference findings) gets the project's
//! main file at line 1; with no file to fall back on it has no location and GitHub will not
//! display it.

use crate::shared::{one_line, sorted_problems};
use crate::text::truncate_units;
use overfull_model::{Location, Problem, Report, RuleInfo, Severity};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

const SITE: &str = "https://amet13.github.io/overfull/";
const SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";

#[derive(Debug, Clone, Default)]
pub struct SarifOptions {
    /// Prefix for file paths: the project directory relative to the repository root.
    pub root: Option<String>,
    /// File for problems that have none (default: `report.assumed.main`, else no location).
    pub fallback_file: Option<String>,
}

const fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
    }
}

fn join_path(root: Option<&str>, file: &str) -> String {
    let f = file.replace('\\', "/");
    let f = f.strip_prefix("./").unwrap_or(&f);
    match root {
        None | Some("" | "." | "./") => f.to_string(),
        Some(root) => format!("{}/{f}", root.trim_end_matches('/')),
    }
}

fn message_of(p: &Problem) -> String {
    let page = match (
        &p.location,
        p.location.as_ref().and_then(|l| l.file.as_deref()),
    ) {
        (
            Some(Location {
                page: Some(page), ..
            }),
            None | Some(""),
        ) if *page != 0 => {
            format!("Page {page}: ")
        }
        _ => String::new(),
    };
    let text = format!("{page}{}", one_line(&p.message));
    match p.fix.as_deref().filter(|f| !f.is_empty()) {
        Some(fix) => format!("{text} Fix: {}", one_line(fix)),
        None => text,
    }
}

/// `encodeURIComponent`.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn rule_descriptor(id: &str, problem: &Problem, info: Option<&RuleInfo>) -> Value {
    let title = info.map_or_else(|| one_line(&problem.message), |i| i.title.clone());
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("name".into(), json!(id));
    out.insert(
        "shortDescription".into(),
        json!({ "text": truncate_units(&title, 1024) }),
    );
    if let Some(info) = info {
        out.insert("fullDescription".into(), json!({ "text": info.summary }));
        if !info.fix.is_empty() {
            out.insert("help".into(), json!({ "text": info.fix }));
        }
    }
    out.insert(
        "helpUri".into(),
        json!(format!("{SITE}rules/{}/", encode_uri_component(id))),
    );
    out.insert(
        "defaultConfiguration".into(),
        json!({ "level": level(info.map_or(problem.severity, |i| i.severity)) }),
    );
    let check =
        serde_json::to_value(info.map_or(problem.check, |i| i.check)).unwrap_or(Value::Null);
    out.insert("properties".into(), json!({ "tags": [check] }));
    Value::Object(out)
}

/// The SARIF region of a location (Interop v1, section 4): startLine always (1 when unknown,
/// which GitHub needs), the other three only when the location has them. SARIF endColumn is
/// exclusive, like `end_column`, so the values carry over.
fn region(line: Option<u32>, loc: Option<&Location>) -> Value {
    let Some(line) = line.filter(|l| *l != 0) else {
        return json!({ "startLine": 1 });
    };
    let mut out = Map::new();
    out.insert("startLine".into(), json!(line));
    if let Some(column) = loc.and_then(|l| l.column).filter(|c| *c != 0) {
        out.insert("startColumn".into(), json!(column));
    }
    if let Some(end_line) = loc.and_then(|l| l.end_line).filter(|l| *l != 0) {
        out.insert("endLine".into(), json!(end_line));
        if let Some(end_column) = loc.and_then(|l| l.end_column).filter(|c| *c != 0) {
            out.insert("endColumn".into(), json!(end_column));
        }
    }
    Value::Object(out)
}

/// A SARIF 2.1.0 log (one run) for the report, as a JSON string with a trailing newline.
/// `rule_info` looks a rule up by id (the registry of every check).
pub fn format_sarif(
    report: &Report,
    opts: &SarifOptions,
    rule_info: &dyn Fn(&str) -> Option<RuleInfo>,
) -> String {
    let problems = sorted_problems(report);
    let fallback = opts
        .fallback_file
        .as_deref()
        .or_else(|| report.assumed.as_ref().map(|a| a.main.as_str()));
    let mut ids: Vec<&str> = Vec::new();
    let mut first: HashMap<&str, &Problem> = HashMap::new();
    for p in &problems {
        if !first.contains_key(p.rule.as_str()) {
            first.insert(p.rule.as_str(), p);
            ids.push(p.rule.as_str());
        }
    }
    let results: Vec<Value> = problems
        .iter()
        .map(|p| {
            let own_file = p.location.as_ref().and_then(|l| l.file.as_deref());
            let file = own_file.or(fallback);
            let loc = p
                .location
                .as_ref()
                .filter(|l| l.file.as_deref().is_some_and(|f| !f.is_empty()));
            let mut result = Map::new();
            result.insert("ruleId".into(), json!(p.rule));
            result.insert(
                "ruleIndex".into(),
                json!(ids.iter().position(|i| *i == p.rule).unwrap_or(0)),
            );
            result.insert("level".into(), json!(level(p.severity)));
            result.insert("message".into(), json!({ "text": message_of(p) }));
            if let Some(file) = file.filter(|f| !f.is_empty()) {
                result.insert(
                    "locations".into(),
                    json!([{
                        "physicalLocation": {
                            "artifactLocation": {
                                "uri": join_path(opts.root.as_deref(), file),
                                "uriBaseId": "%SRCROOT%",
                            },
                            "region": region(loc.and_then(|l| l.line), loc),
                        }
                    }]),
                );
            }
            Value::Object(result)
        })
        .collect();
    let rules: Vec<Value> = ids
        .iter()
        .map(|id| rule_descriptor(id, first[id], rule_info(id).as_ref()))
        .collect();
    let log = json!({
        "$schema": SCHEMA,
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "overfull",
                "version": report.version,
                "informationUri": SITE,
                "rules": rules,
            } },
            "results": results,
        }],
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&log).unwrap_or_default()
    )
}
