//! `commands/explain.ts` and `rules.ts`: what a rule means and how to fix it.

use crate::args::{Opt, parse};
use crate::closest::closest;
use crate::data;
use crate::io::{CliError, Io, json_out, use_color};
use crate::text::js_trim;
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::OnceLock;

fn s<'a>(rule: &'a Map<String, Value>, key: &str) -> &'a str {
    rule.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// Every rule, in registry order.
#[must_use]
pub fn every_rule() -> &'static [Map<String, Value>] {
    &data::cli().rules
}

/// A rule by id; `verapdf-8-2-5-26` resolves to a per-clause explanation of the generic rule.
#[must_use]
pub fn find_rule(id: &str) -> Option<Map<String, Value>> {
    if let Some(r) = every_rule().iter().find(|r| s(r, "id") == id) {
        return Some(r.clone());
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| Regex::new(r"^verapdf-([0-9][A-Za-z0-9_-]*)$").expect("static pattern"));
    let m = re.captures(id)?;
    let generic = every_rule().iter().find(|r| s(r, "id") == "verapdf")?;
    let clause = m[1].replace('-', ".");
    let mut out = generic.clone();
    out.insert("id".into(), id.into());
    if let Some(info) = overfull_pdf::vera_pdf_clause_info(&clause) {
        out.insert(
            "title".into(),
            format!("PDF/UA clause {clause}: {} (veraPDF)", info.title).into(),
        );
        out.insert("summary".into(), info.summary.into());
        out.insert("fix".into(), info.fix.into());
    } else {
        out.insert(
            "title".into(),
            format!("PDF/UA clause {clause} failed (veraPDF)").into(),
        );
    }
    Some(out)
}

fn format_rule(rule: &Map<String, Value>, color: bool) -> String {
    let b = |t: &str| {
        if color {
            format!("\u{1b}[1m{t}\u{1b}[22m")
        } else {
            t.to_string()
        }
    };
    let d = |t: &str| {
        if color {
            format!("\u{1b}[2m{t}\u{1b}[22m")
        } else {
            t.to_string()
        }
    };
    let mut lines = vec![
        format!(
            "{}  {}",
            b(s(rule, "id")),
            d(&format!("{} · {}", s(rule, "check"), s(rule, "severity")))
        ),
        s(rule, "title").to_string(),
        String::new(),
        s(rule, "summary").to_string(),
        String::new(),
        format!("{} {}", b("Fix:"), s(rule, "fix")),
    ];
    let corpus = s(rule, "corpus");
    if !corpus.is_empty() {
        lines.push(String::new());
        lines.push(d(&format!("Example: corpus/{corpus}")));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn pad_end(text: &str, width: usize) -> String {
    let n = text.encode_utf16().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(n)))
}

pub fn explain_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    let p = parse(args, &[Opt::flag("json"), Opt::flag("list")], "explain")?;
    if p.flag("help") {
        io.out(data::cli().help("explain").unwrap_or_default());
        return Ok(0);
    }
    if p.flag("list") {
        let rules = every_rule();
        if p.flag("json") {
            let v = Value::Array(rules.iter().cloned().map(Value::Object).collect());
            io.out(&format!(
                "{}\n",
                serde_json::to_string_pretty(&v).expect("a JSON value")
            ));
        } else {
            let w = rules
                .iter()
                .map(|r| s(r, "id").encode_utf16().count())
                .max()
                .unwrap_or(0)
                + 2;
            let lines: Vec<String> = rules
                .iter()
                .map(|r| {
                    format!(
                        "{}{}{}",
                        pad_end(s(r, "id"), w),
                        pad_end(s(r, "check"), 14),
                        s(r, "title")
                    )
                })
                .collect();
            io.out(&format!("{}\n", lines.join("\n")));
        }
        return Ok(0);
    }
    let id = p.positionals.first().map_or("", |x| js_trim(x));
    if id.is_empty() {
        return Err(CliError::Usage(
            "Give a rule id, e.g. `overfull explain undefined-control-sequence` (or --list)."
                .into(),
        ));
    }
    let Some(rule) = find_rule(id) else {
        let ids: Vec<&str> = every_rule().iter().map(|r| s(r, "id")).collect();
        let mut near: Vec<&str> = Vec::new();
        if let Some(best) = closest(id, &ids) {
            near.push(best);
        }
        for r in &ids {
            if (r.contains(id) || id.contains(r)) && !near.contains(r) {
                near.push(r);
            }
        }
        near.truncate(8);
        let hint = if near.is_empty() {
            String::new()
        } else {
            format!(
                " Did you mean:\n{}",
                near.iter()
                    .map(|r| format!("  {r}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };
        return Err(CliError::Usage(format!(
            "Unknown rule \"{id}\".{hint}\nRun `overfull explain --list` to see all rules."
        )));
    };
    if p.flag("json") {
        io.out(&json_out(rule));
    } else {
        io.out(&format_rule(&rule, use_color(io)));
    }
    Ok(0)
}
