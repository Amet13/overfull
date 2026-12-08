//! `cargo run -p overfull-report --example report < case.json` renders one report in every
//! format, for differential runs (`scripts/report-fuzz.mjs`). The input is
//! `{ report, rules, options }`; the output holds every format's text.
use overfull_model::{Report, RuleInfo};
use overfull_report::{
    AnnotationOptions, HtmlOptions, HumanOptions, MarkdownOptions, ProposedFix, SarifOptions,
    format_html, format_human, format_json, format_markdown, format_sarif, github_annotations,
    limit_problems, only_rules,
};
use serde_json::{Value, json};
use std::io::Read;

fn text(options: &Value, key: &str) -> Option<String> {
    options.get(key).and_then(Value::as_str).map(str::to_string)
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let case: Value = serde_json::from_str(&input).expect("json");
    let report: Report = serde_json::from_value(case["report"].clone()).expect("report");
    let rules: Vec<RuleInfo> = serde_json::from_value(case["rules"].clone()).expect("rules");
    let o = &case["options"];
    let lookup = |id: &str| rules.iter().find(|r| r.id == id).cloned();
    let fixes: Vec<ProposedFix> =
        serde_json::from_value(o.get("fixes").cloned().unwrap_or(json!([]))).expect("fixes");
    let only: Vec<String> =
        serde_json::from_value(o.get("only").cloned().unwrap_or(json!([]))).expect("only");
    let max = o.get("limit").and_then(Value::as_f64).unwrap_or(0.0);
    let out = json!({
        "human": format_human(&report, HumanOptions {
            color: o.get("color").and_then(Value::as_bool).unwrap_or(false),
            verbose: o.get("verbose").and_then(Value::as_bool).unwrap_or(false),
        }),
        "json": format_json(&report),
        "markdown": format_markdown(&report, &MarkdownOptions {
            per_rule: o.get("perRule").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()),
            max_bytes: o.get("maxBytes").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()),
            full_report: text(o, "fullReport"),
        }),
        "sarif": format_sarif(&report, &SarifOptions {
            root: text(o, "sarifRoot"),
            fallback_file: text(o, "fallbackFile"),
        }, &lookup),
        "html": format_html(&report, &HtmlOptions { fixes }),
        "annotations": github_annotations(&report, &AnnotationOptions {
            root: text(o, "annRoot"),
            limit: o.get("annLimit").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()),
        }),
        "limited": serde_json::to_value(limit_problems(&report, max, o.get("above").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()))).expect("value"),
        "only": serde_json::to_value(only_rules(&report, &only)).expect("value"),
    });
    println!("{out}");
}
