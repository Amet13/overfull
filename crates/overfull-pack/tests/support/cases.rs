//! Runs one `{"op":…,"input":…}` case (shared by the example that `scripts/pack-fuzz.mjs`
//! drives and by the golden tests).
use overfull_pack::{
    PackOptions, PackWarningInput, SupplementEntry, SupplementOptions, pack_warnings, parse_fls,
    plan_pack, strip_comments, supplement_problems, supplement_rules,
};
use serde_json::{Value, json};

pub fn run(case: &Value) -> Value {
    let input = &case["input"];
    match case["op"].as_str() {
        Some("fls") => json!(parse_fls(input["text"].as_str().unwrap_or(""))),
        Some("plan") => {
            let o: PackOptions = serde_json::from_value(input.clone()).unwrap();
            json!(plan_pack(&o))
        }
        Some("strip") => json!(strip_comments(input["src"].as_str().unwrap_or(""))),
        Some("warnings") => {
            let o: PackWarningInput = serde_json::from_value(input.clone()).unwrap();
            json!(pack_warnings(&o))
        }
        Some("supplement") => {
            let entries: Vec<SupplementEntry> =
                serde_json::from_value(input["entries"].clone()).unwrap();
            let opts: SupplementOptions = serde_json::from_value(input["opts"].clone()).unwrap();
            json!(supplement_problems(&entries, &opts))
        }
        Some("rules") => json!(supplement_rules()),
        other => panic!("unknown op {other:?}"),
    }
}
