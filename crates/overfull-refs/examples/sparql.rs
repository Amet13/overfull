//! `sparql < cases.json` reads an array of `{"op":…,"input":…}` cases (the SPARQL requests
//! and rows of dblp, and the `CrossRef` retraction reader) and prints one result per case,
//! for `scripts/sparql-fuzz.mjs`.
use overfull_refs::{
    crossref_updates_url, details_from_rows, details_query, notices_in, retraction_of, sparql_rows,
    sparql_url, word_hits, word_search_query,
};
use serde_json::{Value, json};
use std::io::Read;

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn rows(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn run(case: &Value) -> Value {
    let input = &case["input"];
    match case["op"].as_str() {
        Some("url") => json!(sparql_url(input.as_str().unwrap_or(""))),
        Some("rows") => match sparql_rows(input) {
            Ok(rows) => json!({ "ok": rows }),
            Err(message) => json!({ "error": message }),
        },
        Some("word-query") => json!(word_search_query(
            &strings(&input["words"]),
            input["length"].as_f64().unwrap_or(0.0)
        )),
        Some("hits") => json!(word_hits(&rows(input))),
        Some("details-query") => json!(details_query(&strings(input))),
        Some("details") => json!(details_from_rows(
            &rows(&input["rows"]),
            &strings(&input["iris"])
        )),
        Some("retraction") => match retraction_of(input) {
            Ok(notice) => json!({ "ok": notice }),
            Err(_) => json!({ "error": "TypeError" }),
        },
        Some("notices") => match notices_in(input) {
            Ok(list) => json!({ "ok": list }),
            Err(message) => json!({ "error": message }),
        },
        Some("updates-url") => json!(crossref_updates_url(
            &strings(&input["dois"]),
            input["mailto"].as_str()
        )),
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
