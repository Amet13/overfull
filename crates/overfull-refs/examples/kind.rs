//! `kind < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/kind-fuzz.mjs`. Each case is `{"op":…, …}` (see `run`).
use overfull_bib::BibEntry;
use overfull_refs::{
    entry_kind, identifiers_of, is_standard, not_indexed_reason, parse_acl_id, parse_arxiv_id,
    parse_doi, parse_openreview_id, parse_pmcid, parse_pmid, unescape_tex_id,
};
use serde_json::{Value, json};
use std::io::Read;

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().unwrap_or("").to_string()
}

fn entry(case: &Value) -> BibEntry {
    let fields = case["entry"]["fields"]
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default();
    BibEntry {
        key: "k".into(),
        kind: text(&case["entry"], "type"),
        fields,
        line: 1,
        raw: String::new(),
        file: None,
    }
}

fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("doi") => json!(parse_doi(&text(case, "a"))),
        Some("arxiv") => json!(parse_arxiv_id(&text(case, "a"))),
        Some("acl") => json!(parse_acl_id(&text(case, "a"))),
        Some("pmid") => json!(parse_pmid(&text(case, "a"))),
        Some("pmcid") => json!(parse_pmcid(&text(case, "a"))),
        Some("openreview") => json!(parse_openreview_id(&text(case, "a"))),
        Some("unescape") => json!(unescape_tex_id(&text(case, "a"))),
        Some("identifiers") => json!(identifiers_of(&entry(case))),
        Some("standard") => json!(is_standard(&entry(case))),
        Some("reason") => json!(not_indexed_reason(&entry(case))),
        Some("kind") => {
            let e = entry(case);
            json!(entry_kind(&e, &identifiers_of(&e)))
        }
        other => panic!("unknown op {other:?}"),
    }
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
