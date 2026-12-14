//! `commands/fix.ts`: the changes that fix what the build log reports, as a diff; `--apply`
//! writes them.

use super::backend::{Backend, BuildCheck, UNAVAILABLE, note_project};
use crate::args::{Opt, parse};
use crate::config::locate_project;
use crate::data;
use crate::io::{CliError, EXIT_INTERNAL, Io, json_out};
use crate::safety::inside_root;
use crate::text::js_trim;
use overfull_fix::{Edit, Patch, Skipped, apply_edits, propose_fixes};
use overfull_model::{Problem, Severity};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::process::{Command, Stdio};

/// The file's text, or `None` for anything but a regular file inside the project. The file is
/// opened and checked through the same handle, so it cannot change between check and read.
#[must_use]
pub fn read_source(root: &str, file: &str) -> Option<String> {
    let abs = inside_root(root, file, "File").ok()?;
    let link = std::fs::symlink_metadata(&abs).ok()?;
    if !link.file_type().is_file() {
        return None;
    }
    let f = std::fs::File::open(&abs).ok()?;
    let meta = f.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (meta.dev(), meta.ino()) != (link.dev(), link.ino()) {
            return None;
        }
    }
    if !meta.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    (&f).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The patches that fix `problems` (nothing is written), reading sources inside the project.
#[must_use]
pub fn proposal_patches(problems: &[Problem], read: &dyn Fn(&str) -> Option<String>) -> Vec<Patch> {
    propose_fixes(problems, read).patches
}

fn git(root: &str, args: &[&str], io: &Io) -> Option<(bool, String)> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .env_clear()
        .envs(&io.env)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    ))
}

/// Refuses to write over uncommitted changes, or tells that there is no git to ask. Returns
/// whether git is there.
fn guard_files(root: &str, files: &[String], io: &Io) -> Result<bool, CliError> {
    match git(root, &["rev-parse", "--is-inside-work-tree"], io) {
        Some((true, out)) if js_trim(&out) == "true" => {}
        _ => return Ok(false),
    }
    let mut dirty = Vec::new();
    for file in files {
        if let Some((true, out)) = git(root, &["status", "--porcelain", "--", file], io)
            && !js_trim(&out).is_empty()
        {
            dirty.push(file.clone());
        }
    }
    if dirty.is_empty() {
        return Ok(true);
    }
    Err(CliError::Usage(format!(
        "{} {} uncommitted changes. Commit or stash them so `git checkout` can undo this, or use --force.",
        dirty.join(", "),
        if dirty.len() == 1 { "has" } else { "have" }
    )))
}

/// Writes the edits of each file; every edit of a file fits or the file is left alone.
fn write_edits(root: &str, edits: &[Edit], keep_copy: bool) -> Result<(), CliError> {
    let mut order: Vec<&str> = Vec::new();
    let mut by_file: BTreeMap<&str, Vec<Edit>> = BTreeMap::new();
    for e in edits {
        if !by_file.contains_key(e.file.as_str()) {
            order.push(&e.file);
        }
        by_file.entry(&e.file).or_default().push(e.clone());
    }
    struct Plan {
        abs: String,
        text: String,
        was: String,
        file: String,
    }
    let mut plan = Vec::new();
    for file in order {
        let list = &by_file[file];
        let was = read_source(root, file);
        let text = was.as_deref().and_then(|w| apply_edits(w, list));
        let (Some(was), Some(text)) = (was, text) else {
            return Err(CliError::Usage(format!(
                "{file} changed since the build log was written; build again."
            )));
        };
        if keep_copy
            && std::path::Path::new(&inside_root(root, &format!("{file}.orig"), "File")?).exists()
        {
            return Err(CliError::Usage(format!(
                "{file}.orig exists; move it away or put the project under git."
            )));
        }
        plan.push(Plan {
            abs: inside_root(root, file, "File")?,
            text,
            was,
            file: file.to_string(),
        });
    }
    let io_err = |e: std::io::Error| CliError::Internal(e.to_string());
    for p in plan {
        if keep_copy {
            std::fs::write(
                inside_root(root, &format!("{}.orig", p.file), "File")?,
                &p.was,
            )
            .map_err(io_err)?;
        }
        std::fs::write(&p.abs, &p.text).map_err(io_err)?;
    }
    Ok(())
}

