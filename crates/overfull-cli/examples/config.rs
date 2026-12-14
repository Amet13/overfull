//! Reads one JSON case per line (`scripts/config-fuzz.mjs`), builds its project folder, runs it and
//! prints the result as JSON (differential fuzzing of the config, project and safety modules).

#[path = "../tests/support/config_cases.rs"]
mod cases;

use std::io::BufRead;

fn main() {
    // The folder the cases run in: the first argument, so the caller knows the paths.
    let base = std::path::PathBuf::from(std::env::args().nth(1).expect("a base folder"));
    for (n, line) in std::io::stdin().lock().lines().enumerate() {
        let case: serde_json::Value = serde_json::from_str(&line.expect("line")).expect("JSON");
        let root = base.join(format!("ts-{n}")).to_string_lossy().into_owned();
        cases::materialize(&case["files"], &root);
        println!("{}", cases::run_case(&case, &root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
