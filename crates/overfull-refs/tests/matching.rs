//! The matcher must equal the TypeScript (`tests/golden/refs/match.json`, captured by
//! `scripts/match-fuzz.mjs --capture`).

use overfull_bib::BibEntry;
use overfull_refs::{
    Assessment, BibFacts, WorkRecord, as_mismatch, assess, best_assessment, bib_facts, bib_year,
    distinctive_title, shares_an_author,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn entry(input: &Value) -> BibEntry {
    let fields = input["entry"]["fields"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    BibEntry {
        key: "k".into(),
        kind: "misc".into(),
        fields,
        line: 1,
        raw: String::new(),
        file: None,
    }
}

/// JSON has no 3 versus 3.0: compare the numbers, not their spelling.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/match.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 600);
    for case in cases {
        let (input, expected) = (&case["input"], &case["output"]);
        let facts = || -> BibFacts { serde_json::from_value(input["facts"].clone()).unwrap() };
        let record = || -> WorkRecord { serde_json::from_value(input["record"].clone()).unwrap() };
        let got = match input["op"].as_str().unwrap() {
            "year" => json!(bib_year(&entry(input))),
            "facts" => json!(bib_facts(&entry(input))),
            "assess" => json!(assess(
                &facts(),
                &record(),
                input["identified"].as_bool().unwrap()
            )),
            "distinctive" => json!(distinctive_title(input["a"].as_str().unwrap())),
            "shares" => json!(shares_an_author(&facts(), &record())),
            "asMismatch" => {
                let a: Assessment = serde_json::from_value(input["assessment"].clone()).unwrap();
                json!(as_mismatch(&facts(), &a))
            }
            "best" => {
                let list: Vec<Assessment> = serde_json::from_value(input["list"].clone()).unwrap();
                json!(best_assessment(&list))
            }
            op => panic!("unknown op {op}"),
        };
        assert!(same(&got, expected), "{input}: {got} != {expected}");
    }
}
