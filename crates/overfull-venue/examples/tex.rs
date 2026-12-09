//! `tex < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/tex-fuzz.mjs`: `{"op":"strip","text":…}`, `{"op":"group","text":…,"open":n}`
//! (`open` and the returned `end` are UTF-16 indices), `{"op":"commands","files":[…],"names":[…]}`,
//! `{"op":"grep","files":[…],"pattern":…}` and `{"op":"cites","files":[…],"keys":[…]|null}`.
use fancy_regex::Regex;
use overfull_venue::{
    TexFile, cite_locations, find_commands, grep_tex, read_group, strip_comments,
};
use serde_json::{Value, json};
use std::io::Read;

fn files(case: &Value) -> Vec<TexFile> {
    serde_json::from_value(case["files"].clone()).expect("files")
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

fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("strip") => json!(strip_comments(case["text"].as_str().unwrap_or(""))),
        Some("group") => {
            let text = case["text"].as_str().unwrap_or("");
            let open = usize::try_from(case["open"].as_u64().unwrap_or(0)).unwrap_or(0);
            let found = byte_index(text, open).and_then(|b| read_group(text, b));
            match found {
                Some((value, end)) => {
                    json!({ "value": value, "end": text[..end].encode_utf16().count() })
                }
                None => Value::Null,
            }
        }
        Some("commands") => {
            let names: Vec<String> = serde_json::from_value(case["names"].clone()).expect("names");
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            json!(find_commands(&files(case), &names))
        }
        Some("grep") => {
            let re = Regex::new(case["pattern"].as_str().expect("pattern")).expect("pattern");
            json!(grep_tex(&files(case), &re))
        }
        Some("cites") => {
            let keys: Option<Vec<String>> = serde_json::from_value(case["keys"].clone()).ok();
            let keys: Option<Vec<&str>> = keys
                .as_ref()
                .map(|k| k.iter().map(String::as_str).collect());
            json!(cite_locations(&files(case), keys.as_deref()))
        }
        other => panic!("unknown op {other:?}"),
    }
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
