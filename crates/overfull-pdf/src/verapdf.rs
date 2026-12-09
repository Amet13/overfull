//! The veraPDF report parser, ported 1:1 from `pdf/verapdf.ts`: XML (`--format xml`/`mrr`) and
//! JSON (`--format json`). It never fails: unreadable input yields `error`.

use crate::js::{WS, trim};
use crate::types::{JsNumber, VeraPdfFailure, VeraPdfResult};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

const MAX_CONTEXTS: usize = 3;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("pattern")
}

static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"([A-Za-z0-9_:-]{{1,64}})[{WS}]{{0,8}}=[{WS}]{{0,8}}(?:"([^"]*)"|'([^']*)')"#
    ))
});
static VALIDATION_REPORT: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?s)<validationReport(?-u:\b)([^>]*)>(.*?)</validationReport>"));
static DETAILS: LazyLock<Regex> = LazyLock::new(|| re(r"<details(?-u:\b)([^>]*)>"));
static RULE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?s)<rule(?-u:\b)([^>]*?)(?:/>|>(.*?)</rule>)"));
static CHECK: LazyLock<Regex> = LazyLock::new(|| re(r"<check(?-u:\b)"));
static PAGE: LazyLock<Regex> = LazyLock::new(|| re(r"(?-u:\b)pages\[([0-9]+)\]"));
static DECIMAL: LazyLock<Regex> = LazyLock::new(|| re(r"&#([0-9]+);"));
static HEX: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)&#x([0-9a-f]+);"));

// ---- JavaScript value semantics ------------------------------------------------------------

fn is_obj(v: &Value) -> bool {
    v.is_object()
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `Number.prototype.toString` for a finite number.
fn number_string(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    let sign = if n < 0.0 { "-" } else { "" };
    let sci = format!("{:e}", n.abs());
    let (mantissa, exp) = sci.split_once('e').expect("exponent");
    let exp: i32 = exp.parse().expect("exponent digits");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = i32::try_from(digits.len()).expect("digits");
    let point = exp + 1; // position of the decimal point relative to the digits
    let body = if k <= point && point <= 21 {
        format!(
            "{digits}{}",
            "0".repeat(usize::try_from(point - k).expect("zeros"))
        )
    } else if 0 < point && point <= 21 {
        let at = usize::try_from(point).expect("point");
        format!("{}.{}", &digits[..at], &digits[at..])
    } else if -6 < point && point <= 0 {
        format!(
            "0.{}{digits}",
            "0".repeat(usize::try_from(-point).expect("zeros"))
        )
    } else {
        let e = point - 1;
        let sign_e = if e < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{digits}e{sign_e}{}", e.abs())
        } else {
            format!("{}.{}e{sign_e}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    format!("{sign}{body}")
}

/// `String(v)` for a JSON value (`null` inside arrays joins as an empty string).
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_string(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `Number.parseInt(s, 10)`; `None` for NaN or an infinite result.
fn parse_int(s: &str) -> Option<f64> {
    let s = s.trim_start_matches(crate::js::is_js_space);
    let (negative, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let n: f64 = digits.parse().ok()?;
    if !n.is_finite() {
        return None;
    }
    Some(if negative && n != 0.0 { -n } else { n })
}

/// `num`: a number as it is, anything else through `parseInt(String(v ?? ''))`.
fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64().filter(|f| f.is_finite()),
        None | Some(Value::Null) => None,
        Some(other) => parse_int(&js_string(other)),
    }
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => trim(s).to_string(),
        _ => String::new(),
    }
}

fn as_array(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(items)) => items.iter().collect(),
        None | Some(Value::Null) => vec![],
        Some(other) => vec![other],
    }
}

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_object().and_then(|o| o.get(key))
}

/// `a ?? b` on optional JSON values (null counts as missing).
fn nullish<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    match a {
        None | Some(Value::Null) => b,
        some => some,
    }
}

// ---- XML ----------------------------------------------------------------------------------

/// `codePointText`: out of range or a lone surrogate half gives U+FFFD.
fn code_point_text(n: Option<u32>) -> char {
    n.and_then(char::from_u32).unwrap_or('\u{FFFD}')
}

