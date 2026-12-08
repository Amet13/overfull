//! The analysis must reproduce the TypeScript analysis for every corpus log
//! (`tests/golden/log/*.json`: `build`, `output` and `parsed`), compared as JSON values.

use overfull_log::{AnalyzeLogOptions, analyze_log};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn analysis_matches_the_golden_files() {
    let mut seen = 0;
    let mut failed = Vec::new();
    for entry in fs::read_dir(repo().join("tests/golden/log")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_string_lossy().to_string();
        let golden: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let log = fs::read_to_string(repo().join("corpus").join(&id).join("main.log")).unwrap();
        let analysis = analyze_log(&log, &AnalyzeLogOptions::default());
        for (key, got) in [
            ("build", serde_json::to_value(&analysis.build).unwrap()),
            ("output", serde_json::to_value(&analysis.output).unwrap()),
            ("parsed", serde_json::to_value(&analysis.parsed).unwrap()),
        ] {
            if got != golden[key] {
                failed.push(format!("{id}/{key}"));
            }
        }
        seen += 1;
    }
    assert!(seen >= 55, "only {seen} golden files found");
    assert!(failed.is_empty(), "parser differs from golden: {failed:?}");
}
