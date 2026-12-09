//! `verapdf < reports.json` reads a JSON array of report texts and prints the parsed result
//! of each, for `scripts/verapdf-fuzz.mjs`.
use overfull_pdf::parse_vera_pdf_report;
use serde_json::Value;
use std::io::Read;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let reports: Vec<String> = serde_json::from_str(&input).expect("array of strings");
    let results: Vec<Value> = reports
        .iter()
        .map(|r| serde_json::to_value(parse_vera_pdf_report(r)).expect("result"))
        .collect();
    println!("{}", Value::Array(results));
}