/// `stripCdata`: replaces each CDATA section by its content; an unclosed one stays.
fn strip_cdata(s: &str) -> String {
    const OPEN: &str = "<![CDATA[";
    let mut out = String::new();
    let mut i = 0;
    while let Some(start) = s[i..].find(OPEN).map(|p| p + i) {
        let Some(end) = s[start + OPEN.len()..]
            .find("]]>")
            .map(|p| p + start + OPEN.len())
        else {
            break;
        };
        out.push_str(&s[i..start]);
        out.push_str(&s[start + OPEN.len()..end]);
        i = end + 3;
    }
    out.push_str(&s[i..]);
    out
}

fn decode_xml(s: &str) -> String {
    let s = strip_cdata(s)
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    let s = DECIMAL.replace_all(&s, |c: &regex::Captures| {
        code_point_text(c[1].parse::<u32>().ok()).to_string()
    });
    let s = HEX.replace_all(&s, |c: &regex::Captures| {
        code_point_text(u32::from_str_radix(&c[1], 16).ok()).to_string()
    });
    trim(&s.replace("&amp;", "&")).to_string()
}

fn attrs(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for m in ATTR.captures_iter(tag) {
        let name = &m[1];
        if name == "__proto__" {
            continue; // assigning a string to `__proto__` does nothing in JavaScript
        }
        let value = m.get(2).or_else(|| m.get(3)).map_or("", |v| v.as_str());
        out.insert(name.to_string(), decode_xml(value));
    }
    out
}

fn child_text(xml: &str, name: &str) -> String {
    let pattern = format!(r"(?s)<{name}(?:[{WS}][^>]*)?>(.*?)</{name}>");
    re(&pattern)
        .captures(xml)
        .map_or_else(String::new, |m| decode_xml(&m[1]))
}

/// 1-based page of a context such as `root/document[0]/pages[31]/contentStream[0]` (→ 32).
#[must_use]
pub fn context_page(context: &str) -> Option<f64> {
    PAGE.captures(context)
        .map(|m| m[1].parse::<f64>().unwrap_or(f64::INFINITY) + 1.0)
}

fn sorted_unique(mut pages: Vec<f64>) -> Vec<f64> {
    pages.sort_by(|a, b| a.partial_cmp(b).expect("no NaN"));
    pages.dedup();
    pages
}

fn with_pages(mut f: VeraPdfFailure, all: &[String]) -> VeraPdfFailure {
    let pages = sorted_unique(all.iter().filter_map(|c| context_page(c)).collect());
    if !pages.is_empty() {
        f.pages = Some(pages.into_iter().map(JsNumber).collect());
    }
    f
}

/// Merges failures of the same clause (several test numbers) into one entry.
fn merge_by_clause(failures: Vec<VeraPdfFailure>) -> Vec<VeraPdfFailure> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut merged: Vec<VeraPdfFailure> = Vec::new();
    for f in failures {
        let key = format!(
            "{}|{}|{}",
            f.specification,
            f.clause,
            f.test_number
                .map_or_else(String::new, |n| number_string(n.0))
        );
        if let Some(&at) = index.get(&key) {
            let prev = &mut merged[at];
            prev.failed_checks = JsNumber(prev.failed_checks.0 + f.failed_checks.0);
            prev.contexts.extend(f.contexts);
            prev.contexts.truncate(MAX_CONTEXTS);
            let both: Vec<f64> = prev
                .pages
                .iter()
                .flatten()
                .chain(f.pages.iter().flatten())
                .map(|p| p.0)
                .collect();
            let pages = sorted_unique(both);
            if !pages.is_empty() {
                prev.pages = Some(pages.into_iter().map(JsNumber).collect());
            }
        } else {
            index.insert(key, merged.len());
            merged.push(f);
        }
    }
    merged
}

fn at_least_one(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX).max(1))
}

fn error_result(message: impl Into<String>) -> VeraPdfResult {
    VeraPdfResult {
        compliant: false,
        profile: None,
        statement: None,
        passed_rules: None,
        failed_rules: None,
        failed_checks: None,
        failures: vec![],
        error: Some(message.into()),
    }
}

