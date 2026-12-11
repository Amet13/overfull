//! The verdict decisions must equal the TypeScript (`tests/golden/refs/verdict.json`,
//! captured by `scripts/verdict-fuzz.mjs --capture`).

#[path = "support/verdict_cases.rs"]
mod verdict_cases;

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use verdict_cases::run;

/// JSON has no 3 versus 3.0, and key order is free: compare the values.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

#[test]
fn the_captured_cases_agree() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/verdict.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 600);
    for case in cases {
        let got = run(&case["input"]);
        assert!(
            same(&got, &case["output"]),
            "{}\ngot {got}\nwant {}",
            case["input"],
            case["output"]
        );
    }
}
