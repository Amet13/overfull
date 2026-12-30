//! The references check must equal the TypeScript (`tests/golden/refs/check.json`,
//! captured by `scripts/problems-fuzz.mjs --capture`).

#[path = "support/check_cases.rs"]
mod check_cases;

use check_cases::run;
use overfull_refs::missing_keys;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

/// JSON has no 3 versus 3.0, and key order is free: compare the values.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/check.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 150);
    for case in cases {
        let got = run(&case["input"]);
        assert!(
            same(&got, &case["output"]),
            "{}\ngot {got}\nwant {}",
            case["input"],
            case["output"]
        );
    }
}

#[test]
fn cited_keys_are_read_from_sources() {
    let files = [overfull_venue::TexFile {
        path: "main.tex".into(),
        content: "\\citestyle{acmnumeric} \\citet[see][p.~1]{a, b} \\nocite{*} % \\cite{no}\n\
                  \\Citep*{c}\\autocite{d}\\parencite{a}\\bibitem[X]{own}\\cite{own}\\cite{#1}"
            .into(),
    }];
    assert_eq!(
        overfull_refs::source_cited_keys(&files),
        ["a", "b", "c", "d"]
    );
}

#[test]
fn a_cite_key_in_another_case_is_defined_under_bibtex_and_not_under_biblatex() {
    let entries = overfull_bib::parse_bib("@misc{mathvista, title={T}}");
    let cited = ["MathVista".to_string()];
    let tex = |content: &str| {
        [overfull_venue::TexFile {
            path: "main.tex".into(),
            content: content.into(),
        }]
    };
    let bibtex = tex("\\citep{MathVista}\n\\bibliography{refs}");
    assert_eq!(missing_keys(&cited, &entries, Some(&bibtex)).len(), 0);
    let biber = tex("\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n\\cite{MathVista}");
    assert_eq!(missing_keys(&cited, &entries, Some(&biber)).len(), 1);
}
