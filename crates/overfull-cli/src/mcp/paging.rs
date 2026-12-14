//! `mcp/paging.ts`: the `check` tool's output schema and paging through a long report rule by
//! rule.

use super::{base64url, from_base64url};
use crate::config::CHECK_IDS;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

type Json = Map<String, Value>;

/// Where a page starts: the rule and how many of its problems come before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub rule: String,
    pub skip: u64,
}

static RULE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").expect("static pattern"));
static CURSOR_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([a-z0-9-]{1,64}):([0-9]{1,7})$").expect("static pattern"));
static CURSOR_CHARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{1,200}$").expect("static pattern"));

/// An opaque cursor: base64url of `rule:skip`.
#[must_use]
pub fn encode_cursor(c: &Cursor) -> String {
    base64url(format!("{}:{}", c.rule, c.skip).as_bytes())
}

/// The cursor `encode_cursor` made, or `None` for anything else.
#[must_use]
pub fn decode_cursor(s: &str) -> Option<Cursor> {
    if !CURSOR_CHARS.is_match(s) {
        return None;
    }
    let text = String::from_utf8_lossy(&from_base64url(s)).into_owned();
    let m = CURSOR_TEXT.captures(&text)?;
    if !RULE_ID.is_match(&m[1]) {
        return None;
    }
    Some(Cursor {
        rule: m[1].to_string(),
        skip: m[2].parse().ok()?,
    })
}

fn as_object(v: &Value) -> Option<&Json> {
    v.as_object()
}

