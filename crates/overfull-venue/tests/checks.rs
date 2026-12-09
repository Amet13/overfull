//! The leftover, aux and main-end checks must equal the TypeScript
//! (`tests/golden/venue-checks/cases.json`, captured by `scripts/checks-fuzz.mjs --capture`).

use overfull_pdf::PdfPage;
use overfull_venue::{
    TexFile, infer_main_text_end, leftover_color_problems, parse_aux_labels,
    placeholder_text_problems,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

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

#[test]
fn the_captured_cases_agree() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden/venue-checks/cases.json");
    let cases: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 300);
    for case in cases {
        assert_eq!(run(&case["input"]), case["output"], "{}", case["input"]);
    }
}

fn tex(content: &str) -> Vec<TexFile> {
    vec![TexFile {
        path: "main.tex".into(),
        content: content.into(),
    }]
}

#[test]
fn comments_and_allowed_macros_are_not_reported() {
    let src = tex("% TODO later\n\\todo{x}\nLorem ipsum\n");
    assert_eq!(placeholder_text_problems(&src, &[], &[]).len(), 2);
    let allow = vec!["\\todo".to_string()];
    let left = placeholder_text_problems(&src, &[], &allow);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].location.as_ref().and_then(|l| l.line), Some(3));
}

#[test]
fn colors_are_reported_with_their_line() {
    let src = tex("a\n\\textcolor{red}{b}\n\\textcolor{darkred}{c}\n\\hl{d}\n");
    let found = leftover_color_problems(&src, &[]);
    let lines: Vec<_> = found
        .iter()
        .map(|p| p.location.as_ref().unwrap().line)
        .collect();
    assert_eq!(lines, [Some(2), Some(4)]);
}

#[test]
fn the_main_text_ends_before_a_references_page() {
    let page = |number: u32, text: &str| PdfPage {
        number,
        text: text.into(),
        width_mm: 0.0,
        height_mm: 0.0,
        text_box: None,
        text_edges: None,
    };
    let pages = [
        page(1, "Intro"),
        page(2, "Body"),
        page(3, "References\n[1] x"),
    ];
    let end = infer_main_text_end(&pages, "").unwrap();
    assert_eq!(
        (end.page, end.heading_page, end.heading.as_str()),
        (2, 3, "References")
    );
}
