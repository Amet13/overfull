//! Runs one `{"op":…,"input":…}` case of the Problem builders of `refs/extra.ts` (shared by
//! the example that `scripts/problems-fuzz.mjs` drives and by the golden test).
use overfull_bib::BibEntry;
use overfull_refs::{
    RefResult, duplicate_problems, inconsistent_venue_problems, missing_venue_doi_problems,
    published_version_problems, retracted_problems, retraction_unchecked_problems,
    truncated_authors_problems, uncited_problems, unprotected_acronym_problems, venue_spelling,
};
use serde_json::{Value, json};
use std::collections::HashMap;

fn entry(v: &Value) -> BibEntry {
    BibEntry {
        key: v["key"].as_str().unwrap_or("").to_string(),
        kind: v["type"].as_str().unwrap_or("").to_string(),
        fields: v["fields"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default(),
        line: u32::try_from(v["line"].as_u64().unwrap_or(0)).unwrap_or(0),
        raw: v["raw"].as_str().unwrap_or("").to_string(),
        file: v["file"].as_str().map(String::from),
    }
}

fn entries(v: &Value) -> Vec<BibEntry> {
    v.as_array()
        .map(|a| a.iter().map(entry).collect())
        .unwrap_or_default()
}

fn results(v: &Value) -> Vec<RefResult> {
    serde_json::from_value(v.clone()).expect("results")
}

pub fn run(case: &Value) -> Value {
    let i = &case["input"];
    let list = entries(&i["entries"]);
    let by_key: HashMap<String, &BibEntry> = list.iter().map(|e| (e.key.clone(), e)).collect();
    let problems = match case["op"].as_str() {
        Some("retracted") => retracted_problems(&results(&i["results"]), &by_key),
        Some("unchecked") => retraction_unchecked_problems(&results(&i["results"])),
        Some("published") => published_version_problems(&results(&i["results"]), &by_key),
        Some("duplicate") => duplicate_problems(&list),
        Some("uncited") => {
            let cited: Vec<String> = i["cited"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|c| c.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            uncited_problems(&list, &cited)
        }
        Some("truncated") => truncated_authors_problems(&list),
        Some("acronym") => unprotected_acronym_problems(&list),
        Some("venue") => inconsistent_venue_problems(&list),
        Some("missing") => missing_venue_doi_problems(&list),
        Some("spelling") => {
            return json!(
                venue_spelling(i["name"].as_str().unwrap_or(""))
                    .map(|(family, spelling)| json!({ "family": family, "spelling": spelling }))
            );
        }
        other => panic!("unknown op {other:?}"),
    };
    serde_json::to_value(problems).expect("problems")
}
