//! The identity checks and the venue check must equal the TypeScript
//! (`tests/golden/venue-identity/cases.json`, captured by `scripts/identity-fuzz.mjs --capture`).

use serde_json::Value;
use std::fs;
use std::path::PathBuf;

#[path = "support/identity.rs"]
mod support;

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
fn every_golden_case_equals_the_typescript() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden/venue-identity/cases.json");
    let cases: Vec<Value> = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert!(cases.len() >= 500);
    for (i, case) in cases.iter().enumerate() {
        let got = support::run(&case["input"]);
        assert!(
            same(&got, &case["output"]),
            "case {i}: {}\nrust: {got}\nts:   {}",
            case["input"],
            case["output"]
        );
    }
}
