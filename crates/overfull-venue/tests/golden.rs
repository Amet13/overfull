//! Resolution and guessing must equal the TypeScript (`tests/golden/venue/*.json`, captured
//! by `scripts/venue-fuzz.mjs --capture`), and the embedded data must hold every `venues/*.yml`.

use overfull_venue::{
    GuessInput, ProfileData, ProfileRef, builtin_profiles_for_style_file, document_class_name,
    guess_venue, resolve_profile, venue_profile_data,
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(root().join(path)).unwrap()).unwrap()
}

#[test]
fn every_profile_resolves_like_the_typescript() {
    let golden = read("tests/golden/venue/profiles.json");
    let venues = venue_profile_data();
    for (name, expected) in golden.as_object().unwrap() {
        let got = resolve_profile(ProfileRef::Name(name), venues).unwrap();
        assert_eq!(&serde_json::to_value(&got).unwrap(), expected, "{name}");
    }
}

#[test]
fn the_captured_cases_agree() {
    let cases = read("tests/golden/venue/cases.json");
    let venues = venue_profile_data();
    for case in cases.as_array().unwrap() {
        let input = &case["input"];
        let got = match input["op"].as_str().unwrap() {
            "resolve" => {
                let resolved = if let Some(name) = input["name"].as_str() {
                    resolve_profile(ProfileRef::Name(name), venues)
                } else {
                    let inline: ProfileData =
                        serde_json::from_value(input["inline"].clone()).unwrap();
                    resolve_profile(ProfileRef::Inline(&inline), venues)
                };
                match resolved {
                    Ok(profile) => json!({ "profile": profile }),
                    Err(error) => json!({ "error": error.to_string() }),
                }
            }
            "styles" => json!(builtin_profiles_for_style_file(
                input["file"].as_str().unwrap()
            )),
            "class" => json!(document_class_name(input["source"].as_str().unwrap())),
            _ => {
                let file_names: Vec<String> =
                    serde_json::from_value(input["fileNames"].clone()).unwrap();
                let guess = GuessInput {
                    sources: input["sources"].as_str().unwrap(),
                    file_names: &file_names,
                    document_class: input["documentClass"].as_str(),
                };
                json!(guess_venue(&guess, &builtin_profiles_for_style_file))
            }
        };
        assert_eq!(got, case["output"], "{input}");
    }
}

#[test]
fn the_embedded_data_holds_every_yaml_file() {
    let mut ids: Vec<String> = fs::read_dir(root().join("venues"))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".yml").map(str::to_string)
        })
        .collect();
    ids.sort();
    let embedded: Vec<&str> = venue_profile_data().names().collect();
    assert_eq!(embedded, ids);
}

#[test]
fn an_unknown_name_lists_the_profiles() {
    let error = resolve_profile(ProfileRef::Name("nope"), venue_profile_data()).unwrap_err();
    let message = error.to_string();
    assert!(message.starts_with(
        "Unknown profile \"nope\". Built-in profiles: generic, thesis, paper, arxiv, double-blind. Venue profiles: aaai-2027,"
    ));
}

#[test]
fn a_looping_extends_chain_is_an_error_not_a_stack_overflow() {
    let data = r#"{"a": {"id": "a", "name": "A", "extends": "b"}, "b": {"id": "b", "name": "B", "extends": "a"}}"#;
    let venues = overfull_venue::Registry::from_json(data).unwrap();
    assert!(matches!(
        resolve_profile(ProfileRef::Name("a"), &venues),
        Err(overfull_venue::ProfileError::Cycle { .. })
    ));
}
