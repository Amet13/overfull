//! The LaTeX scanning layer must equal the TypeScript (`tests/golden/tex/cases.json`,
//! captured by `scripts/tex-fuzz.mjs --capture`).

use fancy_regex::Regex;
use overfull_venue::{
    TexFile, cite_locations, find_commands, grep_tex, read_group, strip_comments,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn files(input: &Value) -> Vec<TexFile> {
    serde_json::from_value(input["files"].clone()).unwrap()
}

fn byte_index(s: &str, utf16: usize) -> Option<usize> {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units == utf16 {
            return Some(i);
        }
        if units > utf16 {
            return None;
        }
        units += c.len_utf16();
    }
    (units == utf16).then_some(s.len())
}

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/tex/cases.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 300);
    for case in cases {
        let (input, expected) = (&case["input"], &case["output"]);
        let got = match input["op"].as_str().unwrap() {
            "strip" => json!(strip_comments(input["text"].as_str().unwrap())),
            "group" => {
                let text = input["text"].as_str().unwrap();
                let open = usize::try_from(input["open"].as_u64().unwrap()).unwrap();
                match byte_index(text, open).and_then(|b| read_group(text, b)) {
                    Some((value, end)) => {
                        json!({ "value": value, "end": text[..end].encode_utf16().count() })
                    }
                    None => Value::Null,
                }
            }
            "commands" => {
                let names: Vec<String> = serde_json::from_value(input["names"].clone()).unwrap();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                json!(find_commands(&files(input), &names))
            }
            "grep" => {
                let re = Regex::new(input["pattern"].as_str().unwrap()).unwrap();
                json!(grep_tex(&files(input), &re))
            }
            "cites" => {
                let keys: Option<Vec<String>> = serde_json::from_value(input["keys"].clone()).ok();
                let keys: Option<Vec<&str>> = keys
                    .as_ref()
                    .map(|k| k.iter().map(String::as_str).collect());
                json!(cite_locations(&files(input), keys.as_deref()))
            }
            op => panic!("unknown op {op}"),
        };
        assert_eq!(got, *expected, "{input}");
    }
}
