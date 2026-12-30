//! `commands/diff.ts`: a PDF that marks what changed since a git revision (latexdiff).

use crate::args::{Opt, parse};
use crate::commands::backend::note_project;
use crate::commands::build::resolve_engine;
use crate::config::{load_config, locate_project, require_main};
use crate::data;
use crate::io::{CliError, Io, json_out};
use crate::jspath::{basename, dirname, join, relative};
use crate::safety::{inside_root, inside_root_for_write, safe_rel_path};
use crate::text::js_trim;
use crate::tools::{
    RunOptions, RunResult, WhichOptions, docker_available, docker_run_args, image_unavailable,
    image_unavailable_message, run, which,
};
use serde_json::{Map, Value};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// latexdiff options to try, from best markup to most robust.
pub const ATTEMPTS: [&[&str]; 3] = [
    &[],
    &["--math-markup=0"],
    &["--math-markup=0", "--type=CFONT"],
];

/// Runs git (20 s at most); its trimmed output when it succeeds.
pub(crate) fn git(args: &[&str], cwd: &str) -> Option<String> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        if child.try_wait().ok()?.is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| crate::text::js_trim(&String::from_utf8_lossy(&out.stdout)).to_string())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Base {
    pub reference: String,
    pub note: Option<String>,
}

/// The revision to compare with: the merge-base with origin/main, unless that is HEAD itself
/// (on main, or nothing new on the branch), then HEAD~1. In a fresh repository (one commit) with
/// uncommitted changes: HEAD.
#[must_use]
pub fn default_base(cwd: &str) -> Option<Base> {
    let mb = git(&["merge-base", "HEAD", "origin/main"], cwd).filter(|s| !s.is_empty());
    let head = git(&["rev-parse", "HEAD"], cwd).filter(|s| !s.is_empty());
    if let Some(m) = &mb
        && Some(m) != head.as_ref()
    {
        return Some(Base {
            reference: m.clone(),
            note: None,
        });
    }
    let prev = git(&["rev-parse", "--verify", "--quiet", "HEAD~1"], cwd).filter(|s| !s.is_empty());
    let Some(prev) = prev else {
        // One commit: the uncommitted changes are the only thing to compare.
        let head = head?;
        let dirty = git(&["status", "--porcelain", "--untracked-files=no"], cwd)?;
        if dirty.is_empty() {
            return None;
        }
        return Some(Base {
            reference: head,
            note: Some(
                "This repository has one commit; comparing your uncommitted changes with HEAD."
                    .into(),
            ),
        });
    };
    Some(Base {
        reference: prev,
        note: mb.map(|_| "HEAD is already on origin/main; comparing with HEAD~1 instead.".into()),
    })
}

