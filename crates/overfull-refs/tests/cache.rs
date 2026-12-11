//! The cache keys, lifetimes, freshness and SHA-256 must equal the TypeScript
//! (`tests/golden/refs/cache.json`, captured by `scripts/cache-fuzz.mjs --capture`).

use overfull_refs::{
    MaxAgeOption, arxiv_cache_key, cache_max_age, doi_cache_key, is_fresh, sha256_hex,
    title_cache_key,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn max_age_option(v: &Value) -> MaxAgeOption {
    match v {
        Value::Number(n) => MaxAgeOption::Days(n.as_f64().unwrap()),
        Value::Object(o) => MaxAgeOption::Partial {
            negative: o.get("negative").and_then(Value::as_f64),
            positive: o.get("positive").and_then(Value::as_f64),
        },
        _ => MaxAgeOption::Unset,
    }
}

/// JSON has no 3 versus 3.0: compare the numbers, not their spelling.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/cache.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 600);
    for case in cases {
        let (op, input, expected) = (
            case["input"]["op"].as_str().unwrap(),
            &case["input"]["input"],
            &case["output"],
        );
        let text = input["a"].as_str().unwrap_or("");
        let got = match op {
            "doi" => json!(doi_cache_key(text)),
            "arxiv" => json!(arxiv_cache_key(text)),
            "title" => json!(title_cache_key(
                text,
                input["year"].as_f64(),
                input["isTex"].as_bool().unwrap_or(true)
            )),
            "max-age" => {
                let age = cache_max_age(max_age_option(&input["option"]));
                json!({ "negative": age.negative, "positive": age.positive })
            }
            "fresh" => json!(is_fresh(
                input["cachedAt"].as_f64(),
                input["negative"].as_bool().unwrap_or(false),
                cache_max_age(max_age_option(&input["option"])),
                input["now"].as_f64().unwrap()
            )),
            "sha256" => json!(sha256_hex(text)),
            op => panic!("unknown op {op}"),
        };
        assert!(same(&got, expected), "{input}: {got} != {expected}");
    }
}
