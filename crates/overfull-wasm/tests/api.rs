//! The browser entry gives the same build and output sections as the golden log
//! reports, and renders every format from the JSON it returns.

use overfull_wasm::{VERSION, check_log, render};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_corpus_log_matches_its_golden_sections() {
    let mut count = 0;
    for entry in fs::read_dir(repo().join("tests/golden/log")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let log = fs::read_to_string(repo().join("corpus").join(&name).join("main.log")).unwrap();
        let golden: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let report: Value = serde_json::from_str(&check_log(&log, "main.tex")).unwrap();
        let checks = report["checks"].as_array().unwrap();
        assert_eq!(checks.len(), 2, "{name}");
        assert_eq!(checks[0], golden["build"], "{name}: build");
        assert_eq!(checks[1], golden["output"], "{name}: output");
        assert_eq!(report["tool"], "overfull");
        assert_eq!(report["version"], VERSION);
        assert_eq!(report["target"], "main.tex");
        count += 1;
    }
    assert!(count >= 55, "only {count} golden logs");
}

#[test]
fn a_report_renders_in_every_format() {
    let log = fs::read_to_string(repo().join("corpus/ampersand-in-text/main.log")).unwrap();
    let json = check_log(&log, "main.tex");
    assert_eq!(render(&json, "json").unwrap(), json);
    assert!(render(&json, "markdown").unwrap().contains("Overfull"));
    assert!(render(&json, "html").unwrap().starts_with("<!doctype html"));
    assert!(render(&json, "human").unwrap().contains("FAIL"));
}

#[test]
fn bad_input_is_an_error_not_a_panic() {
    assert!(
        render("{}", "json")
            .unwrap_err()
            .contains("not an Overfull report")
    );
    assert!(render("not json", "json").is_err());
    let json = check_log("", "main.tex");
    assert!(render(&json, "pdf").unwrap_err().contains("unknown format"));
}

#[test]
fn offline_references_match_the_typescript_golden() {
    use overfull_wasm::{InputFile, check_references};
    let cases: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(repo().join("tests/golden/wasm/references.json")).unwrap(),
    )
    .unwrap();
    assert_ne!(cases.len(), 0, "golden has cases");
    for case in &cases {
        let pick = |kind: &str| -> Vec<InputFile> {
            case["files"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["kind"] == kind)
                .map(|f| InputFile {
                    name: f["name"].as_str().unwrap().to_string(),
                    text: f["text"].as_str().unwrap().to_string(),
                })
                .collect()
        };
        let got: Value =
            serde_json::from_str(&check_references(&pick("bib"), &pick("aux")).unwrap()).unwrap();
        assert_eq!(got, case["expected"], "{}", case["name"]);
    }
}

#[test]
fn venue_check_matches_the_typescript_golden() {
    use overfull_wasm::check_venue;
    let cases: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(repo().join("tests/golden/wasm/venue.json")).unwrap(),
    )
    .unwrap();
    assert!(cases.len() >= 300, "golden has cases");
    for case in &cases {
        let input = serde_json::to_string(&case["input"]).unwrap();
        let got: Value =
            serde_json::from_str(&check_venue(&input, case["now"].as_f64().unwrap()).unwrap())
                .unwrap();
        assert_eq!(got, case["expected"], "{}", case["name"]);
    }
}

#[test]
fn venue_check_rejects_bad_input() {
    use overfull_wasm::check_venue;
    assert!(
        check_venue("nope", 0.0)
            .unwrap_err()
            .contains("bad venue input")
    );
    assert!(check_venue(r#"{"profile":"no-such-venue"}"#, 0.0).is_err());
}

#[test]
fn accessibility_check_matches_the_typescript_golden() {
    use overfull_wasm::check_accessibility;
    let cases: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(repo().join("tests/golden/wasm/accessibility.json")).unwrap(),
    )
    .unwrap();
    assert!(cases.len() >= 100, "golden has cases");
    for case in &cases {
        let input = serde_json::to_string(&case["input"]).unwrap();
        let got: Value = serde_json::from_str(&check_accessibility(&input).unwrap()).unwrap();
        assert_eq!(got, case["expected"], "{}", case["name"]);
    }
    assert!(
        check_accessibility("nope")
            .unwrap_err()
            .contains("bad accessibility input")
    );
}

fn fixture(name: &str) -> Vec<u8> {
    fs::read(repo().join(format!("packages/core/test/fixtures/pdf/{name}.pdf"))).unwrap()
}

#[test]
fn pdf_facts_feed_the_accessibility_and_venue_checks() {
    use overfull_wasm::{check_accessibility, check_venue, pdf_facts};
    let run = |name: &str| -> (Value, Value) {
        let facts: Value = serde_json::from_str(&pdf_facts(&fixture(name)).unwrap()).unwrap();
        let input = serde_json::json!({"profile": "neurips-2026", "facts": facts}).to_string();
        let access: Value = serde_json::from_str(&check_accessibility(&input).unwrap()).unwrap();
        let venue: Value = serde_json::from_str(&check_venue(&input, 0.0).unwrap()).unwrap();
        (access, venue)
    };
    let (tagged, venue) = run("tagged");
    assert_eq!(tagged["check"], "accessibility");
    assert_eq!(tagged["status"], "pass", "{tagged}");
    assert_eq!(venue["check"], "venue");
    assert_eq!(venue["stats"]["pages"], 1);
    let (untagged, _) = run("untagged");
    assert_ne!(untagged["status"], "pass");
    assert!(
        untagged["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["rule"] == "pdf-not-tagged")
    );
    assert!(
        overfull_wasm::pdf_facts(b"not a pdf")
            .unwrap_err()
            .contains("cannot read the PDF")
    );
}
