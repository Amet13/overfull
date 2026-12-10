//! The identifier parsers and entry kinds must equal the TypeScript
//! (`tests/golden/refs/kind.json`, captured by `scripts/kind-fuzz.mjs --capture`).

use overfull_bib::BibEntry;
use overfull_refs::{
    entry_kind, identifiers_of, is_standard, not_indexed_reason, parse_acl_id, parse_arxiv_id,
    parse_doi, parse_openreview_id, parse_pmcid, parse_pmid, unescape_tex_id,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn text(input: &Value) -> String {
    input["a"].as_str().unwrap().to_string()
}

fn entry(input: &Value) -> BibEntry {
    let fields = input["entry"]["fields"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    BibEntry {
        key: "k".into(),
        kind: input["entry"]["type"].as_str().unwrap().to_string(),
        fields,
        line: 1,
        raw: String::new(),
        file: None,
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
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/kind.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 700);
    for case in cases {
        let (input, expected) = (&case["input"], &case["output"]);
        let got = match input["op"].as_str().unwrap() {
            "doi" => json!(parse_doi(&text(input))),
            "arxiv" => json!(parse_arxiv_id(&text(input))),
            "acl" => json!(parse_acl_id(&text(input))),
            "pmid" => json!(parse_pmid(&text(input))),
            "pmcid" => json!(parse_pmcid(&text(input))),
            "openreview" => json!(parse_openreview_id(&text(input))),
            "unescape" => json!(unescape_tex_id(&text(input))),
            "identifiers" => json!(identifiers_of(&entry(input))),
            "standard" => json!(is_standard(&entry(input))),
            "reason" => json!(not_indexed_reason(&entry(input))),
            "kind" => {
                let e = entry(input);
                json!(entry_kind(&e, &identifiers_of(&e)))
            }
            op => panic!("unknown op {op}"),
        };
        assert!(same(&got, expected), "{input}: {got} != {expected}");
    }
}
