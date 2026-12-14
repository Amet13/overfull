//! Reads one JSON case per line and prints the result as JSON, for `scripts/config-files-fuzz.mjs`
//! (differential fuzzing of the validators, `.latexmkrc`, main detection and bibliography discovery).

use overfull_cli::io::CliError;
use overfull_cli::paths::{safe_image, safe_jobname, safe_rel_path};
use overfull_cli::project_files::{detect_main, discover_bib, latexmkrc_dirs};
use serde_json::{Value, json};
use std::io::BufRead;

fn name(r: Result<String, CliError>) -> Value {
    match r {
        Ok(v) => json!({ "ok": v }),
        Err(CliError::Usage(m) | CliError::Internal(m)) => json!({ "error": m }),
    }
}

fn main() {
    for line in std::io::stdin().lock().lines() {
        let c: Value = serde_json::from_str(&line.expect("line")).expect("JSON");
        let s = |k: &str| c[k].as_str().unwrap_or_default().to_string();
        let out = match c["op"].as_str().unwrap_or_default() {
            "name" => match s("kind").as_str() {
                "jobname" => name(safe_jobname(&s("value"))),
                "rel" => name(safe_rel_path(&s("value"), &s("what"))),
                _ => name(safe_image(&s("value"), &s("what"))),
            },
            "rc" => {
                let r = latexmkrc_dirs(&s("root"));
                json!({ "outDir": r.out_dir, "auxDir": r.aux_dir, "jobname": r.jobname })
            }
            "main" => {
                let dirs: Vec<String> = c["dirs"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let r = detect_main(&s("root"), &dirs);
                json!({ "main": r.main, "how": r.how, "candidates": r.candidates })
            }
            _ => json!(discover_bib(&s("root"), &s("main"))),
        };
        println!("{out}");
    }
}
