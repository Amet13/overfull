//! `matching < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/match-fuzz.mjs`. Each case is `{"op":…, …}` (see `run`).
use overfull_bib::BibEntry;
use overfull_refs::{
    Assessment, BibFacts, WorkRecord, as_mismatch, assess, best_assessment, bib_facts, bib_year,
    distinctive_title, shares_an_author,
};
use serde_json::{Value, json};
use std::io::Read;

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
        kind: "misc".into(),
        fields,
        line: 1,
        raw: String::new(),
        file: None,
    }
}

fn facts(case: &Value) -> BibFacts {
    serde_json::from_value(case["facts"].clone()).expect("facts")
}

fn record(case: &Value) -> WorkRecord {
    serde_json::from_value(case["record"].clone()).expect("record")
}

fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("year") => json!(bib_year(&entry(case))),
        Some("facts") => json!(bib_facts(&entry(case))),
        Some("assess") => json!(assess(
            &facts(case),
            &record(case),
            case["identified"].as_bool().unwrap_or(false)
        )),
        Some("distinctive") => json!(distinctive_title(case["a"].as_str().unwrap_or(""))),
        Some("shares") => json!(shares_an_author(&facts(case), &record(case))),
        Some("asMismatch") => {
            let a: Assessment = serde_json::from_value(case["assessment"].clone()).expect("a");
            json!(as_mismatch(&facts(case), &a))
        }
        Some("best") => {
            let list: Vec<Assessment> = serde_json::from_value(case["list"].clone()).expect("l");
            json!(best_assessment(&list))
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
