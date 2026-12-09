//! `checks < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/checks-fuzz.mjs`: `{"op":"color","files":[…],"allow":[…]}`,
//! `{"op":"placeholder","files":[…],"pages":[{"number":1,"text":…}],"allow":[…]}`,
//! `{"op":"aux","aux":…}` and `{"op":"mainend","pages":[…],"aux":…}`.
use overfull_pdf::PdfPage;
use overfull_venue::{
    TexFile, infer_main_text_end, leftover_color_problems, parse_aux_labels,
    placeholder_text_problems,
};
use serde_json::{Value, json};
use std::io::Read;

fn files(case: &Value) -> Vec<TexFile> {
    serde_json::from_value(case["files"].clone()).unwrap_or_default()
}

fn allow(case: &Value) -> Vec<String> {
    serde_json::from_value(case["allow"].clone()).unwrap_or_default()
}

fn pages(case: &Value) -> Vec<PdfPage> {
    case["pages"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|p| PdfPage {
                    number: u32::try_from(p["number"].as_u64().unwrap_or(0)).unwrap_or(0),
                    text: p["text"].as_str().unwrap_or("").to_string(),
                    width_mm: 0.0,
                    height_mm: 0.0,
                    text_box: None,
                    text_edges: None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("color") => json!(leftover_color_problems(&files(case), &allow(case))),
        Some("placeholder") => json!(placeholder_text_problems(
            &files(case),
            &pages(case),
            &allow(case)
        )),
        Some("aux") => json!(
            parse_aux_labels(case["aux"].as_str().unwrap_or(""))
                .into_iter()
                .map(|(name, label)| json!({ "name": name, "label": label }))
                .collect::<Vec<_>>()
        ),
        Some("mainend") => json!(infer_main_text_end(
            &pages(case),
            case["aux"].as_str().unwrap_or("")
        )),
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
