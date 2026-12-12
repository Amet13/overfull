//! Runs one `{"op":…,"input":…}` case of the references check (shared by the example that
//! `scripts/check-refs-fuzz.mjs` drives and by the golden test).
use overfull_bib::{BibEntry, BibParseIssue};
use overfull_refs::{
    RefResult, RefsCheckOptions, bib_issue_problems, cite_hint, missing_keys, open_item_places,
    refs_check, refs_rules, reviewer_flagged_problems,
};
use overfull_venue::TexFile;
use serde_json::{Value, json};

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

fn tex_files(v: &Value) -> Vec<TexFile> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|f| TexFile {
                    path: f["path"].as_str().unwrap_or("").to_string(),
                    content: f["content"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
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

fn issues(v: &Value) -> Vec<BibParseIssue> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|i| BibParseIssue {
                    line: u32::try_from(i["line"].as_u64().unwrap_or(0)).unwrap_or(0),
                    message: i["message"].as_str().unwrap_or("").to_string(),
                    key: i["key"].as_str().map(String::from),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn rounds(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    (
                        r["path"].as_str().unwrap_or("").to_string(),
                        r["text"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn run(case: &Value) -> Value {
    let i = &case["input"];
    match case["op"].as_str() {
        Some("rules") => serde_json::to_value(refs_rules()).expect("rules"),
        Some("hint") => {
            let list = entries(&json!([i["entry"].clone()]));
            let e = i["entry"].is_object().then(|| &list[0]);
            json!(cite_hint(
                &serde_json::from_value(i["result"].clone()).expect("result"),
                e
            ))
        }
        Some("issues") => serde_json::to_value(bib_issue_problems(
            &issues(&i["issues"]),
            i["file"].as_str(),
        ))
        .expect("problems"),
        Some("missing") => {
            let files = tex_files(&i["texFiles"]);
            let t = i["texFiles"].is_array().then_some(files.as_slice());
            serde_json::to_value(missing_keys(
                &strings(&i["cited"]),
                &entries(&i["entries"]),
                t,
            ))
            .expect("problems")
        }
        Some("places") => {
            let places: Vec<Value> = open_item_places(i["text"].as_str().unwrap_or(""))
                .into_iter()
                .map(|f| json!({"file": f.file, "line": f.line, "endLine": f.end_line}))
                .collect();
            Value::Array(places)
        }
        Some("reviewer") => serde_json::to_value(reviewer_flagged_problems(
            &rounds(&i["rounds"]),
            &tex_files(&i["texFiles"]),
            &entries(&i["entries"]),
            &results(&i["results"]),
        ))
        .expect("problems"),
        Some("check") => {
            let opts = RefsCheckOptions {
                entries: i["entries"].is_array().then(|| entries(&i["entries"])),
                issues: issues(&i["issues"]),
                bib_file: i["bibFile"].as_str().map(String::from),
                extra: serde_json::from_value(i["extra"].clone()).unwrap_or_default(),
                require_provenance: i["requireProvenance"].as_bool().unwrap_or(false),
                report_uncited: i["reportUncited"].as_bool().unwrap_or(false),
                cited_keys: i["citedKeys"].is_array().then(|| strings(&i["citedKeys"])),
                review_rounds: rounds(&i["reviewRounds"]),
                tex_files: tex_files(&i["texFiles"]),
            };
            serde_json::to_value(refs_check(&results(&i["results"]), &opts)).expect("check")
        }
        other => panic!("unknown op {other:?}"),
    }
}
