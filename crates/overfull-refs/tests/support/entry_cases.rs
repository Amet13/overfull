//! Runs one `{"op":…,"input":…}` case of `refs/entry.ts` and the provenance decisions of
//! `refs/verify.ts` (shared by the example that `scripts/entry-fuzz.mjs` drives and by the
//! golden test).
use overfull_bib::BibEntry;
use overfull_refs::{
    WorkRecord, entry_from_publisher_bibtex, entry_from_record, escape_loose_tex, escape_tex,
    generate_key, has_valid_provenance, html_unescape, is_author_provided, is_unproven, mark_cited,
    provenance_canonical, provenance_hash, provenance_of, sanitize_tex_value, strip_pictographs,
};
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
        line: 0,
        raw: String::new(),
        file: None,
    }
}

fn text(i: &Value) -> &str {
    i["text"].as_str().unwrap_or("")
}

pub fn run(case: &Value) -> Value {
    let i = &case["input"];
    match case["op"].as_str() {
        Some("key") => json!(generate_key(&entry(&i["entry"]))),
        Some("unescape") => json!(html_unescape(text(i))),
        Some("pictographs") => json!(strip_pictographs(text(i))),
        Some("loose") => json!(escape_loose_tex(text(i))),
        Some("escape") => json!(escape_tex(text(i))),
        Some("sanitize") => json!(sanitize_tex_value(text(i))),
        Some("record") => {
            let record: WorkRecord = serde_json::from_value(i["record"].clone()).expect("record");
            serde_json::to_value(entry_from_record(&record)).expect("entry")
        }
        Some("publisher") => serde_json::to_value(entry_from_publisher_bibtex(
            i["bibtex"].as_str().unwrap_or(""),
            i["doi"].as_str().unwrap_or(""),
        ))
        .expect("entry"),
        Some("provenance") => {
            let e = entry(&i["entry"]);
            let marked = mark_cited(
                &e,
                i["source"].as_str().unwrap_or(""),
                i["day"].as_str().unwrap_or(""),
            );
            json!({
                "canonical": provenance_canonical(&e),
                "hash": provenance_hash(&e),
                "marked": marked.get("x-overfull"),
                "of": provenance_of(&e),
                "ofMarked": provenance_of(&marked),
                "authorProvided": is_author_provided(&e),
                "valid": has_valid_provenance(&e),
                "validMarked": has_valid_provenance(&marked),
                "unproven": is_unproven(
                    &e,
                    i["status"].as_str().unwrap_or(""),
                    i["reason"].as_str()
                ),
            })
        }
        other => panic!("unknown op {other:?}"),
    }
}
