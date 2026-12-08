//! The parser must reproduce the TypeScript parser's output for every corpus log
//! (`tests/golden/log/*.json`, key `parsed`), compared as JSON values.

use overfull_log::parse_log;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn parsed_logs_match_the_golden_files() {
    let mut seen = 0;
    let mut failed = Vec::new();
    for entry in fs::read_dir(repo().join("tests/golden/log")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_string_lossy().to_string();
        let golden: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let log = fs::read_to_string(repo().join("corpus").join(&id).join("main.log")).unwrap();
        let parsed = serde_json::to_value(parse_log(&log, None)).unwrap();
        if parsed != golden["parsed"] {
            failed.push(id);
        }
        seen += 1;
    }
    assert!(seen >= 55, "only {seen} golden files found");
    assert!(failed.is_empty(), "parser differs from golden: {failed:?}");
}
