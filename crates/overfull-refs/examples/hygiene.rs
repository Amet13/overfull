//! `hygiene < cases.json` reads an array of `{"op":…,"input":{"a":…}}` cases and prints one
//! result per case, for `scripts/hygiene-fuzz.mjs`.
use overfull_refs::{truncates_authors, unprotected_acronyms};
use serde_json::{Value, json};
use std::io::Read;

fn run(case: &Value) -> Value {
    let text = case["input"]["a"].as_str().unwrap_or("");
    match case["op"].as_str() {
        Some("authors") => json!(truncates_authors(text)),
        Some("acronyms") => json!(unprotected_acronyms(text)),
        other => panic!("unknown op {other:?}"),
    }
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", Value::Array(out));
}
