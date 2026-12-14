//! The golden cases of `scripts/config-fuzz.mjs --capture`: configs, project discovery, path
//! validators and cache paths, with the results the TypeScript gave.

#[path = "support/config_cases.rs"]
mod cases;

use serde_json::Value;

/// Numbers compare by value (`1` and `1.0` are one JavaScript number).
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

/// Internal errors carry system messages and YAML errors the parser's wording: only the kind and
/// the "invalid YAML:" start are compared. Null fields are the same as absent ones.
fn comparable(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut m = serde_json::Map::new();
            for (k, x) in o {
                if x.is_null() {
                    continue;
                }
                m.insert(k.clone(), comparable(x));
            }
            if m.get("kind").and_then(Value::as_str) == Some("internal") {
                m.remove("message");
            }
            if let Some(Value::String(msg)) = m.get_mut("message")
                && let Some(i) = msg.find("invalid YAML:")
            {
                msg.truncate(i + "invalid YAML:".len());
            }
            Value::Object(m)
        }
        Value::Array(a) => Value::Array(a.iter().map(comparable).collect()),
        _ => v.clone(),
    }
}

#[test]
fn golden_cases() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/cli-config/cases.json"
    ))
    .expect("tests/golden/cli-config/cases.json (node scripts/config-fuzz.mjs --capture)");
    let all: Vec<Value> = serde_json::from_str(&text).expect("JSON");
    assert!(all.len() > 100);
    let base = std::env::temp_dir().join(format!("overfull-config-golden-{}", std::process::id()));
    let mut failures = Vec::new();
    for (n, case) in all.iter().enumerate() {
        let root = base.join(n.to_string()).to_string_lossy().into_owned();
        cases::materialize(&case["files"], &root);
        let got = cases::run_case(&case["case"], &root)
            .to_string()
            .replace(&root, "$ROOT");
        let got: Value = serde_json::from_str(&got).expect("JSON");
        let _ = std::fs::remove_dir_all(&root);
        if !same(&comparable(&got), &comparable(&case["expected"])) {
            failures.push(format!(
                "#{n} {}\n  rust: {got}\n  node: {}",
                case["case"], case["expected"]
            ));
        }
    }
    let _ = std::fs::remove_dir_all(base);
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        all.len(),
        failures
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
