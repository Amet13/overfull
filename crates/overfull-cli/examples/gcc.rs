//! `gcc < reports.json` reads an array of reports and prints their GCC-style text as a JSON
//! array of strings, for `scripts/gcc-fuzz.mjs`.
use overfull_model::Report;
use std::io::Read;

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let list: Vec<Report> = serde_json::from_str(&input).expect("reports json");
    let out: Vec<String> = list.iter().map(overfull_cli::gcc::format_gcc).collect();
    let mut all = out;
    all.push(overfull_cli::gcc::VSCODE_TASKS.to_string());
    println!("{}", serde_json::to_string(&all).expect("json"));
}
