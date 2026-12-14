//! Runs one `{"op":…,"input":…}` case of the verdict decisions (shared by the example that
//! `scripts/verdict-fuzz.mjs` drives and by the golden test).
use overfull_refs::{
    Assessment, EntryKind, Evidence, Identifiers, RefDifference, RefResult, Retitled,
    SourceFailure, Verdict, VerifyOptions, WorkRecord, failures_text, from_assessment, is_skipped,
    last_failures, no_match, not_found_quorum, source_name, sources_text, to_matched,
    with_broken_ids,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn get<T: DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).expect("case shape")
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn assessment(v: &Value) -> Assessment {
    Assessment {
        record: get::<WorkRecord>(&v["record"]),
        verdict: get::<Verdict>(&v["verdict"]),
        title_score: v["titleScore"].as_f64().unwrap_or(0.0),
        author_overlap: v["authorOverlap"].as_f64(),
        year_diff: v["yearDiff"].as_f64(),
        differences: get::<Vec<RefDifference>>(&v["differences"]),
        different_work: v["differentWork"].as_bool().unwrap_or(false),
        score: v["score"].as_f64().unwrap_or(0.0),
    }
}

fn evidence(v: &Value) -> Evidence {
    Evidence {
        assessments: v["assessments"]
            .as_array()
            .map(|a| a.iter().map(assessment).collect())
            .unwrap_or_default(),
        searched: strings(&v["searched"]),
        failures: get::<Vec<SourceFailure>>(&v["failures"]),
        doi_missing: v["doiMissing"].as_bool().unwrap_or(false),
        arxiv_missing: v["arxivMissing"].as_bool().unwrap_or(false),
        queries: strings(&v["queries"]),
        retitled: v
            .get("retitled")
            .filter(|r| !r.is_null())
            .map(|r| Retitled {
                record: get::<WorkRecord>(&r["record"]),
                newest: get::<WorkRecord>(&r["newest"]),
            }),
        ..Evidence::default()
    }
}

fn identifiers(v: &Value) -> Identifiers {
    Identifiers {
        arxiv_id: v["arxivId"].as_str().map(String::from),
        doi: v["doi"].as_str().map(String::from),
        openreview_id: v["openreviewId"].as_str().map(String::from),
        ..Identifiers::default()
    }
}

pub fn run(case: &Value) -> Value {
    let i = &case["input"];
    match case["op"].as_str() {
        Some("quorum") => json!(not_found_quorum(&strings(&i["searched"]))),
        Some("name") => json!(source_name(i["source"].as_str().unwrap_or(""))),
        Some("matched") => json!(to_matched(&get::<WorkRecord>(&i["record"]))),
        Some("skipped") => json!(is_skipped(
            i["key"].as_str().unwrap_or(""),
            i["note"].as_str(),
            i["annote"].as_str(),
            &strings(&i["ignore"])
        )),
        Some("sources-text") => json!(sources_text(&strings(&i["sources"]))),
        Some("last-failures") => json!(last_failures(&get::<Vec<SourceFailure>>(&i["failures"]))),
        Some("failures-text") => json!(failures_text(&get::<Vec<SourceFailure>>(&i["failures"]))),
        Some("from") => json!(from_assessment(
            &get::<RefResult>(&i["base"]),
            &assessment(&i["a"]),
            &evidence(&i["ev"])
        )),
        Some("broken") => json!(with_broken_ids(
            &get::<RefResult>(&i["result"]),
            &identifiers(&i["ids"]),
            &evidence(&i["ev"])
        )),
        Some("no-match") => {
            let kind = match i["kind"].as_str() {
                Some("scholarly") => EntryKind::Scholarly,
                Some("maybe-indexed") => EntryKind::MaybeIndexed,
                _ => EntryKind::NotIndexed,
            };
            let options = VerifyOptions {
                sources: i.get("sources").filter(|s| !s.is_null()).map(strings),
            };
            json!(no_match(
                &options,
                &get::<RefResult>(&i["base"]),
                i["entryType"].as_str().unwrap_or(""),
                kind,
                &identifiers(&i["ids"]),
                &evidence(&i["ev"])
            ))
        }
        other => panic!("unknown op {other:?}"),
    }
}
