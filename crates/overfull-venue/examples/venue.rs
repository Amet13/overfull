//! `venue < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/venue-fuzz.mjs`:
//! `{"op":"resolve","name":…}`, `{"op":"resolve","inline":{…}}`, `{"op":"styles","file":…}`,
//! `{"op":"class","source":…}` and `{"op":"guess","sources":…,"fileNames":[…],"documentClass":…}`.
use overfull_venue::{
    GuessInput, ProfileData, ProfileRef, builtin_profiles_for_style_file, document_class_name,
    guess_venue, resolve_profile, venue_profile_data,
};
use serde_json::{Value, json};
use std::io::Read;

fn run(case: &Value) -> Value {
    match case["op"].as_str() {
        Some("resolve") => {
            let venues = venue_profile_data();
            let resolved = if let Some(name) = case["name"].as_str() {
                resolve_profile(ProfileRef::Name(name), venues)
            } else {
                let inline: ProfileData =
                    serde_json::from_value(case["inline"].clone()).expect("inline profile");
                resolve_profile(ProfileRef::Inline(&inline), venues)
            };
            match resolved {
                Ok(profile) => json!({ "profile": profile }),
                Err(error) => json!({ "error": error.to_string() }),
            }
        }
        Some("styles") => json!(builtin_profiles_for_style_file(
            case["file"].as_str().unwrap_or("")
        )),
        Some("class") => json!(document_class_name(case["source"].as_str().unwrap_or(""))),
        Some("guess") => {
            let file_names: Vec<String> =
                serde_json::from_value(case["fileNames"].clone()).unwrap_or_default();
            let input = GuessInput {
                sources: case["sources"].as_str().unwrap_or(""),
                file_names: &file_names,
                document_class: case["documentClass"].as_str(),
            };
            json!(guess_venue(&input, &builtin_profiles_for_style_file))
        }
        other => panic!("unknown op {other:?}"),
    }
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
