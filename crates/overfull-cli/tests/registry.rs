//! The generated rule table agrees with the Rust registries that exist so far.

use overfull_cli::data::cli;
use serde_json::Value;

fn table_rule(id: &str) -> Value {
    Value::Object(
        cli()
            .rules
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("{id}"))
            .clone(),
    )
}

#[test]
fn log_and_pdf_registries_match_the_table() {
    let mut n = 0;
    for r in overfull_log::log_rules()
        .into_iter()
        .chain(overfull_pdf::pdf_rules())
    {
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            table_rule(&r.id),
            "{}",
            r.id
        );
        n += 1;
    }
    assert!(n > 40);
}

#[test]
fn rule_ids_are_unique() {
    let mut ids: Vec<_> = cli()
        .rules
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n);
}
