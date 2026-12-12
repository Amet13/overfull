//! `check < cases.json` reads an array of `{"op":…,"input":…}` cases (the Problem
//! builders of `refs/extra.ts`) and prints one result per case, for
//! `scripts/check-refs-fuzz.mjs`.
#[path = "../tests/support/check_cases.rs"]
mod check_cases;
use check_cases::run;
use serde_json::Value;
use std::io::Read;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