fn human(patches: &[Patch], skipped: &[Skipped], applied: bool, remaining: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    for p in patches {
        out.push(format!("{}: {}:{}\n{}", p.rule, p.file, p.line, p.diff));
    }
    if patches.is_empty() {
        out.push("Nothing to fix by machine.\n".into());
    } else if applied {
        let files: std::collections::BTreeSet<&str> =
            patches.iter().map(|p| p.file.as_str()).collect();
        out.push(format!(
            "Changed {} file(s). Build again, then run `overfull check`.\n",
            files.len()
        ));
    } else {
        out.push(format!(
            "{} change(s) proposed. Nothing was written; run with --apply to write them.\n",
            patches.len()
        ));
    }
    for s in skipped {
        out.push(format!(
            "Not fixed: {} × {}: {}\n",
            s.count, s.rule, s.reason
        ));
    }
    if remaining > 0 {
        out.push(format!(
            "{remaining} error(s) have no mechanical fix. `overfull check` lists them.\n"
        ));
    }
    out.join("\n")
}

pub fn fix_command(
    args: &[String],
    io: &Io,
    backend: Option<&dyn Backend>,
) -> Result<i32, CliError> {
    let p = parse(
        args,
        &[
            Opt::flag("apply"),
            Opt::flag("force"),
            Opt::string("rule").multiple(),
            Opt::flag("json"),
            Opt::flag("html"),
            Opt::string("main"),
            Opt::string("log"),
            Opt::string("config"),
        ],
        "fix",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("fix").unwrap_or_default());
        return Ok(0);
    }
    if let Some(first) = p.positionals.first() {
        return Err(CliError::Usage(format!(
            "fix takes no files (got \"{first}\"). Use --main to pick one."
        )));
    }
    if p.flag("force") && !p.flag("apply") {
        return Err(CliError::Usage("--force goes with --apply".into()));
    }
    let only: Vec<String> = match p.values.get("rule") {
        Some(crate::args::Value::List(l)) => l.clone(),
        Some(crate::args::Value::Str(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
    .iter()
    .flat_map(|v| {
        v.split(',')
            .map(|x| js_trim(x).to_string())
            .collect::<Vec<_>>()
    })
    .filter(|v| !v.is_empty())
    .collect();
    let Some(backend) = backend else {
        io.err(&format!("overfull fix: {UNAVAILABLE}\n"));
        return Ok(EXIT_INTERNAL);
    };
    let location = locate_project(&io.cwd, p.str("config"));
    let root = location.root.clone();
    note_project(io, &location);
    let rebase = |v: Option<&str>| v.map(|v| location.rebase(v));
    let run = backend.build_check(
        io,
        &BuildCheck {
            root: root.clone(),
            config: p.str("config").map(str::to_string),
            main: rebase(p.str("main")),
            log: rebase(p.str("log")),
        },
    )?;
    let problems: Vec<Problem> = run
        .problems
        .iter()
        .filter(|q| only.is_empty() || only.contains(&q.rule))
        .cloned()
        .collect();
    let proposal = propose_fixes(&problems, &|f| read_source(&root, f));
    let remaining = problems
        .iter()
        .enumerate()
        .filter(|(i, q)| q.severity == Severity::Error && !proposal.fixed.contains(i))
        .count();
    let mut applied = false;
    if p.flag("apply") && !proposal.patches.is_empty() {
        let mut files: Vec<String> = Vec::new();
        for pt in &proposal.patches {
            if !files.contains(&pt.file) {
                files.push(pt.file.clone());
            }
        }
        let git_there = if p.flag("force") {
            false
        } else {
            guard_files(&root, &files, io)?
        };
        let copies = !p.flag("force") && !git_there;
        let edits: Vec<Edit> = proposal
            .patches
            .iter()
            .flat_map(|q| q.edits.clone())
            .collect();
        write_edits(&root, &edits, copies)?;
        applied = true;
    }
    if p.flag("json") && p.flag("html") {
        return Err(CliError::Usage(
            "Choose one output format, not --json and --html".into(),
        ));
    }
    if p.flag("html") {
        io.out(&(run.html)(&proposal.patches));
    } else if p.flag("json") {
        let mut m = Map::new();
        m.insert(
            "patches".into(),
            Value::Array(
                proposal
                    .patches
                    .iter()
                    .map(|q| json!({"rule": q.rule, "file": q.file, "line": q.line, "diff": q.diff, "applied": applied}))
                    .collect(),
            ),
        );
        m.insert(
            "skipped".into(),
            serde_json::to_value(&proposal.skipped).expect("serializable"),
        );
        m.insert("applied".into(), applied.into());
        m.insert("remaining".into(), remaining.into());
        io.out(&json_out(m));
    } else {
        io.out(&human(
            &proposal.patches,
            &proposal.skipped,
            applied,
            remaining,
        ));
    }
    Ok(i32::from(
        !(remaining == 0 && (!proposal.patches.is_empty() || problems.is_empty())),
    ))
}
