//! `verdict < cases.json` reads an array of `{"op":…,"input":…}` cases (the verdict
//! decisions of `refs/verify.ts` that need no network) and prints one result per case, for
//! `scripts/verdict-fuzz.mjs`.
#[path = "../tests/support/verdict_cases.rs"]
mod verdict_cases;
use serde_json::Value;
use std::io::Read;
use verdict_cases::run;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
