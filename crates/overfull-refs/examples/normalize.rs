//! `normalize < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/normalize-fuzz.mjs`. Each case is `{"op":…, …}` with the operations of
//! `overfull_refs::normalize` (see `run`).
use overfull_refs::{
    ascii_normalize_title, code_point_text, decode_numeric_entities, fold_name, fold_text,
    names_match, normalize_title, strip_cdata, strip_markup, strip_tags, title_similarity,
};
use serde_json::{Value, json};
use std::io::Read;

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().unwrap_or("").to_string()
}

fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("stripTags") => json!(strip_tags(&text(case, "a"))),
        Some("codePoint") => json!(code_point_text(case["n"].as_u64().unwrap_or(u64::MAX))),
        Some("stripCdata") => json!(strip_cdata(&text(case, "a"))),
        Some("numericEntities") => json!(decode_numeric_entities(&text(case, "a"))),
        Some("stripMarkup") => json!(strip_markup(&text(case, "a"))),
        Some("foldText") => json!(fold_text(&text(case, "a"))),
        Some("asciiTitle") => json!(ascii_normalize_title(&text(case, "a"))),
        Some("normalizeTitle") => json!(normalize_title(
            &text(case, "a"),
            case["tex"].as_bool().unwrap_or(true)
        )),
        Some("similarity") => json!(title_similarity(&text(case, "a"), &text(case, "b"))),
        Some("foldName") => json!(fold_name(&text(case, "a"))),
        Some("namesMatch") => json!(names_match(&text(case, "a"), &text(case, "b"))),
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
