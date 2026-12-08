//! The rule registry must equal the TypeScript `logRules` (`tests/golden/rules/log.json`).

use overfull_log::log_rules;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

#[test]
fn log_rules_match_the_golden_file() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/rules/log.json");
    let golden: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(log_rules()).unwrap(), golden);
}

#[test]
fn every_rule_the_analysis_emits_is_registered() {
    use overfull_log::{AnalyzeLogOptions, analyze_log};
    let ids: Vec<String> = log_rules().into_iter().map(|r| r.id).collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    for entry in fs::read_dir(root).unwrap() {
        let log = entry.unwrap().path().join("main.log");
        let Ok(text) = fs::read_to_string(&log) else {
            continue;
        };
        let analysis = analyze_log(&text, &AnalyzeLogOptions::default());
        for p in analysis
            .build
            .problems
            .iter()
            .chain(&analysis.output.problems)
        {
            assert!(
                ids.contains(&p.rule),
                "{} emits unregistered rule {}",
                log.display(),
                p.rule
            );
        }
    }
}