fn finish(
    compliant: bool,
    failures: Vec<VeraPdfFailure>,
    profile: &str,
    statement: &str,
    counts: [Option<f64>; 3],
) -> VeraPdfResult {
    VeraPdfResult {
        compliant,
        profile: (!profile.is_empty()).then(|| profile.to_string()),
        statement: (!statement.is_empty()).then(|| statement.to_string()),
        passed_rules: counts[0].map(JsNumber),
        failed_rules: counts[1].map(JsNumber),
        failed_checks: counts[2].map(JsNumber),
        failures: merge_by_clause(failures),
        error: None,
    }
}

fn parse_xml(xml: &str) -> VeraPdfResult {
    let Some(vr) = VALIDATION_REPORT.captures(xml) else {
        let mut exception = child_text(xml, "exceptionMessage");
        if exception.is_empty() {
            exception = child_text(xml, "message");
        }
        return error_result(if exception.is_empty() {
            "No <validationReport> element found in veraPDF output".to_string()
        } else {
            exception
        });
    };
    let head = attrs(vr.get(1).map_or("", |m| m.as_str()));
    let body = vr.get(2).map_or("", |m| m.as_str());
    let d = attrs(
        DETAILS
            .captures(body)
            .and_then(|m| m.get(1))
            .map_or("", |m| m.as_str()),
    );
    let mut failures = Vec::new();
    for m in RULE.captures_iter(body) {
        let a = attrs(m.get(1).map_or("", |x| x.as_str()));
        if a.get("status")
            .is_some_and(|s| !s.is_empty() && s != "failed")
        {
            continue;
        }
        let inner = m.get(2).map_or("", |x| x.as_str());
        let mut all: Vec<String> = Vec::new();
        for chunk in CHECK.split(inner).skip(1) {
            let (Some(close), Some(gt)) = (chunk.find("</check>"), chunk.find('>')) else {
                continue;
            };
            if gt > close || !chunk[..gt].contains("status=\"failed\"") {
                continue;
            }
            let ctx = child_text(&chunk[gt + 1..close], "context");
            if !ctx.is_empty() {
                all.push(ctx);
            }
        }
        let contexts: Vec<String> = all.iter().take(MAX_CONTEXTS).cloned().collect();
        let attr_num = |k: &str| a.get(k).and_then(|v| parse_int(v));
        let mut failure = with_pages(
            VeraPdfFailure {
                specification: a.get("specification").cloned().unwrap_or_default(),
                clause: a.get("clause").cloned().unwrap_or_default(),
                test_number: None,
                description: child_text(inner, "description"),
                failed_checks: JsNumber(
                    attr_num("failedChecks").unwrap_or_else(|| at_least_one(all.len())),
                ),
                contexts,
                pages: None,
            },
            &all,
        );
        failure.test_number = attr_num("testNumber").map(JsNumber);
        failures.push(failure);
    }
    let compliant_attr = head.get("isCompliant").or_else(|| head.get("compliant"));
    let compliant = match compliant_attr {
        Some(v) => v == "true",
        None => failures.is_empty(),
    };
    let count = |k: &str| d.get(k).and_then(|v| parse_int(v));
    finish(
        compliant,
        failures,
        head.get("profileName").map_or("", String::as_str),
        head.get("statement").map_or("", String::as_str),
        [
            count("passedRules"),
            count("failedRules"),
            count("failedChecks"),
        ],
    )
}

// ---- JSON ---------------------------------------------------------------------------------

/// Finds the first validation result object in any of veraPDF's JSON shapes.
fn find_validation(root: &Value) -> Option<Value> {
    if !is_obj(root) {
        return None;
    }
    let report = match get(root, "report") {
        Some(r) if is_obj(r) => r,
        _ => root,
    };
    for job in as_array(get(report, "jobs")) {
        if !is_obj(job) {
            continue;
        }
        let vr = as_array(nullish(
            get(job, "validationResult"),
            get(job, "validationReport"),
        ));
        if let Some(first) = vr.first().filter(|v| is_obj(v)) {
            return Some((*first).clone());
        }
        if truthy(get(job, "taskException")) {
            let mut o = Map::new();
            o.insert("taskException".into(), get(job, "taskException").cloned()?);
            return Some(Value::Object(o));
        }
    }
    if let Some(v) = get(report, "validationResult").filter(|v| is_obj(v)) {
        return Some(v.clone());
    }
    if get(report, "details").is_some_and(is_obj) {
        return Some(report.clone());
    }
    None
}

