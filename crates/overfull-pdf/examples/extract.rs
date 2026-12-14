//! `extract file.pdf` prints the facts of a PDF as JSON, for `scripts/pdf-extract-diff.mjs`.
use std::io::Write;

fn main() {
    let path = std::env::args().nth(1).expect("usage: extract FILE.pdf");
    let data = std::fs::read(&path).expect("readable file");
    match overfull_pdf::extract_pdf_facts(&data) {
        Ok(facts) => {
            let json = serde_json::to_string(&facts).expect("json");
            writeln!(std::io::stdout(), "{json}").expect("stdout");
        }
        Err(e) => {
            writeln!(std::io::stderr(), "{e}").expect("stderr");
            std::process::exit(1);
        }
    }
}
