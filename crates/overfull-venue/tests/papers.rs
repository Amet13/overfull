//! The ML paper corpus (`tests/papers/<name>/`): each folder holds the sources and an
//! `expected.json` with the profile and the exact problems the venue check must report
//! (`rule file:line`). A false positive or a missed leftover fails here. To record a new
//! project's list, run with `CORPUS_CAPTURE=1`, read what it writes and keep only true problems.

use overfull_venue::{
    ProfileRef, TexFile, VenueContext, resolve_profile, venue_check, venue_profile_data,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |list| {
        list.iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    })
}

#[test]
fn every_paper_gets_exactly_its_expected_problems() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/papers");
    let capture = std::env::var_os("CORPUS_CAPTURE").is_some();
    let mut seen = 0;
    let mut dirs: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    dirs.sort();
    for dir in dirs.into_iter().filter(|p| p.is_dir()) {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let expected_path = dir.join("expected.json");
        let mut spec: Value =
            serde_json::from_str(&fs::read_to_string(&expected_path).unwrap()).unwrap();
        let mut paths = Vec::new();
        walk(&dir, &mut paths);
        let mut files: Vec<String> = paths
            .iter()
            .map(|p| {
                p.strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .filter(|f| f != "expected.json")
            .collect();
        files.extend(texts(&spec["extraFiles"]));
        let tex_files: Vec<TexFile> = files
            .iter()
            .filter(|f| [".tex", ".sty", ".cls"].iter().any(|e| f.ends_with(e)))
            .filter_map(|f| {
                fs::read_to_string(dir.join(f)).ok().map(|content| TexFile {
                    path: f.clone(),
                    content,
                })
            })
            .collect();
        let profile = resolve_profile(
            ProfileRef::Name(spec["profile"].as_str().unwrap()),
            venue_profile_data(),
        )
        .unwrap();
        let ctx = VenueContext {
            facts: None,
            aux: None,
            tex_files: Some(&tex_files),
            files: Some(&files),
            review_rounds: None,
            main: Some("main.tex"),
            log: None,
            bbl: None,
            repo_owners: None,
            git_user_names: None,
            images: None,
        };
        // 2026-06-01, as the TypeScript test fixed it.
        let result = venue_check(&profile, &ctx, 1_780_272_000_000.0);
        let mut got: Vec<String> = result
            .problems
            .iter()
            .map(|p| {
                match p
                    .location
                    .as_ref()
                    .and_then(|l| l.file.as_ref().map(|f| (f, l.line)))
                {
                    Some((file, Some(line))) => format!("{} {file}:{line}", p.rule),
                    Some((file, None)) => format!("{} {file}", p.rule),
                    None => p.rule.clone(),
                }
            })
            .collect();
        got.sort();
        if capture {
            spec["problems"] = json!(got);
            fs::write(
                &expected_path,
                format!("{}\n", serde_json::to_string_pretty(&spec).unwrap()),
            )
            .unwrap();
            continue;
        }
        let mut want = texts(&spec["problems"]);
        want.sort();
        assert_eq!(got, want, "{name}");
        seen += 1;
    }
    assert!(capture || seen >= 8, "only {seen} papers found");
}
