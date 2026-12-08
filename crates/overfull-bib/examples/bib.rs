//! `cargo run -p overfull-bib --example bib < refs.bib` prints what the TypeScript
//! reference computes for the same text, as JSON, for differential runs
//! (`scripts/bib-fuzz.mjs`).
use std::io::Read;

fn main() {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .expect("utf-8 on stdin");
    println!("{}", overfull_bib::reference_report(&text));
}
