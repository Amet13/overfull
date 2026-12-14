//! The pack functions must equal the TypeScript on the shared fixtures
//! (`tests/golden/pack/pack.json`, also read by `pack.test.ts`) and the supplement rules on
//! `tests/golden/pack/cases.json` (captured by `scripts/pack-fuzz.mjs --capture`).

use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

#[path = "support/cases.rs"]
mod cases;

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

fn load(rel: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden")
        .join(rel);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_shared_pack_fixtures_agree() {
    let golden = load("pack/pack.json");
    let mut n = 0;
    for (key, op) in [
        ("fls", "fls"),
        ("plan", "plan"),
        ("strip", "strip"),
        ("warnings", "warnings"),
    ] {
        for c in golden[key].as_array().unwrap() {
            let input = if op == "fls" {
                json!({ "text": c["text"] })
            } else if op == "plan" {
                c["options"].clone()
            } else if op == "strip" {
                json!({ "src": c["input"] })
            } else {
                c["input"].clone()
            };
            let got = cases::run(&json!({ "op": op, "input": input }));
            assert!(same(&got, &c["expected"]), "{}\ngot {got}", c["name"]);
            n += 1;
        }
    }
    assert!(n >= 10);
}

#[test]
fn the_captured_cases_agree() {
    let captured = load("pack/cases.json");
    let captured = captured.as_array().unwrap();
    assert!(captured.len() >= 600);
    for case in captured {
        let got = cases::run(&case["input"]);
        assert!(same(&got, &case["output"]), "{}\ngot {got}", case["input"]);
    }
}
