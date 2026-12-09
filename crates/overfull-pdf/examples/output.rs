//! `output < case.json` reads `{ "facts": …, "fonts": [text…] }` and prints
//! `{ "problems": …, "fonts": [[font…]…] }`, for `scripts/pdf-fuzz.mjs`.
use overfull_pdf::{PdfFacts, parse_pdffonts, pdf_output_problems};
use serde_json::{Value, json};
use std::io::Read;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let case: Value = serde_json::from_str(&input).expect("case json");
    let facts: PdfFacts = serde_json::from_value(case["facts"].clone()).expect("facts");
    let fonts: Vec<_> = case["fonts"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| parse_pdffonts(t.as_str().unwrap_or("")))
                .collect()
        })
        .unwrap_or_default();
    println!(
        "{}",
        json!({ "problems": pdf_output_problems(&facts), "fonts": fonts })
    );
}
