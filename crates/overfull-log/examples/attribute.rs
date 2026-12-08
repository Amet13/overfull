//! `attribute < case.json` reads `{problems, bbl?, bibs, texFiles?}` and prints the problems
//! after bibliography attribution, for `scripts/bibliography-fuzz.mjs`.
use overfull_log::{BibliographySources, TexFile, attribute_bibliography};
use overfull_model::Problem;
use serde::Deserialize;
use std::io::Read;

#[derive(Deserialize)]
struct File {
    file: String,
    text: String,
}
#[derive(Deserialize)]
struct Bbl {
    path: String,
    text: String,
}
#[derive(Deserialize)]
struct Case {
    problems: Vec<Problem>,
    bbl: Option<Bbl>,
    bibs: Vec<File>,
    #[serde(rename = "texFiles")]
    tex_files: Option<Vec<TexFile>>,
}

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("utf-8");
    let case: Case = serde_json::from_str(&input).expect("case json");
    let src = BibliographySources {
        bbl: case.bbl.map(|b| (b.path, b.text)),
        bibs: case.bibs.into_iter().map(|b| (b.file, b.text)).collect(),
        tex_files: case.tex_files,
    };
    let out = attribute_bibliography(case.problems, &src);
    println!("{}", serde_json::to_string(&out).expect("json"));
}
