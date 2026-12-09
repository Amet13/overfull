//! The accessibility check must equal the TypeScript on the captured cases
//! (`tests/golden/accessibility/cases.json`, written by `scripts/accessibility-fuzz.mjs
//! --capture`) and keep the behaviour of the cases in `pdf.test.ts`.

use overfull_model::{CheckStatus, Severity};
use overfull_pdf::{
    AccessibilityOptions, CheckLevel, PdfFacts, VeraPdfInput, VeraPdfNotRun, VeraPdfResult,
    accessibility_check, is_missing_alt, vera_pdf_rule_id,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[allow(clippy::needless_pass_by_value)]
fn facts(extra: Value) -> PdfFacts {
    let mut base = json!({
        "pageCount": 1,
        "pages": [{ "number": 1, "text": "", "widthMm": 210, "heightMm": 297 }],
        "info": {}, "xmp": {}, "tagged": true, "hasStructTree": true,
        "language": "en-US", "title": "T", "displayDocTitle": true,
        "figures": [], "pdfua": 2
    });
    for (k, v) in extra.as_object().unwrap() {
        base[k] = v.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn with_vera(v: Value) -> AccessibilityOptions {
    AccessibilityOptions {
        verapdf: VeraPdfInput::Result(serde_json::from_value::<VeraPdfResult>(v).unwrap()),
        ..AccessibilityOptions::default()
    }
}

#[test]
fn captured_cases_match_the_typescript() {
    let cases: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(root().join("tests/golden/accessibility/cases.json")).unwrap(),
    )
    .unwrap();
    assert!(cases.len() >= 30);
    for (i, case) in cases.iter().enumerate() {
        let input = &case["input"];
        let level = match input["level"].as_str() {
            Some("recommended") => CheckLevel::Recommended,
            Some("off") => CheckLevel::Off,
            _ => CheckLevel::Required,
        };
        let verapdf = match input.get("verapdf") {
            None => VeraPdfInput::Unset,
            Some(Value::Null) => VeraPdfInput::NotAvailable,
            Some(v) => VeraPdfInput::Result(serde_json::from_value(v.clone()).unwrap()),
        };
        let nr = &input["verapdfNotRun"];
        let opts = AccessibilityOptions {
            verapdf,
            level,
            source_figure_problems: serde_json::from_value(input["sourceFigureProblems"].clone())
                .unwrap(),
            build_failed: input["buildFailed"].as_bool().unwrap_or(false),
            vera_pdf_not_run: VeraPdfNotRun {
                could_run: nr["couldRun"].as_bool().unwrap_or(false),
                message: nr["message"].as_str().map(str::to_string),
                fix: nr["fix"].as_str().map(str::to_string),
            },
        };
        let f: PdfFacts = serde_json::from_value(input["facts"].clone()).unwrap();
        let got = serde_json::to_value(accessibility_check(&f, &opts)).unwrap();
        assert_eq!(got, case["want"], "case {i}");
    }
}

#[test]
fn an_untagged_pdf_is_inaccessible() {
    let f = facts(
        json!({ "tagged": false, "hasStructTree": false, "language": null, "title": null, "pdfua": null }),
    );
    let r = accessibility_check(&f, &AccessibilityOptions::default());
    assert_eq!(r.status, CheckStatus::Fail);
    let mut rules: Vec<_> = r.problems.iter().map(|p| p.rule.as_str()).collect();
    rules.sort_unstable();
    assert_eq!(
        rules,
        [
            "pdf-missing-language",
            "pdf-missing-title",
            "pdf-not-tagged",
            "pdfua-not-claimed"
        ]
    );
}

#[test]
fn a_tagged_pdf_passes_and_off_skips() {
    let r = accessibility_check(&facts(json!({})), &AccessibilityOptions::default());
    assert_eq!(r.status, CheckStatus::Pass);
    assert_eq!(r.problems.len(), 0);
    let off = accessibility_check(
        &facts(json!({ "tagged": false })),
        &AccessibilityOptions {
            level: CheckLevel::Off,
            ..Default::default()
        },
    );
    assert_eq!(off.status, CheckStatus::Skipped);
}

#[test]
fn display_doc_title_off_is_reported() {
    let r = accessibility_check(
        &facts(json!({ "displayDocTitle": false })),
        &AccessibilityOptions::default(),
    );
    assert_eq!(r.problems[0].rule, "pdf-missing-title");
    assert_eq!(r.problems[0].severity, Severity::Error);
    assert!(r.problems[0].message.contains("DisplayDocTitle"));
}

#[test]
fn unembedded_fonts_are_listed_once() {
    let font = |name: &str, embedded: bool| json!({ "name": name, "type": "Type 1", "embedded": embedded, "subset": false, "unicode": false });
    let f = facts(
        json!({ "fonts": [font("Helvetica", false), font("Helvetica", false), font("CMR10", true)] }),
    );
    let r = accessibility_check(&f, &AccessibilityOptions::default());
    assert_eq!(r.problems.len(), 1);
    assert_eq!(r.problems[0].rule, "font-not-embedded");
    assert_eq!(
        r.problems[0].data.as_ref().unwrap()["fonts"],
        json!(["Helvetica"])
    );
}

#[test]
fn missing_alt_counts_per_page_and_flags_placeholder_names() {
    let f = facts(json!({ "figures": [
        { "page": 1 }, { "page": 1, "alt": "chart.png" }, { "page": 2, "alt": "A bar chart" }
    ] }));
    let r = accessibility_check(
        &f,
        &AccessibilityOptions {
            level: CheckLevel::Recommended,
            ..Default::default()
        },
    );
    assert_eq!(r.problems.len(), 1);
    assert_eq!(r.problems[0].severity, Severity::Warning);
    assert_eq!(
        r.problems[0].message,
        "2 figures without alt text (LaTeX used the file name)"
    );
    assert_eq!(r.status, CheckStatus::Warn);
    assert!(is_missing_alt(Some("figs/a.PDF")) && !is_missing_alt(Some("A chart")));
}

#[test]
fn verapdf_not_run_error_and_empty_report() {
    let r = accessibility_check(
        &facts(json!({})),
        &AccessibilityOptions {
            verapdf: VeraPdfInput::NotAvailable,
            vera_pdf_not_run: VeraPdfNotRun {
                could_run: true,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert_eq!(r.status, CheckStatus::Warn);
    assert!(
        r.problems[0]
            .fix
            .as_ref()
            .unwrap()
            .contains("--engine docker")
    );
    let r = accessibility_check(
        &facts(json!({})),
        &with_vera(json!({ "compliant": false, "failures": [], "error": "PDF parse error" })),
    );
    assert_eq!(
        r.problems[0].message,
        "veraPDF could not validate the PDF: PDF parse error"
    );
    let r = accessibility_check(
        &facts(json!({})),
        &with_vera(json!({ "compliant": false, "failures": [] })),
    );
    assert_eq!(r.problems[0].rule, "verapdf");
    assert_ne!(r.summary.as_deref(), Some("Tagged, PDF/UA valid (veraPDF)"));
    let ok = accessibility_check(
        &facts(json!({})),
        &with_vera(json!({ "compliant": true, "failures": [] })),
    );
    assert_eq!(
        ok.summary.as_deref(),
        Some("Tagged, PDF/UA valid (veraPDF)")
    );
}

#[test]
fn clause_ids() {
    assert_eq!(vera_pdf_rule_id("8.2.5.26"), "verapdf-8-2-5-26");
    assert_eq!(vera_pdf_rule_id(" .. "), "verapdf");
}
