//! `measured < case.json` reads `{ "images": text, "facts": …, "opts": … }` and prints the
//! parsed images and the measured problems, for `scripts/measured-fuzz.mjs`.
use overfull_pdf::{
    ImageOptions, PdfFacts, low_resolution_image_problems, measured_pdf_problems, parse_pdfimages,
    small_text_problems, type3_font_problems,
};
use serde_json::{Value, json};
use std::io::Read;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let case: Value = serde_json::from_str(&input).expect("case json");
    let mut facts: PdfFacts = serde_json::from_value(case["facts"].clone()).expect("facts");
    let opts: ImageOptions = serde_json::from_value(case["opts"].clone()).expect("opts");
    let images = parse_pdfimages(case["images"].as_str().unwrap_or(""));
    facts.images = Some(images.clone());
    println!(
        "{}",
        json!({
            "images": images,
            "type3": type3_font_problems(&facts),
            "low": low_resolution_image_problems(&facts, &opts),
            "small": small_text_problems(&facts, opts.min_text_pt),
            "measured": measured_pdf_problems(&facts, &opts),
        })
    );
}
