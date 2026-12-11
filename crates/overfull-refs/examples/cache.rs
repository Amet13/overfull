//! `cache < cases.json` reads an array of `{"op":…,"input":…}` cases (cache keys,
//! lifetimes, freshness and SHA-256 of the reference lookups) and prints one result per
//! case, for `scripts/cache-fuzz.mjs`.
use overfull_refs::{
    MaxAgeOption, arxiv_cache_key, cache_max_age, doi_cache_key, is_fresh, sha256_hex,
    title_cache_key,
};
use serde_json::{Value, json};
use std::io::Read;

fn max_age_option(v: &Value) -> MaxAgeOption {
    match v {
        Value::Number(n) => MaxAgeOption::Days(n.as_f64().unwrap_or(f64::NAN)),
        Value::Object(o) => MaxAgeOption::Partial {
            negative: o.get("negative").and_then(Value::as_f64),
            positive: o.get("positive").and_then(Value::as_f64),
        },
        _ => MaxAgeOption::Unset,
    }
}

fn run(case: &Value) -> Value {
    let input = &case["input"];
    let text = || input["a"].as_str().unwrap_or("");
    match case["op"].as_str() {
        Some("doi") => json!(doi_cache_key(text())),
        Some("arxiv") => json!(arxiv_cache_key(text())),
        Some("title") => json!(title_cache_key(
            text(),
            input["year"].as_f64(),
            input["isTex"].as_bool().unwrap_or(true)
        )),
        Some("max-age") => {
            let age = cache_max_age(max_age_option(&input["option"]));
            json!({ "negative": age.negative, "positive": age.positive })
        }
        Some("fresh") => {
            let age = cache_max_age(max_age_option(&input["option"]));
            json!(is_fresh(
                input["cachedAt"].as_f64(),
                input["negative"].as_bool().unwrap_or(false),
                age,
                input["now"].as_f64().unwrap_or(0.0)
            ))
        }
        Some("sha256") => json!(sha256_hex(text())),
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
