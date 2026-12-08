//! The Rust crate must reproduce the TypeScript implementation on every `.bib` file of the
//! repository (`tests/golden/bib/*.json`, written by `scripts/bib-fuzz.mjs --capture`).

use overfull_bib::reference_report;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn bib_files_match_the_golden_reports() {
    let mut seen = 0;
    let mut failed = Vec::new();
    for entry in fs::read_dir(repo().join("tests/golden/bib")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let source = name.trim_end_matches(".json").replace("__", "/");
        let text = fs::read_to_string(repo().join(&source)).unwrap();
        let golden: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        if reference_report(&text) != golden {
            failed.push(source);
        }
        seen += 1;
    }
    assert!(seen >= 25, "only {seen} golden files found");
    assert!(failed.is_empty(), "differs from golden: {failed:?}");
}
