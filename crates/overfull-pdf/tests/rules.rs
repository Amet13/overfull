//! The rule registry and clause table must equal the TypeScript (`tests/golden/rules/pdf.json`).

use overfull_pdf::{pdf_rules, vera_pdf_clause_info, vera_pdf_clauses};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

#[test]
fn pdf_rules_match_the_golden_file() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/rules/pdf.json");
    let golden: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let got = json!({ "rules": pdf_rules(), "clauses": vera_pdf_clauses() });
    assert_eq!(got, golden);
}

#[test]
fn clause_lookup_picks_the_most_specific_prefix() {
    assert_eq!(vera_pdf_clause_info("8.2.5.26").unwrap().clause, "8.2.5");
    assert_eq!(vera_pdf_clause_info(" 7.1 ").unwrap().clause, "7.1");
    assert_eq!(vera_pdf_clause_info("7.18.1").unwrap().clause, "7.18");
    assert!(vera_pdf_clause_info("7.10").is_none());
    assert!(vera_pdf_clause_info("9").is_none());
}
