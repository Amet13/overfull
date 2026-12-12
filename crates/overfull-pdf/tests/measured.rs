//! The `pdfimages` parser, the low-resolution, small text and Type 3 checks and the measured
//! problems must equal the TypeScript on `tests/golden/pdf/images.json` and the cases captured
//! by `scripts/measured-fuzz.mjs --capture` (`tests/golden/pdf/measured.json`).

use overfull_pdf::{
    ImageOptions, PdfFacts, image_rules, low_resolution_image_problems, measured_pdf_problems,
    parse_pdfimages, small_text_problems, small_text_rules, type3_font_problems, type3_rules,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn read(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden/pdf")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn base() -> PdfFacts {
    serde_json::from_value(json!({
        "pageCount": 8, "pages": [], "info": {}, "xmp": {},
        "tagged": false, "hasStructTree": false, "figures": []
    }))
    .unwrap()
}

#[test]
fn images_golden_matches() {
    for case in read("images.json").as_array().unwrap() {
        let images = parse_pdfimages(case["text"].as_str().unwrap());
        assert!(same(&json!(images), &case["images"]));
        let mut facts = base();
        facts.images = Some(images);
        let got = json!(low_resolution_image_problems(
            &facts,
            &ImageOptions::default()
        ));
        assert!(
            same(&got, &case["problems"]),
            "{got} != {}",
            case["problems"]
        );
    }
}

#[test]
fn rules_and_captured_cases_match_the_typescript() {
    let golden = read("measured.json");
    let rules: Vec<_> = type3_rules()
        .into_iter()
        .chain(image_rules())
        .chain(small_text_rules())
        .collect();
    assert_eq!(json!(rules), golden["rules"]);
    let cases = golden["cases"].as_array().unwrap();
    assert!(cases.len() >= 250);
    for (i, case) in cases.iter().enumerate() {
        let input = &case["input"];
        let mut facts: PdfFacts = serde_json::from_value(input["facts"].clone()).unwrap();
        let opts: ImageOptions = serde_json::from_value(input["opts"].clone()).unwrap();
        let images = parse_pdfimages(input["images"].as_str().unwrap());
        facts.images = Some(images.clone());
        let got = json!({
            "images": images,
            "type3": type3_font_problems(&facts),
            "low": low_resolution_image_problems(&facts, &opts),
            "small": small_text_problems(&facts, opts.min_text_pt),
            "measured": measured_pdf_problems(&facts, &opts),
        });
        assert!(
            same(&got, &case["expected"]),
            "case {i}: {got}\n!= {}",
            case["expected"]
        );
    }
}

#[test]
fn small_text_needs_three_items() {
    let mut facts = base();
    facts.pages = serde_json::from_value(json!([
        { "number": 1, "text": "", "widthMm": 210, "heightMm": 297,
          "smallText": [{ "sizePt": 4.2, "text": "a" }, { "sizePt": 4.5, "text": "b" }] }
    ]))
    .unwrap();
    assert_eq!(small_text_problems(&facts, None), Vec::new());
}
