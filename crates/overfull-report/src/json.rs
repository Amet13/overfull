//! The JSON report with a stable key order (ported from `report/json.ts`).

use crate::shared::{docs_url, sorted_problems};
use overfull_model::{CheckResult, JSON_SCHEMA_VERSION, Problem, Report};
use serde_json::{Map, Value, json};

/// The flat `paper-pipeline/finding/v1` list, in reading order.
fn findings(report: &Report) -> Value {
    let list = sorted_problems(report).into_iter().map(|p| {
        let mut f = Map::new();
        f.insert("tool".into(), json!("overfull"));
        f.insert("rule".into(), json!(p.rule));
        f.insert("severity".into(), json!(p.severity));
        f.insert("message".into(), json!(p.message));
        if let Some(loc) = &p.location {
            // The shared schema has no line without a file and no column without a line.
            if let Some(file) = &loc.file {
                f.insert("file".into(), json!(file));
                if let Some(line) = loc.line {
                    f.insert("line".into(), json!(line));
                    if let Some(column) = loc.column {
                        f.insert("column".into(), json!(column));
                    }
                }
            }
        }
        if let Some(fix) = &p.fix {
            // `fix_hint` is the shared name; `fix` stays for readers of 4.3 and later.
            f.insert("fix".into(), json!(fix));
            f.insert("fix_hint".into(), json!(fix));
        }
        f.insert("docs_url".into(), json!(docs_url(p)));
        Value::Object(f)
    });
    Value::Array(list.collect())
}

/// `sortKeys`: object keys in alphabetical order (JavaScript's default sort, by UTF-16 code
/// unit), recursively.
pub fn sort_keys(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(sort_keys).collect()),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), sort_keys(&map[k]));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn problem(p: &Problem) -> Value {
    // The model serialises a problem in the report's key order; only `data` is sorted.
    let mut value = serde_json::to_value(p).unwrap_or(Value::Null);
    if let (Some(data), Some(map)) = (&p.data, value.as_object_mut()) {
        map.insert("data".into(), sort_keys(&Value::Object(data.clone())));
    }
    value
}

fn check(c: &CheckResult) -> Value {
    let mut out = Map::new();
    out.insert("check".into(), json!(c.check));
    out.insert("status".into(), json!(c.status));
    if let Some(summary) = &c.summary {
        out.insert("summary".into(), json!(summary));
    }
    if let Some(reason) = &c.skipped_reason {
        out.insert("skippedReason".into(), json!(reason));
    }
    if let Some(stats) = &c.stats {
        out.insert("stats".into(), sort_keys(&Value::Object(stats.clone())));
    }
    out.insert(
        "problems".into(),
        Value::Array(c.problems.iter().map(problem).collect()),
    );
    if let Some(omitted) = &c.omitted {
        out.insert(
            "omitted".into(),
            serde_json::to_value(omitted).unwrap_or(Value::Null),
        );
    }
    Value::Object(out)
}

/// Pretty JSON of the `Report`, with a stable key order. `schema_version` (Interop v1)
/// follows `version`.
pub fn format_json(report: &Report) -> String {
    let mut out = Map::new();
    out.insert("tool".into(), json!(report.tool));
    out.insert("version".into(), json!(report.version));
    out.insert("schema_version".into(), json!(JSON_SCHEMA_VERSION));
    if let Some(target) = &report.target {
        out.insert("target".into(), json!(target));
    }
    if let Some(assumed) = &report.assumed {
        let value = serde_json::to_value(assumed).unwrap_or(Value::Null);
        out.insert("assumed".into(), sort_keys(&value));
    }
    out.insert("status".into(), json!(report.status));
    out.insert(
        "checks".into(),
        Value::Array(report.checks.iter().map(check).collect()),
    );
    out.insert("findings".into(), findings(report));
    format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default()
    )
}
