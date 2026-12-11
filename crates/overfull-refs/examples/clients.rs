//! `clients < cases.json` reads an array of `{"op":"arxiv"|"epmc"|"dblp"|"words"|"acl",
//! "input":…}` cases and prints one result per case, for `scripts/clients-fuzz.mjs`.
use overfull_refs::{from_dblp, from_europe_pmc, parse_acl_bib, parse_arxiv_feed, sparql_words};
use serde_json::{Value, json};
use std::io::Read;

fn run(case: &Value) -> Value {
    let input = &case["input"];
    let text = input.as_str().unwrap_or("");
    match case["op"].as_str() {
        Some("arxiv") => json!(parse_arxiv_feed(text)),
        Some("epmc") => json!(from_europe_pmc(input)),
        Some("dblp") => json!(from_dblp(input)),
        Some("words") => json!(sparql_words(text)),
        Some("acl") => json!(parse_acl_bib(text)),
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
