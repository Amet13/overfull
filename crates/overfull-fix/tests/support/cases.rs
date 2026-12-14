//! Runs one `{"op":…,"input":…}` case (shared by the example that `scripts/fix-fuzz.mjs`
//! drives and by the golden test).
use overfull_fix::{
    Edit, LocateResult, apply_edits, classify, locate_problems, locate_query, propose_fixes,
    unified_diff,
};
use overfull_model::{Problem, Report};
use serde_json::{Value, json};

fn edit(v: &Value) -> Edit {
    Edit {
        file: v["file"].as_str().unwrap_or("").to_string(),
        start: usize::try_from(v["start"].as_u64().unwrap_or(0)).unwrap_or(0),
        end: usize::try_from(v["end"].as_u64().unwrap_or(0)).unwrap_or(0),
        old: v["old"].as_str().unwrap_or("").to_string(),
        new: v["new"].as_str().unwrap_or("").to_string(),
    }
}

pub fn run(case: &Value) -> Value {
    let input = &case["input"];
    match case["op"].as_str() {
        Some("classify") => {
            let units: Vec<u16> = input["src"].as_str().unwrap_or("").encode_utf16().collect();
            json!(classify(&units))
        }
        Some("diff") => json!(unified_diff(
            input["file"].as_str().unwrap_or(""),
            input["from"].as_str().unwrap_or(""),
            input["to"].as_str().unwrap_or(""),
            3
        )),
        Some("apply") => {
            let edits: Vec<Edit> = input["edits"]
                .as_array()
                .unwrap()
                .iter()
                .map(edit)
                .collect();
            json!(apply_edits(input["src"].as_str().unwrap_or(""), &edits))
        }
        Some("propose") => {
            let problems: Vec<Problem> = serde_json::from_value(input["problems"].clone()).unwrap();
            let files = &input["files"];
            let read = |f: &str| files.get(f).and_then(Value::as_str).map(String::from);
            let p = propose_fixes(&problems, &read);
            json!({ "patches": p.patches, "skipped": p.skipped, "fixed": p.fixed })
        }
        Some("query") => {
            let problem: Problem = serde_json::from_value(input["problem"].clone()).unwrap();
            json!(locate_query(&problem))
        }
        Some("locate") => {
            let mut report: Report = serde_json::from_value(input["report"].clone()).unwrap();
            let results: Vec<LocateResult> =
                serde_json::from_value(input["results"].clone()).unwrap();
            let placed = locate_problems(&mut report, &|_| results.clone());
            json!({ "placed": placed, "report": report })
        }
        other => panic!("unknown op {other:?}"),
    }
}
