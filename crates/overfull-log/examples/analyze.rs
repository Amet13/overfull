//! `cargo run -p overfull-log --example analyze -- [--root DIR] < main.log` prints the
//! analysis (`build`, `output`, `parsed`) as JSON, for differential runs.
use std::io::Read;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut options = overfull_log::AnalyzeLogOptions::default();
    while let Some(arg) = args.next() {
        if arg == "--root" {
            options.root = args.next();
        }
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .expect("utf-8 on stdin");
    let analysis = overfull_log::analyze_log(&text, &options);
    let out = serde_json::json!({
        "build": analysis.build,
        "output": analysis.output,
        "parsed": analysis.parsed,
    });
    println!("{out}");
}
