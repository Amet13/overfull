//! `sources < cases.json` reads an array of `{"op":"csl"|"openalex"|"s2", "input":…}` cases
//! and prints one result per case (a record or null), for `scripts/sources-fuzz.mjs`.
use overfull_refs::{from_csl, from_open_alex, from_semantic_scholar};
use serde_json::{Value, json};
use std::io::Read;

fn run(case: &Value) -> Value {
    let input = &case["input"];
    let record = match case["op"].as_str() {
        Some("csl") => from_csl(input, case["source"].as_str().unwrap_or("crossref")),
        Some("openalex") => from_open_alex(input),
        Some("s2") => from_semantic_scholar(input),
        other => panic!("unknown op {other:?}"),
    };
    json!(record)
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
