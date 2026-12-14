//! Runs one case of `scripts/config-fuzz.mjs` (an operation on a project folder) and returns its
//! result as JSON, the same shape the TypeScript side produces. Shared by the golden test and the
//! differential example.
#![allow(clippy::too_many_lines, clippy::map_unwrap_or)]

use overfull_cli::cache::{refs_cache_mode, refs_cache_path, symlink_on_path, user_cache_dir};
use overfull_cli::config::{latexmkrc_dirs, load_config, locate_project};
use overfull_cli::gcc::format_gcc;
use overfull_cli::io::CliError;
use overfull_cli::project::{
    detect_main, list_project_files, read_aux, read_if_exists, read_images, read_tex_files,
};
use overfull_cli::safety::{
    inside_root, inside_root_for_write, report_target, safe_image, safe_jobname, safe_rel_path,
};
use overfull_cli::tools::{Env, Platform};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn error(e: &CliError) -> Value {
    match e {
        CliError::Usage(m) => json!({ "error": { "kind": "usage", "message": m } }),
        CliError::Internal(m) => json!({ "error": { "kind": "internal", "message": m } }),
    }
}

fn wrap<T: serde::Serialize>(r: Result<T, CliError>) -> Value {
    match r {
        Ok(v) => json!({ "ok": v }),
        Err(e) => error(&e),
    }
}

fn env_of(v: &Value) -> Env {
    v.get("env")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default()
}

fn join(root: &str, rel: Option<&str>) -> String {
    match rel {
        None | Some("" | ".") => root.to_string(),
        Some(r) => format!("{root}/{r}"),
    }
}

/// Runs the case `c` in the project folder `root` (an absolute path).
#[must_use]
pub fn run_case(c: &Value, root: &str) -> Value {
    let op = s(c, "op").unwrap_or_default();
    let cwd = join(root, s(c, "cwd"));
    let arg = |k: &str| s(c, k).unwrap_or_default().to_string();
    match op {
        "load" => match load_config(&cwd, s(c, "explicit"), &env_of(c), s(c, "main")) {
            Ok(cfg) => json!({ "ok": serde_json::to_value(&cfg).expect("a config") }),
            Err(e) => error(&e),
        },
        "locate" => {
            let loc = locate_project(&cwd, s(c, "explicit"));
            let mut rebase = Map::new();
            for p in c["paths"].as_array().cloned().unwrap_or_default() {
                let p = p.as_str().unwrap_or_default().to_string();
                rebase.insert(p.clone(), loc.rebase(&p).into());
            }
            json!({ "ok": { "root": loc.root, "above": loc.above, "rebase": rebase } })
        }
        "list" => {
            let max = c.get("max").and_then(Value::as_u64).unwrap_or(20000);
            let r = list_project_files(root, usize::try_from(max).unwrap_or(20000));
            json!({ "ok": { "files": r.files, "truncated": r.truncated } })
        }
        "detect" => {
            let dirs: Vec<String> = c["outputDirs"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|d| d.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_else(|| vec![".".into()]);
            let d = detect_main(root, &dirs);
            json!({ "ok": {
                "main": d.main,
                "how": d.how.map(|h| match h {
                    overfull_cli::project::How::MainTex => "main.tex",
                    overfull_cli::project::How::OnlyDocument => "only document",
                    overfull_cli::project::How::MatchingBuildOutput => "matching build output",
                }),
                "candidates": d.candidates,
            } })
        }
        "aux" => wrap(read_aux(
            root,
            &arg("jobname"),
            s(c, "auxDir").unwrap_or("."),
        )),
        "texFiles" => {
            let files = overfull_cli::project::list_files(root);
            let mut skipped = Vec::new();
            let tex = read_tex_files(root, &files, &mut skipped);
            json!({ "ok": {
                "files": tex.iter().map(|t| json!({ "path": t.path, "content": t.content })).collect::<Vec<_>>(),
                "skipped": skipped.iter().map(|k| json!({ "path": k.path, "reason": k.reason })).collect::<Vec<_>>(),
            } })
        }
        "images" => {
            let files = overfull_cli::project::list_files(root);
            let imgs = read_images(root, &files, &arg("exclude"));
            json!({ "ok": imgs.iter().map(|i| json!({ "path": i.path, "size": i.bytes.len() })).collect::<Vec<_>>() })
        }
        "readIfExists" => wrap(read_if_exists(&join(root, s(c, "path")))),
        "latexmkrc" => match latexmkrc_dirs(root) {
            Ok(d) => {
                let mut m = Map::new();
                for (k, v) in [
                    ("outDir", d.out_dir),
                    ("auxDir", d.aux_dir),
                    ("jobname", d.jobname),
                ] {
                    if let Some(v) = v {
                        m.insert(k.into(), v.into());
                    }
                }
                json!({ "ok": m })
            }
            Err(e) => error(&e),
        },
        "safeJobname" => wrap(safe_jobname(&arg("value"))),
        "safeRelPath" => wrap(safe_rel_path(
            &arg("value"),
            s(c, "what").unwrap_or("main file"),
        )),
        "safeImage" => wrap(safe_image(&arg("value"), s(c, "where").unwrap_or("image"))),
        "insideRoot" => wrap(inside_root(root, &arg("path"), "path")),
        "insideRootForWrite" => wrap(inside_root_for_write(root, &arg("path"), "output")),
        "reportTarget" => wrap(
            report_target(root, &arg("path"), "report")
                .map(|t| json!({ "path": t.path, "inProject": t.in_project })),
        ),
        "symlinkOnPath" => {
            json!({ "ok": symlink_on_path(root, &join(root, s(c, "file"))) })
        }
        "refsCachePath" => {
            json!({ "ok": refs_cache_path(root, &arg("mode"), &env_of(c)) })
        }
        "refsCacheMode" => {
            json!({ "ok": refs_cache_mode(c["flag"].as_bool().unwrap_or(false), &env_of(c)) })
        }
        "userCacheDir" => {
            let p = if s(c, "platform") == Some("win32") {
                Platform::Win32
            } else {
                Platform::Posix
            };
            json!({ "ok": user_cache_dir(&env_of(c), p) })
        }
        "gcc" => {
            let report = serde_json::from_value(c["report"].clone()).expect("a report");
            json!({ "ok": format_gcc(&report) })
        }
        other => {
            json!({ "error": { "kind": "internal", "message": format!("unknown op {other}") } })
        }
    }
}

/// Writes the files of a case under `root`: a string is a file, `{ "symlink": target }` a
/// symlink, `{ "dir": true }` a folder, `{ "fifo": true }` a named pipe.
pub fn materialize(files: &Value, root: &str) {
    let Some(files) = files.as_object() else {
        return;
    };
    std::fs::create_dir_all(root).expect("root");
    for (path, spec) in files {
        let full = format!("{root}/{path}");
        if let Some(parent) = std::path::Path::new(&full).parent() {
            std::fs::create_dir_all(parent).expect("parent");
        }
        match spec {
            Value::String(text) => std::fs::write(&full, text).expect("file"),
            Value::Object(o) if o.contains_key("symlink") => {
                std::os::unix::fs::symlink(o["symlink"].as_str().unwrap_or_default(), &full)
                    .expect("symlink");
            }
            Value::Object(o) if o.contains_key("fifo") => {
                assert!(
                    std::process::Command::new("mkfifo")
                        .arg(&full)
                        .status()
                        .expect("mkfifo")
                        .success()
                );
            }
            _ => std::fs::create_dir_all(&full).expect("dir"),
        }
    }
}
