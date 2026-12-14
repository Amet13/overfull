//! The scanner, fixers, edits, diffs and locate queries must equal the TypeScript
//! (`tests/golden/fix/cases.json`, captured by `scripts/fix-fuzz.mjs --capture`).

use serde_json::Value;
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

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/fix/cases.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 600);
    for case in cases {
        let got = cases::run(&case["input"]);
        assert!(same(&got, &case["output"]), "{}\ngot {got}", case["input"]);
    }
}

/// The fixers reproduce the corpus `fixed.tex` files.
#[test]
fn the_fixers_reproduce_the_corpus() {
    use overfull_fix::{apply_edits, propose_fixes};
    use overfull_model::{CheckId, Location, Problem, Severity};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    for (id, rule, line) in [
        ("ampersand-in-text", "misplaced-alignment-tab", 3),
        ("underscore-in-text", "missing-dollar", 4),
    ] {
        let main = fs::read_to_string(root.join(id).join("main.tex")).unwrap();
        let want = fs::read_to_string(root.join(id).join("fixed.tex")).unwrap();
        let problem = Problem {
            rule: rule.into(),
            check: CheckId::Build,
            severity: Severity::Error,
            message: "x".into(),
            location: Some(Location {
                file: Some("main.tex".into()),
                line: Some(line),
                ..Location::default()
            }),
            detail: None,
            fix: None,
            related: None,
            evidence: None,
            data: None,
        };
        let proposal = propose_fixes(&[problem], &|_| Some(main.clone()));
        let edits: Vec<_> = proposal.patches.into_iter().flat_map(|p| p.edits).collect();
        assert_eq!(
            apply_edits(&main, &edits).as_deref(),
            Some(want.as_str()),
            "{id}"
        );
    }
}
