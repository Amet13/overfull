//! `commands/pack.ts` and `commands/pack-verify.ts`: the source archive for an arXiv or
//! camera-ready upload, and the clean rebuild that checks it.

use crate::args::{Opt, parse};
use crate::commands::backend::note_project;
use crate::config::{load_config, locate_project, require_main};
use crate::data;
use crate::git_remote::git_user_names;
use crate::io::{CliError, Io, json_out};
use crate::jspath::{dirname, join, relative};
use crate::safety::{inside_root, inside_root_for_write, safe_rel_path};
use crate::tools::{RunOptions, run};
use overfull_model::sha256_hex_bytes;
use overfull_pack::{
    ExcludeReason, PackCandidate, PackExclude, PackOptions, PackWarning, PackWarningInput,
    SourceFile, SourceWarningInput, flatten, pack_warnings, parse_fls, plan_pack, size_warnings,
    source_warnings, strip_comments,
};
use overfull_venue::{TexFile, author_names};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

fn internal(e: &std::io::Error) -> CliError {
    CliError::Internal(e.to_string())
}

#[derive(Debug, Clone)]
pub struct ArchiveProblem {
    pub check: String,
    pub severity: String,
    pub rule: String,
    pub message: String,
}

/// What `check --profile arxiv` found in the rebuilt archive.
#[derive(Debug, Clone)]
pub struct ArchiveCheck {
    pub profile: String,
    pub status: String,
    pub problems: Vec<ArchiveProblem>,
    /// Set when the check itself could not run.
    pub error: Option<String>,
}

impl ArchiveCheck {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("profile".into(), self.profile.clone().into());
        m.insert("status".into(), self.status.clone().into());
        m.insert(
            "problems".into(),
            Value::Array(
                self.problems
                    .iter()
                    .map(|p| {
                        json!({
                            "check": p.check,
                            "severity": p.severity,
                            "rule": p.rule,
                            "message": p.message,
                        })
                    })
                    .collect(),
            ),
        );
        if let Some(e) = &self.error {
            m.insert("error".into(), e.clone().into());
        }
        Value::Object(m)
    }
}

/// Runs `check --profile arxiv` on the unpacked archive (the `check` command is not in this
/// crate yet; the binary passes one when it is).
pub trait ArchiveChecker {
    fn check(&self, dir: &str, main: &str, io: &Io) -> ArchiveCheck;
}

#[derive(Debug, Clone)]
pub struct VerifyResult {
    pub ok: bool,
    /// The command arXiv-style compilation ran, e.g. `pdflatex main.tex`.
    pub command: String,
    pub passes: u32,
    /// Last lines of the engine output when it failed (or could not start).
    pub tail: Option<String>,
    pub check: Option<ArchiveCheck>,
}

impl VerifyResult {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("ok".into(), self.ok.into());
        m.insert("command".into(), self.command.clone().into());
        m.insert("passes".into(), self.passes.into());
        if let Some(t) = &self.tail {
            m.insert("tail".into(), t.clone().into());
        }
        if let Some(c) = &self.check {
            m.insert("check".into(), c.to_json());
        }
        Value::Object(m)
    }
}

/// Passes always run, and the most run while the log still asks for another (arXiv reruns
/// until the references settle).
const MIN_PASSES: u32 = 2;
const MAX_PASSES: u32 = 5;

static TAIL_BANG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^!|:[0-9]+: ").expect("static pattern"));

/// The last 800 UTF-16 units of `s`.
fn slice_last(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    String::from_utf16_lossy(&units[units.len().saturating_sub(n)..])
}

