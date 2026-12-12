//! `pack < cases.json` reads an array of `{"op":…,"input":…}` cases (the `.fls` reader, the
//! pack plan, comment stripping, pack warnings and the supplement rules) and prints one
//! result per case, for `scripts/pack-fuzz.mjs`.
use serde_json::Value;
use std::io::Read;

#[path = "../tests/support/cases.rs"]
mod cases;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let list: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = list.iter().map(cases::run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
