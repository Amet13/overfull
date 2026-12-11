//! The record readers must equal the TypeScript (`tests/golden/refs/sources.json`,
//! captured by `scripts/sources-fuzz.mjs --capture`).

use overfull_refs::{from_csl, from_open_alex, from_semantic_scholar};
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

#[test]
fn the_captured_cases_agree() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/sources.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 600);
    for case in cases {
        let (input, expected) = (&case["input"], &case["output"]);
        let data = &input["input"];
        let record = match input["op"].as_str().unwrap() {
            "csl" => from_csl(data, input["source"].as_str().unwrap()),
            "openalex" => from_open_alex(data),
            "s2" => from_semantic_scholar(data),
            op => panic!("unknown op {op}"),
        };
        let got = json!(record);
        assert!(same(&got, expected), "{input}: {got} != {expected}");
    }
}
