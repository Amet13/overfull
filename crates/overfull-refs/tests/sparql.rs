//! dblp's SPARQL requests and rows must equal the TypeScript
//! (`tests/golden/refs/sparql.json`, captured by `scripts/sparql-fuzz.mjs --capture`).

use overfull_refs::{
    details_from_rows, details_query, sparql_rows, sparql_url, word_hits, word_search_query,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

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

#[test]
fn the_captured_cases_agree() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/sparql.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 300);
    for case in cases {
        let (input, expected) = (&case["input"], &case["output"]);
        let data = &input["input"];
        let got = match input["op"].as_str().unwrap() {
            "url" => json!(sparql_url(data.as_str().unwrap_or(""))),
            "rows" => match sparql_rows(data) {
                Ok(rows) => json!({ "ok": rows }),
                Err(message) => json!({ "error": message }),
            },
            "word-query" => json!(word_search_query(
                &strings(&data["words"]),
                data["length"].as_f64().unwrap_or(0.0)
            )),
            "hits" => json!(word_hits(&rows(data))),
            "details-query" => json!(details_query(&strings(data))),
            "details" => json!(details_from_rows(
                &rows(&data["rows"]),
                &strings(&data["iris"])
            )),
            op => panic!("unknown op {op}"),
        };
        assert!(same(&got, expected), "{input}: {got} != {expected}");
    }
}
