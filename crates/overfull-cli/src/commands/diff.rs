//! `commands/diff.ts`: a PDF that marks what changed since a git revision (latexdiff). The
//! revision choice is here; the project layer it needs is not ported yet.

use crate::args::{Opt, parse};
use crate::commands::backend::{UNAVAILABLE, note_project};
use crate::config::{load_config, locate_project, require_main};
use crate::data;
use crate::io::{CliError, EXIT_INTERNAL, Io};
use crate::jspath::join;
use crate::safety::{inside_root, safe_rel_path};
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
    let config = load_config(&location.root, p.str("config"), &io.env, None)?;
    let main_arg = p.str("main").filter(|m| !m.is_empty());
    if main_arg.is_none() {
        require_main(&config)?;
    }
    let main = safe_rel_path(
        &main_arg.map_or_else(|| config.main.clone(), |m| location.rebase(m)),
        "main file",
    )?;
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
    if git(
        &["rev-parse", "--short", &format!("{base_ref}^{{commit}}")],
        &config.root,
    )
    .is_none()
    {
        return Err(CliError::Usage(format!(
            "Unknown revision \"{base_ref}\". Try `git log --oneline` to pick one."
        )));
    }
    // Choosing the engine, latexdiff and latexmk are not ported yet.
    io.err(&format!("overfull diff: {UNAVAILABLE}\n"));
    Ok(EXIT_INTERNAL)
}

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
