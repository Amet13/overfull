//! The veraPDF parser must equal the TypeScript on the fixture reports
//! (`tests/golden/verapdf/*.json`) and keep the behaviour of `pdf.test.ts`.

use overfull_pdf::parse_vera_pdf_report;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    fs::read_to_string(root().join("packages/core/test/fixtures/pdf").join(name)).unwrap()
}

#[test]
fn fixture_reports_match_the_golden_files() {
    let mut seen = 0;
    for entry in fs::read_dir(root().join("tests/golden/verapdf")).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
        let source = ["xml", "json"]
            .iter()
            .map(|ext| format!("{stem}.{ext}"))
            .find(|n| {
                root()
                    .join("packages/core/test/fixtures/pdf")
                    .join(n)
                    .exists()
            })
            .unwrap();
        let golden: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let got = serde_json::to_value(parse_vera_pdf_report(&fixture(&source))).unwrap();
        assert_eq!(got, golden, "{stem}");
        seen += 1;
    }
    assert_eq!(seen, 4);
}

#[test]
fn parses_xml() {
    let r = parse_vera_pdf_report(&fixture("verapdf-ua1.xml"));
    assert_eq!(r.error, None);
    assert!(!r.compliant);
    assert_ne!(r.failures.len(), 0);
    assert!(r.failures[0].specification.contains("ISO 14289"));
    assert!(r.failures[0].description.len() > 5);
}

#[test]
fn parses_json() {
    let r = parse_vera_pdf_report(&fixture("verapdf-ua2.json"));
    assert_eq!(r.error, None);
    assert_ne!(r.failures.len(), 0);
    assert!(
        r.failures
            .iter()
            .all(|f| !f.clause.is_empty() && f.failed_checks.get() > 0.0)
    );
}

#[test]
fn parses_a_compliant_json_report() {
    let r = parse_vera_pdf_report(&fixture("verapdf-compliant.json"));
    assert!(r.compliant);
    assert_eq!(r.failures.len(), 0);
}

#[test]
fn decodes_out_of_range_numeric_entities_without_panicking() {
    let xml = fixture("verapdf-ua1.xml").replacen(
        "<description>",
        "<description>Bad &#99999999; and &#xD800; entities ",
        1,
    );
    let r = parse_vera_pdf_report(&xml);
    assert_eq!(r.error, None);
    assert!(
        r.failures
            .iter()
            .any(|f| f.description.contains("Bad \u{FFFD} and \u{FFFD} entities"))
    );
}

#[test]
fn reports_errors_instead_of_failing() {
    assert!(parse_vera_pdf_report("").error.is_some());
    assert!(
        parse_vera_pdf_report("{oops")
            .error
            .unwrap()
            .contains("JSON")
    );
    assert!(
        parse_vera_pdf_report("<report><jobs/></report>")
            .error
            .is_some()
    );
}

#[test]
fn merges_failures_of_one_clause_and_collects_pages() {
    let report = json!({"report": {"jobs": [{"validationResult": [{
        "isCompliant": false,
        "details": {"ruleSummaries": [
            {"ruleStatus": "FAILED", "specification": "S", "clause": "7", "testNumber": 1,
             "failedChecks": 2, "description": "d",
             "checks": [{"status": "failed", "context": "root/pages[3]/x"},
                        {"status": "failed", "context": "root/pages[1]/y"}]},
            {"ruleStatus": "FAILED", "specification": "S", "clause": "7", "testNumber": 1,
             "failedChecks": 1, "description": "d",
             "checks": [{"status": "failed", "context": "root/pages[1]/z"},
                        {"status": "failed", "context": "root/pages[9]/w"}]}
        ]}
    }]}]}});
    let r = parse_vera_pdf_report(&report.to_string());
    assert_eq!(r.failures.len(), 1);
    let f = serde_json::to_value(&r.failures[0]).unwrap();
    assert_eq!(f["failedChecks"], 3);
    assert_eq!(f["pages"], json!([2, 4, 10]));
    assert_eq!(f["contexts"].as_array().unwrap().len(), 3);
}
