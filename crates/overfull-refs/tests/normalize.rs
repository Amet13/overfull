//! The text normalization must equal the TypeScript (`tests/golden/refs/normalize.json`,
//! captured by `scripts/normalize-fuzz.mjs --capture`).

use overfull_refs::{
    ascii_normalize_title, code_point_text, decode_numeric_entities, fold_name, fold_text,
    names_match, normalize_title, strip_cdata, strip_markup, strip_tags, title_similarity,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn text(input: &Value, key: &str) -> String {
    input[key].as_str().unwrap().to_string()
}

#[test]
fn the_captured_cases_agree() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/refs/normalize.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 600);
    for case in cases {
        let (input, expected) = (&case["input"], &case["output"]);
        let got = match input["op"].as_str().unwrap() {
            "stripTags" => json!(strip_tags(&text(input, "a"))),
            "codePoint" => json!(code_point_text(input["n"].as_u64().unwrap())),
            "stripCdata" => json!(strip_cdata(&text(input, "a"))),
            "numericEntities" => json!(decode_numeric_entities(&text(input, "a"))),
            "stripMarkup" => json!(strip_markup(&text(input, "a"))),
            "foldText" => json!(fold_text(&text(input, "a"))),
            "asciiTitle" => json!(ascii_normalize_title(&text(input, "a"))),
            "normalizeTitle" => json!(normalize_title(
                &text(input, "a"),
                input["tex"].as_bool().unwrap()
            )),
            // JSON has no 0 versus 0.0: compare the numbers, not their spelling.
            "similarity" => {
                let got = title_similarity(&text(input, "a"), &text(input, "b"));
                assert!(
                    (got - expected.as_f64().unwrap()).abs() == 0.0,
                    "{input}: {got} != {expected}"
                );
                continue;
            }
            "foldName" => json!(fold_name(&text(input, "a"))),
            "namesMatch" => json!(names_match(&text(input, "a"), &text(input, "b"))),
            op => panic!("unknown op {op}"),
        };
        assert_eq!(got, *expected, "{input}");
    }
}