fn parse_json(data: &Value) -> VeraPdfResult {
    let Some(vr) = find_validation(data) else {
        return error_result("No validation result in veraPDF JSON");
    };
    if truthy(get(&vr, "taskException")) {
        let ex = get(&vr, "taskException").expect("checked");
        let msg = if is_obj(ex) {
            let m = text(get(ex, "exceptionMessage"));
            if m.is_empty() {
                text(get(ex, "message"))
            } else {
                m
            }
        } else {
            js_string(ex)
        };
        return error_result(if msg.is_empty() {
            "veraPDF could not validate the file".to_string()
        } else {
            msg
        });
    }
    let empty = Value::Object(Map::new());
    let details = get(&vr, "details").filter(|v| is_obj(v)).unwrap_or(&empty);
    let mut failures = Vec::new();
    for r in as_array(nullish(
        get(details, "ruleSummaries"),
        get(details, "rules"),
    )) {
        if !is_obj(r) {
            continue;
        }
        let status_value = if truthy(get(r, "ruleStatus")) {
            get(r, "ruleStatus")
        } else {
            get(r, "status")
        };
        let status = text(status_value).to_lowercase();
        if !status.is_empty() && status != "failed" {
            continue;
        }
        let all: Vec<String> = as_array(get(r, "checks"))
            .into_iter()
            .filter(|c| is_obj(c))
            .filter(|c| text(get(c, "status")).to_lowercase() != "passed")
            .map(|c| text(get(c, "context")))
            .filter(|c| !c.is_empty())
            .collect();
        let contexts: Vec<String> = all.iter().take(MAX_CONTEXTS).cloned().collect();
        let mut failure = with_pages(
            VeraPdfFailure {
                specification: text(get(r, "specification")),
                clause: text(get(r, "clause")),
                test_number: None,
                description: text(get(r, "description")),
                failed_checks: JsNumber(
                    num(get(r, "failedChecks")).unwrap_or_else(|| at_least_one(all.len())),
                ),
                contexts,
                pages: None,
            },
            &all,
        );
        failure.test_number = num(get(r, "testNumber")).map(JsNumber);
        failures.push(failure);
    }
    let compliant = match (get(&vr, "compliant"), get(&vr, "isCompliant")) {
        (Some(Value::Bool(b)), _) | (_, Some(Value::Bool(b))) => *b,
        _ => failures.is_empty(),
    };
    finish(
        compliant,
        failures,
        &text(get(&vr, "profileName")),
        &text(get(&vr, "statement")),
        [
            num(get(details, "passedRules")),
            num(get(details, "failedRules")),
            num(get(details, "failedChecks")),
        ],
    )
}

/// Index of the first line that starts with `{` or `[` (`/^[{[]/m`; JavaScript also breaks
/// lines at `\r`, U+2028 and U+2029).
fn json_start(s: &str) -> Option<usize> {
    let mut prev: Option<char> = None;
    for (i, c) in s.char_indices() {
        if (c == '{' || c == '[')
            && prev.is_none_or(|p| matches!(p, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        {
            return Some(i);
        }
        prev = Some(c);
    }
    None
}

/// Parses a veraPDF validation report: XML (`--format xml`/`mrr`) or JSON (`--format json`).
///
/// One known difference from `JSON.parse`: a lone surrogate escape (`"\ud800"`) is an error
/// here, which only changes which message an already broken report gets.
#[must_use]
pub fn parse_vera_pdf_report(xml_or_json: &str) -> VeraPdfResult {
    let trimmed = trim(xml_or_json.strip_prefix('\u{FEFF}').unwrap_or(xml_or_json));
    if trimmed.is_empty() {
        return error_result("veraPDF produced no output");
    }
    if !trimmed.starts_with('<')
        && let Some(start) = json_start(trimmed)
    {
        return match serde_json::from_str::<Value>(&trimmed[start..]) {
            Ok(data) => parse_json(&data),
            Err(_) => error_result("veraPDF output is not valid JSON"),
        };
    }
    if let Some(start) = trimmed.find('<') {
        return parse_xml(&trimmed[start..]);
    }
    error_result(trimmed.split('\n').next().unwrap_or("Unreadable output"))
}
