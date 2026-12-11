//! The hygiene helpers must equal the TypeScript (`tests/golden/refs/hygiene.json`).

use overfull_refs::{truncates_authors, unprotected_acronyms};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

#[test]
fn the_golden_cases_agree() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/hygiene.json");
    let golden: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    for case in golden["truncatesAuthors"].as_array().unwrap() {
        let author = case["author"].as_str().unwrap();
        assert_eq!(truncates_authors(author), case["truncated"], "{author}");
    }
    for case in golden["unprotectedAcronyms"].as_array().unwrap() {
        let title = case["title"].as_str().unwrap();
        let words: Vec<&str> = case["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap())
            .collect();
        assert_eq!(unprotected_acronyms(title), words, "{title}");
    }
}
