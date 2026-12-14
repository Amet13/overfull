//! `verify < cases.json` reads an array of `{"op":…,"input":…}` cases (the HTTP client,
//! `lookup` and `verify_entries` on the recordings, and their pure helpers) and prints one
//! result per case, for `scripts/verify-fuzz.mjs`.
#[path = "../tests/support/verify_cases.rs"]
mod verify_cases;
use serde_json::Value;
use std::io::Read;
use verify_cases::run;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
