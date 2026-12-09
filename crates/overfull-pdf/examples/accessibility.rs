//! `accessibility < case.json` reads `{ "facts": …, "level": "required", "verapdf": … | null,
//! "sourceFigureProblems": […], "buildFailed": false, "verapdfNotRun": {…} }` and prints the
//! check result, for `scripts/accessibility-fuzz.mjs`. A missing `verapdf` key means veraPDF
//! was not asked for; `null` means it was not available.
use overfull_pdf::{
    AccessibilityOptions, CheckLevel, PdfFacts, VeraPdfInput, VeraPdfNotRun, accessibility_check,
};
use serde_json::Value;
use std::io::Read;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let case: Value = serde_json::from_str(&input).expect("case json");
    let facts: PdfFacts = serde_json::from_value(case["facts"].clone()).expect("facts");
    let level = match case["level"].as_str() {
        Some("recommended") => CheckLevel::Recommended,
        Some("off") => CheckLevel::Off,
        _ => CheckLevel::Required,
    };
    let verapdf = match case.get("verapdf") {
        None => VeraPdfInput::Unset,
        Some(Value::Null) => VeraPdfInput::NotAvailable,
        Some(v) => VeraPdfInput::Result(serde_json::from_value(v.clone()).expect("verapdf")),
    };
    let not_run = &case["verapdfNotRun"];
    let opts = AccessibilityOptions {
        verapdf,
        level,
        source_figure_problems: serde_json::from_value(case["sourceFigureProblems"].clone())
            .unwrap_or_default(),
        build_failed: case["buildFailed"].as_bool().unwrap_or(false),
        vera_pdf_not_run: VeraPdfNotRun {
            could_run: not_run["couldRun"].as_bool().unwrap_or(false),
            message: not_run["message"].as_str().map(str::to_string),
            fix: not_run["fix"].as_str().map(str::to_string),
        },
    };
    println!(
        "{}",
        serde_json::to_string(&accessibility_check(&facts, &opts)).expect("json")
    );
}
