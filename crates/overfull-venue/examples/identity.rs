//! `identity < cases.json` reads an array of cases and prints one result per case, for
//! `scripts/identity-fuzz.mjs`. Ops: `pdfpath`, `git`, `pdfauthor`, `figname`, `image`,
//! `stylefile`, `venuecheck`.
use serde_json::Value;
use std::io::Read;

#[path = "../tests/support/identity.rs"]
mod support;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let cases: Vec<Value> = serde_json::from_str(&input).expect("cases json");
    let out: Vec<Value> = cases.iter().map(support::run).collect();
    println!("{}", serde_json::to_string(&out).expect("json"));
}