fn tail_of(text: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .map(|l| l.trim_end_matches(crate::text::is_js_space).to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let from = lines
        .iter()
        .position(|l| TAIL_BANG.is_match(l))
        .unwrap_or_else(|| lines.len().saturating_sub(8));
    lines[from..lines.len().min(from + 8)].join("\n")
}

static TEMP_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A new empty folder `<tmp>/<prefix>XXXXXX`.
fn make_temp_dir(prefix: &str, io: &Io) -> Result<String, CliError> {
    let base = io
        .env
        .get("TMPDIR")
        .filter(|t| !t.is_empty())
        .cloned()
        .unwrap_or_else(|| "/tmp".into());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    for _ in 0..100 {
        let n = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = format!(
            "{}/{prefix}{:06x}",
            base.trim_end_matches('/'),
            (u64::from(nanos) ^ (u64::from(std::process::id()) << 8) ^ u64::from(n) << 16)
                & 0xff_ffff
        );
        if fs::create_dir(&dir).is_ok() {
            return Ok(dir);
        }
    }
    Err(CliError::Internal(
        "cannot create a temporary folder".into(),
    ))
}

/// Unpacks `archive` into a fresh temp directory and compiles `main` the way arXiv does: the
/// archive alone, `pdflatex` run until the references settle, no bibtex (the `.bbl` is in the archive), no network.
/// Never touches the project. A missing or erroring engine is a failed verification.
pub fn verify_archive(
    archive: &str,
    main: &str,
    io: &Io,
    timeout_ms: u64,
    checker: Option<&dyn ArchiveChecker>,
) -> Result<VerifyResult, CliError> {
    let command = format!("pdflatex {main}");
    let dir = make_temp_dir("overfull-verify-", io)?;
    let result = verify_in(&dir, archive, main, &command, io, timeout_ms, checker);
    let _ = fs::remove_dir_all(&dir);
    Ok(result)
}

fn verify_in(
    dir: &str,
    archive: &str,
    main: &str,
    command: &str,
    io: &Io,
    timeout_ms: u64,
    checker: Option<&dyn ArchiveChecker>,
) -> VerifyResult {
    let fail = |passes: u32, tail: String| VerifyResult {
        ok: false,
        command: command.to_string(),
        passes,
        tail: Some(tail),
        check: None,
    };
    let x = run(
        "tar",
        &[
            "-xzf".to_string(),
            archive.to_string(),
            "-C".to_string(),
            dir.to_string(),
        ],
        RunOptions {
            cwd: Some(dir),
            ..RunOptions::default()
        },
    );
    if x.code != 0 {
        let msg = x.error.unwrap_or(x.stderr);
        return fail(0, slice_last(msg.trim(), 800));
    }
    let pdf = {
        static TEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.tex$").expect("pattern"));
        TEX.replace(main, ".pdf").into_owned()
    };
    let log = Path::new(main).with_extension("log");
    let log = log.file_name().map(|n| Path::new(dir).join(n));
    let mut passes = 0;
    for pass in 1..=MAX_PASSES {
        let r = run(
            "pdflatex",
            &[
                "-interaction=nonstopmode".to_string(),
                "-halt-on-error".to_string(),
                "-file-line-error".to_string(),
                main.to_string(),
            ],
            RunOptions {
                cwd: Some(dir),
                env: Some(&io.env),
                timeout_ms: Some(timeout_ms),
                ..RunOptions::default()
            },
        );
        let last = r
            .error
            .clone()
            .unwrap_or_else(|| format!("{}\n{}", r.stdout, r.stderr));
        if r.code != 0 || r.error.is_some() {
            return fail(pass, tail_of(&last));
        }
        passes = pass;
        let again = log
            .as_ref()
            .and_then(|l| fs::read(l).ok())
            .is_some_and(|b| {
                let text = String::from_utf8_lossy(&b);
                overfull_log::parse_log(&text, None).rerun_needed.latex
            });
        if pass >= MIN_PASSES && !again {
            break;
        }
    }
    if !Path::new(&join(dir, &pdf)).exists() {
        return fail(passes, format!("{pdf} was not produced"));
    }
    let check = checker.map(|c| c.check(dir, main, io));
    VerifyResult {
        ok: true,
        command: command.to_string(),
        passes,
        tail: None,
        check,
    }
}

/// The check on a rebuilt archive when the binary has no `check` command to run.
fn unavailable_check() -> ArchiveCheck {
    ArchiveCheck {
        profile: "arxiv".into(),
        status: "skipped".into(),
        problems: Vec::new(),
        error: Some(
            "not available in the Rust binary yet; use the Node.js build of overfull.".into(),
        ),
    }
}

struct NoChecker;

impl ArchiveChecker for NoChecker {
    fn check(&self, _dir: &str, _main: &str, _io: &Io) -> ArchiveCheck {
        unavailable_check()
    }
}

static SOURCE_EXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\.(tex|sty|cls)$").expect("static pattern"));

/// Upload problems, including author names in the comments the archive would publish.
fn archive_warnings(
    root: &str,
    main: &str,
    read: &[String],
    files: &[PackCandidate],
    include: &[(String, Option<String>)],
    strip: bool,
) -> Result<Vec<PackWarning>, CliError> {
    let mut sources: Vec<SourceFile> = Vec::new();
    if !strip {
        for (path, from) in include {
            if !SOURCE_EXT.is_match(path) {
                continue;
            }
            let abs = join(root, from.as_deref().unwrap_or(path));
            let bytes = fs::read(&abs).map_err(|e| internal(&e))?;
            sources.push(SourceFile {
                path: path.clone(),
                content: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
    }
    let names = if sources.is_empty() {
        Vec::new()
    } else {
        let tex: Vec<TexFile> = sources
            .iter()
            .map(|s| TexFile {
                path: s.path.clone(),
                content: s.content.clone(),
            })
            .collect();
        let mut n = author_names(&tex);
        n.extend(git_user_names(root));
        n
    };
    let main_bytes = fs::read(join(root, main)).map_err(|e| internal(&e))?;
    Ok(pack_warnings(&PackWarningInput {
        main: main.to_string(),
        main_text: String::from_utf8_lossy(&main_bytes).into_owned(),
        read: read.to_vec(),
        files: files.to_vec(),
        names: Some(names),
        sources: Some(sources),
    }))
}

const PRUNE: [&str; 6] = [
    ".git",
    ".hg",
    ".svn",
    ".overfull",
    "node_modules",
    "__MACOSX",
];

fn walk(root: &str, dir: &str, out: &mut Vec<PackCandidate>) {
    let abs = if dir.is_empty() {
        root.to_string()
    } else {
        join(root, dir)
    };
    let Ok(rd) = fs::read_dir(&abs) else { return };
    let mut entries: Vec<(String, fs::FileType)> = rd
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.file_type().ok()?)))
        .collect();
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    for (name, kind) in entries {
        let rel = if dir.is_empty() {
            name.clone()
        } else {
            format!("{dir}/{name}")
        };
        if PRUNE.contains(&name.as_str()) {
            continue;
        }
        if kind.is_dir() {
            walk(root, &rel, out);
        } else if kind.is_file() {
            let size = fs::symlink_metadata(join(root, &rel)).map_or(0, |m| m.len());
            out.push(PackCandidate {
                path: rel,
                size: size as f64,
            });
        }
    }
}

fn exclude_json(e: &PackExclude) -> Value {
    serde_json::to_value(e).expect("serializable")
}

/// A size option in megabytes, as bytes.
fn megabytes(p: &crate::args::Parsed, name: &str) -> Result<Option<f64>, CliError> {
    let Some(text) = p.str(name) else {
        return Ok(None);
    };
    match text.trim().parse::<f64>() {
        Ok(mb) if mb > 0.0 => Ok(Some(mb * 1_048_576.0)),
        _ => Err(CliError::Usage(format!(
            "--{name} takes a number above 0, got \"{text}\""
        ))),
    }
}

/// `overfull pack`.
pub fn pack_command(
    args: &[String],
    io: &Io,
    checker: Option<&dyn ArchiveChecker>,
) -> Result<i32, CliError> {
    let p = parse(
        args,
        &[
            Opt::string("out"),
            Opt::flag("strip-comments"),
            Opt::flag("flatten"),
            Opt::flag("manifest"),
            Opt::flag("list"),
            Opt::flag("verify"),
            Opt::string("main"),
            Opt::string("max-file-mb"),
            Opt::string("max-total-mb"),
            Opt::flag("json"),
            Opt::string("config"),
        ],
        "pack",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("pack").unwrap_or_default());
        return Ok(0);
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
    let root = config.root.clone();
    if !Path::new(&join(&root, &main)).exists() {
        return Err(CliError::Usage(format!("{main} not found. Pass --main.")));
    }

    let dirs = [config.build.aux_dir.clone(), config.build.out_dir.clone()];
    let find = |ext: &str| {
        dirs.iter()
            .map(|d| join(&join(&root, d), &format!("{}.{ext}", config.jobname)))
            .find(|f| Path::new(f).exists())
    };
    let Some(fls) = find("fls") else {
        return Err(CliError::Usage(format!(
            "No {}.fls recorder file found. Run `overfull build` first: the archive holds the files that build read.",
            config.jobname
        )));
    };
    let fls_bytes = fs::read(&fls).map_err(|e| internal(&e))?;
    let inputs = parse_fls(&String::from_utf8_lossy(&fls_bytes));
    let bbl_abs = find("bbl");
    let bbl = bbl_abs
        .as_ref()
        .map(|b| relative(&root, b).replace('\\', "/"));
    let mut files = Vec::new();
    walk(&root, "", &mut files);
    if let (Some(bbl), Some(abs)) = (&bbl, &bbl_abs)
        && !files.iter().any(|f| &f.path == bbl)
    {
        files.push(PackCandidate {
            path: bbl.clone(),
            size: fs::symlink_metadata(abs).map_err(|e| internal(&e))?.len() as f64,
        });
    }
    let mut plan = plan_pack(&PackOptions {
        main: main.clone(),
        read: inputs.files.clone(),
        files: files.clone(),
        bbl: bbl.clone(),
        max_file_bytes: megabytes(&p, "max-file-mb")?,
    });
    for path in &inputs.outside {
        plan.exclude.push(PackExclude {
            path: path.clone(),
            reason: ExcludeReason::OutsideProject,
            detail: Some("arXiv has no ../; move it into the project".into()),
        });
    }
    let strip = p.flag("strip-comments");
    let include: Vec<(String, Option<String>)> = plan
        .include
        .iter()
        .map(|f| (f.path.clone(), f.from.clone()))
        .collect();
    let mut warnings = archive_warnings(&root, &main, &inputs.files, &files, &include, strip)?;
    warnings.extend(extra_warnings(&root, &main, &files, &plan, bbl.is_some())?);
    let max_total = megabytes(&p, "max-total-mb")?.unwrap_or(50.0 * 1_048_576.0);
    warnings.extend(size_warnings(&plan, max_total));
    let mut overrides = HashMap::new();
    let mut flattened = Vec::new();
    if p.flag("flatten") {
        let main_text =
            String::from_utf8_lossy(&fs::read(join(&root, &main)).map_err(|e| internal(&e))?)
                .into_owned();
        let read = |name: &str| {
            fs::read(join(&root, name))
                .ok()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        };
        let result = flatten(&main_text, &read);
        for name in &result.missing {
            warnings.push(PackWarning {
                rule: overfull_pack::PackWarningRule::FlattenMissing,
                path: name.clone(),
                message: format!(
                    "--flatten could not find {name}; its \\input or \\include stays as it is."
                ),
            });
        }
        plan.include
            .retain(|f| f.path == main || !result.inlined.contains(&f.path));
        overrides.insert(main.clone(), result.text);
        flattened = result.inlined;
    }

    let out_arg = p.str("out").filter(|o| !o.is_empty()).map_or_else(
        || "overfull-pack.tar.gz".to_string(),
        |o| location.rebase(o),
    );
    let archive = if p.flag("list") {
        None
    } else {
        Some(inside_root_for_write(&root, &out_arg, "Archive")?)
    };
    let mut stripped = 0u32;
    let mut manifest = None;
    if let Some(archive) = &archive {
        let stage = make_temp_dir("overfull-pack-", io)?;
        let built = build_archive(
            &root,
            &stage,
            archive,
            &plan.include,
            &overrides,
            strip,
            &mut stripped,
        );
        let _ = fs::remove_dir_all(&stage);
        let entries = built?;
        if p.flag("manifest") {
            let path = format!("{archive}.manifest.json");
            let list: Vec<Value> = entries
                .iter()
                .map(|(path, size, sha)| json!({"path": path, "size": size, "sha256": sha}))
                .collect();
            let text = serde_json::to_string_pretty(
                &json!({"archive": dirname_less(archive), "files": list}),
            )
            .expect("serializable");
            fs::write(&path, format!("{text}\n")).map_err(|e| internal(&e))?;
            manifest = Some(path);
        }
    }
    if p.flag("verify") && archive.is_none() {
        return Err(CliError::Usage(
            "--verify needs an archive: drop --list.".into(),
        ));
    }
    let verify = match (&archive, p.flag("verify")) {
        (Some(archive), true) => Some(verify_archive(
            archive,
            &main,
            io,
            300_000,
            Some(checker.unwrap_or(&NoChecker)),
        )?),
        _ => None,
    };
    let shown = archive.as_ref().map(|a| {
        let rel = relative(&io.cwd, a);
        if rel.is_empty() { out_arg.clone() } else { rel }
    });
    let exit_bad = verify
        .as_ref()
        .is_some_and(|v| !v.ok || v.check.as_ref().is_some_and(|c| c.status == "fail"));
    if p.flag("json") {
        let mut m = Map::new();
        m.insert(
            "archive".into(),
            shown.clone().map_or(Value::Null, Value::String),
        );
        m.insert(
            "files".into(),
            Value::Array(plan.include.iter().map(|f| f.path.clone().into()).collect()),
        );
        m.insert(
            "excluded".into(),
            Value::Array(
                plan.exclude
                    .iter()
                    .filter(|e| e.reason != ExcludeReason::BuildProduct)
                    .map(exclude_json)
                    .collect(),
            ),
        );
        m.insert("strippedComments".into(), stripped.into());
        if p.flag("flatten") {
            m.insert("flattened".into(), json!(flattened));
        }
        if let Some(manifest) = &manifest {
            m.insert("manifest".into(), relative(&io.cwd, manifest).into());
        }
        m.insert(
            "warnings".into(),
            serde_json::to_value(&warnings).expect("serializable"),
        );
        m.insert(
            "verify".into(),
            verify.as_ref().map_or(Value::Null, VerifyResult::to_json),
        );
        io.out(&json_out(m));
        return Ok(i32::from(exit_bad));
    }
    let mut lines: Vec<String> = plan
        .include
        .iter()
        .map(|f| format!("  + {}", f.path))
        .collect();
    for e in plan.exclude.iter().filter(|e| {
        e.reason != ExcludeReason::BuildProduct && e.reason != ExcludeReason::VersionControl
    }) {
        let reason = exclude_json(e)["reason"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        lines.push(format!(
            "  - {}  ({reason}{})",
            e.path,
            e.detail
                .as_ref()
                .filter(|d| !d.is_empty())
                .map(|d| format!(": {d}"))
                .unwrap_or_default()
        ));
    }
    for w in &warnings {
        let rule = serde_json::to_value(w.rule).expect("serializable");
        lines.push(format!(
            "  ! {}: {}",
            rule.as_str().unwrap_or_default(),
            w.message
        ));
    }
    io.err(&format!("{}\n", lines.join("\n")));
    if let Some(shown) = &shown {
        io.out(&format!("{shown}\n"));
    }
    if let Some(manifest) = &manifest {
        io.err(&format!("Manifest: {}\n", relative(&io.cwd, manifest)));
    }
    if let Some(v) = &verify {
        io.err(&if v.ok {
            format!(
                "Verified: {} built from the archive alone ({} passes).\n",
                v.command, v.passes
            )
        } else {
            format!(
                "Verification failed ({}, pass {}):\n{}\n",
                v.command,
                v.passes,
                v.tail.as_deref().unwrap_or("")
            )
        });
        if !v.ok {
            return Ok(1);
        }
        if let Some(c) = &v.check {
            if let Some(e) = &c.error {
                io.err(&format!(
                    "check --profile {} could not run on the archive: {e}\n",
                    c.profile
                ));
            } else {
                io.err(&format!(
                    "check --profile {} on the archive: {}\n",
                    c.profile, c.status
                ));
                for pr in &c.problems {
                    io.err(&format!(
                        "  {}  {}  {}\n",
                        pr.severity,
                        pr.rule,
                        pr.message.split('\n').next().unwrap_or("")
                    ));
                }
            }
            if c.status == "fail" {
                return Ok(1);
            }
        }
    }
    Ok(0)
}

/// Copies the planned files to `stage` (comments stripped on request) and tars them to `archive`.
fn build_archive(
    root: &str,
    stage: &str,
    archive: &str,
    include: &[overfull_pack::PackInclude],
    overrides: &HashMap<String, String>,
    strip: bool,
    stripped: &mut u32,
) -> Result<Vec<(String, u64, String)>, CliError> {
    let mut entries = Vec::new();
    for f in include {
        let src = join(root, f.from.as_deref().unwrap_or(&f.path));
        let dst = join(stage, &f.path);
        fs::create_dir_all(dirname(&dst)).map_err(|e| internal(&e))?;
        if let Some(text) = overrides.get(&f.path) {
            let next = if strip {
                strip_comments(text)
            } else {
                text.clone()
            };
            if next != *text {
                *stripped += 1;
            }
            fs::write(&dst, next).map_err(|e| internal(&e))?;
        } else if strip && SOURCE_EXT.is_match(&f.path) {
            let bytes = fs::read(&src).map_err(|e| internal(&e))?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let next = strip_comments(&text);
            if next != text {
                *stripped += 1;
            }
            fs::write(&dst, next).map_err(|e| internal(&e))?;
        } else {
            fs::copy(&src, &dst).map_err(|e| internal(&e))?;
        }
        let bytes = fs::read(&dst).map_err(|e| internal(&e))?;
        entries.push((f.path.clone(), bytes.len() as u64, sha256_hex_bytes(&bytes)));
    }
    fs::create_dir_all(dirname(archive)).map_err(|e| internal(&e))?;
    match fs::remove_file(archive) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(internal(&e)),
    }
    let env: HashMap<String, String> = std::env::vars().collect();
    let r = run(
        "tar",
        &[
            "-czf".to_string(),
            archive.to_string(),
            "-C".to_string(),
            stage.to_string(),
            ".".to_string(),
        ],
        RunOptions {
            cwd: Some(stage),
            env: Some(&env),
            ..RunOptions::default()
        },
    );
    if r.code != 0 {
        return Err(CliError::Internal(format!(
            "tar failed: {}",
            r.error.unwrap_or(r.stderr).trim()
        )));
    }
    Ok(entries)
}

/// The file name of an archive path, for the manifest.
fn dirname_less(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// `unused-file`, `missing-bbl` and `absolute-path` of the sources that go into the archive.
fn extra_warnings(
    root: &str,
    main: &str,
    files: &[PackCandidate],
    plan: &overfull_pack::PackPlan,
    has_bbl: bool,
) -> Result<Vec<PackWarning>, CliError> {
    let mut sources = Vec::new();
    for f in &plan.include {
        if SOURCE_EXT.is_match(&f.path) {
            let bytes = fs::read(join(root, f.from.as_deref().unwrap_or(&f.path)))
                .map_err(|e| internal(&e))?;
            sources.push(SourceFile {
                path: f.path.clone(),
                content: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
    }
    let products: Vec<&str> = plan
        .exclude
        .iter()
        .filter(|e| e.reason == ExcludeReason::BuildProduct)
        .map(|e| e.path.as_str())
        .collect();
    let paths: Vec<String> = files
        .iter()
        .map(|f| f.path.clone())
        .filter(|p| !products.contains(&p.as_str()))
        .collect();
    Ok(source_warnings(&SourceWarningInput {
        main,
        files: &paths,
        sources: &sources,
        has_bbl,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project that was built: main.tex pulls in a.tex, b.tex and a figure; the build left a
    /// `.bbl`. `orphan.tex` and `notes.tex` are not read by anything.
    fn project() -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "overfull-pack-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sections")).unwrap();
        let w = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
        w(
            "main.tex",
            "\\documentclass{article}\n\\begin{document}\n\\input{a}\n\\include{sections/b}\n\\includegraphics{/home/me/fig.pdf}\n\\bibliography{refs}\n\\end{document}\n",
        );
        w("a.tex", "From a.\n");
        w("sections/b.tex", "From b. % a comment\n");
        w("orphan.tex", "Never read.\n");
        w("refs.bib", "@book{k, title={T}}\n");
        w(
            "main.bbl",
            "\\begin{thebibliography}{1}\\end{thebibliography}\n",
        );
        w(
            "main.fls",
            "PWD /x\nINPUT main.tex\nINPUT a.tex\nINPUT sections/b.tex\nINPUT main.bbl\n",
        );
        dir
    }

    fn run_pack(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
        let (mut io, out, err) = Io::capture(&[]);
        io.cwd = dir.to_string_lossy().into_owned();
        let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
        let code = pack_command(&args, &io, None).unwrap();
        let (o, e) = (out.borrow().clone(), err.borrow().clone());
        (code, o, e)
    }

    fn listing(archive: &std::path::Path) -> Vec<String> {
        let out = std::process::Command::new("tar")
            .arg("-tzf")
            .arg(archive)
            .output()
            .unwrap();
        let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim_start_matches("./").to_string())
            .filter(|l| !l.is_empty() && !l.ends_with('/'))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn main_flag_names_the_build_files_to_read() {
        let dir = project();
        fs::write(dir.join("main.tex"), "\\section{A part}\n").unwrap();
        fs::write(dir.join("paper.tex"), "\\documentclass{article}\n").unwrap();
        fs::write(dir.join("paper.fls"), "INPUT paper.tex\n").unwrap();
        fs::remove_file(dir.join("main.fls")).unwrap();
        let (code, _, err) = run_pack(&dir, &["--list", "--main", "paper.tex"]);
        assert_eq!(code, 0, "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn warns_about_unused_files_and_absolute_paths() {
        let dir = project();
        let (code, _, err) = run_pack(&dir, &["--list", "--main", "main.tex"]);
        assert_eq!(code, 0, "{err}");
        assert!(
            err.contains("! unused-file: orphan.tex is not read"),
            "{err}"
        );
        assert!(
            err.contains("! absolute-path: Line 5: /home/me/fig.pdf"),
            "{err}"
        );
        assert!(!err.contains("missing-bbl"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_a_bibliography_without_a_bbl() {
        let dir = project();
        fs::remove_file(dir.join("main.bbl")).unwrap();
        let (_, _, err) = run_pack(&dir, &["--list", "--main", "main.tex"]);
        assert!(err.contains("! missing-bbl:"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn flatten_writes_one_main_file_and_a_manifest() {
        let dir = project();
        let (code, out, err) = run_pack(
            &dir,
            &[
                "--main",
                "main.tex",
                "--flatten",
                "--manifest",
                "--strip-comments",
                "--json",
            ],
        );
        assert_eq!(code, 0, "{err}");
        let report: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(report["flattened"], json!(["a.tex", "sections/b.tex"]));
        let archive = dir.join("overfull-pack.tar.gz");
        assert_eq!(listing(&archive), ["main.bbl", "main.tex"]);
        let unpacked = dir.join("unpacked");
        fs::create_dir_all(&unpacked).unwrap();
        let status = std::process::Command::new("tar")
            .args(["-xzf"])
            .arg(&archive)
            .arg("-C")
            .arg(&unpacked)
            .status()
            .unwrap();
        assert!(status.success());
        let main = fs::read_to_string(unpacked.join("main.tex")).unwrap();
        assert!(main.contains("From a.\n\\clearpage\nFrom b."), "{main}");
        assert!(!main.contains("\\input{a}"), "{main}");
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(dir.join("overfull-pack.tar.gz.manifest.json")).unwrap(),
        )
        .unwrap();
        let files = manifest["files"].as_array().unwrap();
        assert_eq!(files.len(), 2);
        let entry = files.iter().find(|f| f["path"] == "main.tex").unwrap();
        let bytes = fs::read(unpacked.join("main.tex")).unwrap();
        assert_eq!(entry["sha256"], sha256_hex_bytes(&bytes));
        assert_eq!(entry["size"], bytes.len());
        let _ = fs::remove_dir_all(&dir);
    }
}