fn list(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn rule_of(p: &Value) -> Option<&Value> {
    as_object(p)?.get("rule")
}

fn is_rule(p: &Value, rule: &str) -> bool {
    rule_of(p).and_then(Value::as_str) == Some(rule)
}

fn valid_rule(e: &Json) -> Option<&str> {
    e.get("rule")
        .and_then(Value::as_str)
        .filter(|r| RULE_ID.is_match(r))
}

/// Adds a cursor to every `omitted` entry of a report cut down to the first problems of each
/// rule: the cursor lists that rule's problems after the ones shown.
#[must_use]
pub fn with_cursors(report: &Json) -> Json {
    let mut out = report.clone();
    if let Some(checks) = report.get("checks") {
        let mapped: Vec<Value> = list(Some(checks))
            .iter()
            .map(|c| {
                let Some(o) = as_object(c) else {
                    return c.clone();
                };
                let Some(Value::Array(omitted)) = o.get("omitted") else {
                    return c.clone();
                };
                let problems = list(o.get("problems"));
                let mut o2 = o.clone();
                o2.insert(
                    "omitted".into(),
                    Value::Array(
                        omitted
                            .iter()
                            .map(|x| {
                                let Some(e) = as_object(x) else {
                                    return x.clone();
                                };
                                let Some(rule) = valid_rule(e) else {
                                    return x.clone();
                                };
                                let shown = problems.iter().filter(|p| is_rule(p, rule)).count();
                                let mut e2 = e.clone();
                                e2.insert(
                                    "cursor".into(),
                                    encode_cursor(&Cursor {
                                        rule: rule.to_string(),
                                        skip: shown as u64,
                                    })
                                    .into(),
                                );
                                Value::Object(e2)
                            })
                            .collect(),
                    ),
                );
                Value::Object(o2)
            })
            .collect();
        out.insert("checks".into(), Value::Array(mapped));
    }
    out
}

/// One page of a report that holds only the problems of `cursor.rule` (`check --rule`): at most
/// `max` of them (0: all) after the first `cursor.skip`.
#[must_use]
pub fn page_of(report: &Json, cursor: &Cursor, max: u64) -> Json {
    let total = list(report.get("checks"))
        .iter()
        .flat_map(|c| list(as_object(c).and_then(|o| o.get("problems"))))
        .filter(|p| is_rule(p, &cursor.rule))
        .count() as u64;
    let end = if max > 0 { cursor.skip + max } else { total };
    let next = (end < total).then(|| {
        encode_cursor(&Cursor {
            rule: cursor.rule.clone(),
            skip: end,
        })
    });
    let mut seen = 0u64;
    let checks: Vec<Value> = list(report.get("checks"))
        .iter()
        .map(|c| {
            let Some(o) = as_object(c) else {
                return c.clone();
            };
            let mut kept: Vec<Value> = Vec::new();
            let mut left = 0u64;
            let mut severity: Option<Value> = None;
            for p in list(o.get("problems")) {
                if !is_rule(p, &cursor.rule) {
                    kept.push(p.clone());
                    continue;
                }
                let i = seen;
                seen += 1;
                if i >= cursor.skip && i < end {
                    kept.push(p.clone());
                } else {
                    left += 1;
                    severity = as_object(p).and_then(|q| q.get("severity")).cloned();
                }
            }
            // The other rules, left out by `--rule`: each cursor lists one from its start.
            let mut omitted: Vec<Value> = list(o.get("omitted"))
                .iter()
                .map(|x| {
                    let Some(e) = as_object(x) else {
                        return x.clone();
                    };
                    let Some(rule) = valid_rule(e) else {
                        return x.clone();
                    };
                    let mut e2 = e.clone();
                    e2.insert(
                        "cursor".into(),
                        encode_cursor(&Cursor {
                            rule: rule.to_string(),
                            skip: 0,
                        })
                        .into(),
                    );
                    Value::Object(e2)
                })
                .collect();
            if left > 0 {
                let mut m = Map::new();
                m.insert("rule".into(), cursor.rule.clone().into());
                // `severity: undefined` is dropped by JSON.stringify.
                if let Some(s) = severity {
                    m.insert("severity".into(), s);
                }
                m.insert("count".into(), left.into());
                if let Some(n) = &next {
                    m.insert("cursor".into(), n.clone().into());
                }
                omitted.push(Value::Object(m));
            }
            let mut rest = o.clone();
            rest.shift_remove("omitted");
            rest.insert("problems".into(), Value::Array(kept));
            if !omitted.is_empty() {
                rest.insert("omitted".into(), Value::Array(omitted));
            }
            Value::Object(rest)
        })
        .collect();
    let mut out = report.clone();
    out.insert("checks".into(), Value::Array(checks));
    let mut page = Map::new();
    page.insert("rule".into(), cursor.rule.clone().into());
    page.insert("from".into(), (cursor.skip + 1).into());
    page.insert("to".into(), end.min(total).into());
    page.insert("of".into(), total.into());
    if let Some(n) = next {
        page.insert("next".into(), n.into());
    }
    out.insert("page".into(), Value::Object(page));
    out
}

/// The `check` tool's `outputSchema`: the report of `overfull check --json` as the tool returns
/// it (no `evidence`), with the paging fields.
#[must_use]
pub fn report_output_schema() -> Value {
    let str_ = json!({ "type": "string" });
    let int = json!({ "type": "integer" });
    let severity = json!({ "type": "string", "enum": ["error", "warning", "info"] });
    let ids: Vec<Value> = CHECK_IDS.iter().map(|c| (*c).into()).collect();
    let problem = json!({
        "type": "object",
        "properties": {
            "rule": str_,
            "check": { "type": "string", "enum": ids },
            "severity": severity,
            "message": str_,
            "location": {
                "type": "object",
                "properties": {
                    "file": str_, "line": int, "column": int,
                    "end_line": int, "end_column": int, "page": int
                }
            },
            "detail": str_,
            "fix": str_,
            "related": int,
            "data": { "type": "object" }
        },
        "required": ["rule", "check", "severity", "message"]
    });
    json!({
        "type": "object",
        "properties": {
            "tool": { "type": "string", "enum": ["overfull"] },
            "version": str_,
            "schema_version": int,
            "target": str_,
            "assumed": {
                "type": "object",
                "properties": {
                    "main": str_,
                    "mainSource": str_,
                    "jobname": str_,
                    "profile": str_,
                    "profileHow": str_,
                    "bib": { "type": "array", "items": str_ }
                },
                "required": ["main", "mainSource", "jobname", "profile", "bib"]
            },
            "status": { "type": "string", "enum": ["pass", "warn", "fail", "skipped", "incomplete"] },
            "checks": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "check": { "type": "string", "enum": ids },
                        "status": { "type": "string", "enum": ["pass", "warn", "fail", "skipped"] },
                        "summary": str_,
                        "skippedReason": str_,
                        "stats": { "type": "object", "additionalProperties": { "type": "number" } },
                        "problems": { "type": "array", "items": problem },
                        "omitted": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "rule": str_,
                                    "severity": severity,
                                    "count": int,
                                    "cursor": {
                                        "type": "string",
                                        "description": "Pass it to check, with the same other arguments, for the next problems of this rule."
                                    }
                                },
                                "required": ["rule", "severity", "count"]
                            }
                        }
                    },
                    "required": ["check", "status", "problems"]
                }
            },
            "page": {
                "type": "object",
                "description": "Present when check was called with a cursor: the problems of `rule` numbered `from` to `to` of `of`; `next` is the cursor of the next page.",
                "properties": { "rule": str_, "from": int, "to": int, "of": int, "next": str_ },
                "required": ["rule", "from", "to", "of"]
            }
        },
        "required": ["tool", "version", "schema_version", "status", "checks"]
    })
}