pub fn diff_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    let p = parse(
        args,
        &[
            Opt::string("base"),
            Opt::string("main"),
            Opt::string("out"),
            Opt::string("engine"),
            Opt::flag("json"),
            Opt::string("config"),
        ],
        "diff",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("diff").unwrap_or_default());
        return Ok(0);
    }
    if let Some(e) = p.str("engine")
        && !["auto", "local", "docker"].contains(&e)
    {
        return Err(CliError::Usage(format!(
            "--engine must be auto, local or docker, got \"{e}\""
        )));
    }
    let location = locate_project(&io.cwd, p.str("config"));
    note_project(io, &location);
    let main_arg = p
        .str("main")
        .filter(|m| !m.is_empty())
        .map(|m| location.rebase(m));
    // The jobname, and so the names of the build files, follows `--main`.
    let config = load_config(
        &location.root,
        p.str("config"),
        &io.env,
        main_arg.as_deref(),
    )?;
    if main_arg.is_none() {
        require_main(&config)?;
    }
    let main = safe_rel_path(&config.main, "main file")?;
    inside_root(&config.root, &main, "Main file")?;
    if !std::path::Path::new(&join(&config.root, &main)).exists() {
        return Err(CliError::Usage(format!("{main} not found. Pass --main.")));
    }
    if git(&["rev-parse", "--show-toplevel"], &config.root).is_none() {
        return Err(CliError::Usage(
            "Not a git repository: `overfull diff` compares against a git revision.".into(),
        ));
    }
    let explicit = p.str("base").filter(|b| !b.is_empty());
    if let Some(b) = explicit.filter(|b| b.starts_with('-')) {
        return Err(CliError::Usage(format!("Invalid revision \"{b}\".")));
    }
    let auto = if explicit.is_some() {
        None
    } else {
        default_base(&config.root)
    };
    let Some(base_ref) = explicit
        .map(str::to_string)
        .or_else(|| auto.as_ref().map(|a| a.reference.clone()))
    else {
        let head = git(&["rev-parse", "--verify", "--quiet", "HEAD"], &config.root);
        return Err(CliError::Usage(if head.is_some() {
            "No earlier revision to compare with: this repository has one commit and no uncommitted changes. Change the document and run `overfull diff --base HEAD` to see the changes, or pass `--base <ref>`.".into()
        } else {
            "No commit to compare with yet. Commit the document, change it, then run `overfull diff --base HEAD`.".into()
        }));
    };
    if let Some(note) = auto.as_ref().and_then(|a| a.note.as_deref()) {
        io.err(&format!("{note}\n"));
    }
    let Some(sha) = git(
        &["rev-parse", "--short", &format!("{base_ref}^{{commit}}")],
        &config.root,
    ) else {
        return Err(CliError::Usage(format!(
            "Unknown revision \"{base_ref}\". Try `git log --oneline` to pick one."
        )));
    };
    let top = git(&["rev-parse", "--show-toplevel"], &config.root).unwrap_or_default();
    let engine_arg = p.str("engine").filter(|e| !e.is_empty());
    let engine = resolve_engine(engine_arg.unwrap_or(&config.build.engine), &io.env)?;
    let local_diff =
        engine == "local" && which("latexdiff-vc", &io.env, WhichOptions::default()).is_some();
    if engine == "local" && !local_diff && !docker_available(&io.env) {
        return Err(CliError::Usage(
            "latexdiff-vc not found and Docker is not running. Install latexdiff (part of TeX Live) or start Docker.".into(),
        ));
    }
    let use_docker = !local_diff;
    let sub = {
        let r = relative(&top, &config.root);
        if r.is_empty() { ".".to_string() } else { r }
    };
    let exec = |cmd: &[String]| -> RunResult {
        if use_docker {
            let env = [
                ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
                ("GIT_CONFIG_KEY_0".to_string(), "safe.directory".to_string()),
                ("GIT_CONFIG_VALUE_0".to_string(), "/work".to_string()),
            ];
            run(
                "docker",
                &docker_run_args(&config.build.image, &top, cmd, Some(&sub), &env),
                RunOptions::default(),
            )
        } else {
            run(
                &cmd[0],
                &cmd[1..],
                RunOptions {
                    cwd: Some(&config.root),
                    ..RunOptions::default()
                },
            )
        }
    };
    let stem = {
        let base = basename(&main);
        match base.len().checked_sub(4) {
            Some(i) if base.is_char_boundary(i) && base[i..].eq_ignore_ascii_case(".tex") => {
                base[..i].to_string()
            }
            _ => base,
        }
    };
    let diff_tex = join(&dirname(&main), &format!("{stem}-diff{sha}.tex")).replace('\\', "/");
    let out_pdf = p
        .str("out")
        .filter(|o| !o.is_empty())
        .map_or_else(|| "overfull-diff.pdf".to_string(), |o| location.rebase(o));
    let out_abs = inside_root_for_write(&config.root, &out_pdf, "Output PDF")?;
    let jobname = "overfull-diff";
    let json = p.flag("json");
    let docker_failed = |r: &RunResult| -> Result<(), CliError> {
        if !use_docker || r.code != 125 {
            return Ok(());
        }
        // Docker itself failed (image missing, daemon error): not a latexdiff problem.
        io.err(&format!("{}\n", js_trim(&r.stderr)));
        Err(CliError::Usage(if image_unavailable(&r.stderr) {
            image_unavailable_message(&config.build.image)
        } else {
            format!(
                "Docker could not start {}. Check --image, OVERFULL_IMAGE or build.image in overfull.yml.",
                config.build.image
            )
        }))
    };
    let diff_abs = join(&config.root, &diff_tex);
    let result = (|| -> Result<i32, CliError> {
        let shown_base = if base_ref == sha
            || (base_ref.len() == 40
                && base_ref
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        {
            sha.clone()
        } else {
            format!("{base_ref} ({sha})")
        };
        io.err(&format!(
            "Comparing {main} with {shown_base}{}…\n",
            if use_docker {
                format!(" in {}", config.build.image)
            } else {
                String::new()
            }
        ));
        let mut last_error = String::new();
        for (idx, extra) in ATTEMPTS.iter().enumerate() {
            let mut cmd: Vec<String> = ["latexdiff-vc", "--git", "--flatten", "--force"]
                .iter()
                .map(|s| (*s).to_string())
                .collect();
            cmd.extend(extra.iter().map(|s| (*s).to_string()));
            cmd.extend(["-r".to_string(), sha.clone(), main.clone()]);
            let ld = exec(&cmd);
            docker_failed(&ld)?;
            if ld.code != 0 || !std::path::Path::new(&diff_abs).exists() {
                let text = js_trim(ld.error.as_deref().unwrap_or(&ld.stderr)).to_string();
                let lines: Vec<&str> = text.split('\n').collect();
                last_error = lines[lines.len().saturating_sub(8)..].join("\n");
                continue;
            }
            std::fs::create_dir_all(join(&config.root, DIFF_DIR))
                .map_err(|e| CliError::Internal(e.to_string()))?;
            let produced = join(&join(&config.root, DIFF_DIR), &format!("{jobname}.pdf"));
            let _ = std::fs::remove_file(&produced);
            let rc = std::path::Path::new(&join(&config.root, ".latexmkrc")).exists();
            let mut lcmd = vec!["latexmk".to_string()];
            if !rc {
                lcmd.push(crate::adopt::engine_flag(&config.root, &main).into());
            }
            lcmd.extend([
                "-interaction=nonstopmode".to_string(),
                format!("-jobname={jobname}"),
                format!("-outdir={DIFF_DIR}"),
                format!("-auxdir={DIFF_DIR}"),
                safe_rel_path(&diff_tex, "main file")?,
            ]);
            let lmk = exec(&lcmd);
            docker_failed(&lmk)?;
            if std::path::Path::new(&produced).exists()
                && (lmk.code == 0 || idx == ATTEMPTS.len() - 1)
            {
                std::fs::create_dir_all(dirname(&out_abs))
                    .map_err(|e| CliError::Internal(e.to_string()))?;
                std::fs::rename(&produced, &out_abs)
                    .map_err(|e| CliError::Internal(e.to_string()))?;
                if lmk.code != 0 {
                    io.err("The diff document had LaTeX errors; the PDF may be incomplete.\n");
                }
                let rel = relative(&io.cwd, &out_abs);
                let shown = if rel.is_empty() { out_pdf.clone() } else { rel };
                if json {
                    let mut m = Map::new();
                    m.insert("pdf".into(), shown.into());
                    m.insert("base".into(), base_ref.clone().into());
                    m.insert("sha".into(), sha.clone().into());
                    m.insert("complete".into(), (lmk.code == 0).into());
                    io.out(&json_out(m));
                } else {
                    io.out(&format!("{shown}\n"));
                }
                // An incomplete PDF is not a success, with or without --json.
                return Ok(i32::from(lmk.code != 0));
            }
            last_error = format!("latexmk failed on {diff_tex} (see {DIFF_DIR}/{jobname}.log)");
            if extra.len() < 2 {
                io.err(&format!(
                    "latexdiff markup did not compile; retrying with {}…\n",
                    ATTEMPTS[idx + 1].join(" ")
                ));
            }
        }
        let message = format!(
            "{last_error}\nCould not build a diff PDF. Try an older --base, or compare a smaller change."
        );
        if json {
            let mut e = Map::new();
            e.insert("code".into(), "diff-failed".into());
            e.insert("message".into(), message.into());
            let mut m = Map::new();
            m.insert("error".into(), Value::Object(e));
            io.out(&json_out(m));
        } else {
            io.err(&format!("{message}\n"));
        }
        Ok(1)
    })();
    // latexdiff writes <stem>-diff<sha>.tex next to the main file; it is removed afterwards.
    let _ = std::fs::remove_file(&diff_abs);
    result
}

/// Where latexmk writes the diff build (aux, log, PDF) so the project root stays clean.
const DIFF_DIR: &str = ".overfull/diff";

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &str, args: &[&str]) {
        let ok = Command::new("git")
            .args([
                "-c",
                "user.email=t@e.org",
                "-c",
                "user.name=T",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(ok.success());
    }

    #[test]
    fn base_of_a_small_repository() {
        let dir = std::env::temp_dir().join(format!("ovf-base-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_str().unwrap();
        sh(d, &["init", "-q", "-b", "main"]);
        assert_eq!(default_base(d), None);
        std::fs::write(dir.join("a.tex"), "a").unwrap();
        sh(d, &["add", "."]);
        sh(d, &["commit", "-q", "-m", "one"]);
        assert_eq!(default_base(d), None);
        std::fs::write(dir.join("a.tex"), "b").unwrap();
        let b = default_base(d).unwrap();
        assert!(b.note.unwrap().contains("one commit"));
        sh(d, &["commit", "-q", "-am", "two"]);
        let b = default_base(d).unwrap();
        assert_eq!(b.note, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
