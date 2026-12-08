//! The model must read and write the TypeScript implementation's JSON unchanged (as JSON values).

use overfull_model::CheckResult;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/log")
}

#[test]
fn golden_check_results_round_trip() {
    let mut seen = 0;
    for entry in fs::read_dir(golden_dir()).unwrap() {
        let path = entry.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        for key in ["build", "output"] {
            let original = &value[key];
            let result: CheckResult = serde_json::from_value(original.clone()).unwrap();
            // Compared as JSON values: the TypeScript code builds a problem's keys in
            // different orders at different call sites, so key order is not part of the
            // contract. Values, omitted fields and array order are.
            let again = serde_json::to_value(&result).unwrap();
            assert_eq!(&again, original, "{} {key}", path.display());
        }
        seen += 1;
    }
    assert!(seen >= 55, "only {seen} golden files found");
}
