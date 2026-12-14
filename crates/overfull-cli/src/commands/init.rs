//! `commands/init.ts`: `overfull init` (a new project from a template) and `overfull init --here`
//! / `overfull adopt` (add Overfull to the LaTeX project in the current folder).

use crate::adopt::{
    AdoptResult, ApplyOpts, DetectOptions, Parts, apply_plan, detect_project, plan_adopt,
};
use crate::args::{Opt, Parsed, parse};
use crate::closest::edit_distance;
use crate::data;
use crate::guard::settings::{GitHookResult, GitHookStatus, install_git_hook};
use crate::io::{CliError, Io, json_out};
use crate::jspath::{is_absolute, join, relative, resolve};
use crate::safety::{inside_root_for_write, is_dangling_symlink};
use crate::templates::{TEMPLATE_NAMES, has_template, removed_template, write_template};
use crate::tools::{RunOptions, WhichOptions, run, which};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::io::BufRead;
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

fn git_run(args: &[&str], cwd: &str, io: &Io) -> crate::tools::RunResult {
    run(
        "git",
        &args.iter().map(|a| (*a).to_string()).collect::<Vec<_>>(),
        RunOptions {
            cwd: Some(cwd),
            env: Some(&io.env),
            timeout_ms: Some(20000),
            ..RunOptions::default()
        },
    )
}

/// `git init -b main` in a new project that is not already inside a repository, plus an initial
/// commit when user.name and user.email are configured. A line for the user, or `None` when
/// nothing was done.
fn init_git(target: &str, template: &str, io: &Io) -> Option<String> {
    which("git", &io.env, WhichOptions::default())?;
    if git_run(&["rev-parse", "--is-inside-work-tree"], target, io).code == 0 {
        return None;
    }
    if git_run(&["init", "-q", "-b", "main"], target, io).code != 0 {
        return None;
    }
    let name = git_run(&["config", "user.name"], target, io);
    let email = git_run(&["config", "user.email"], target, io);
    let commit_cmd =
        format!("git add -A && git commit -m \"Start from the overfull {template} template\"");
    let blank = |r: &crate::tools::RunResult| r.code != 0 || r.stdout.trim().is_empty();
    if blank(&name) || blank(&email) {
        return Some(format!(
            "Initialized a git repository (branch main). Set user.name/user.email, then commit:\n    {commit_cmd}"
        ));
    }
    let add = git_run(&["add", "-A"], target, io);
    let commit = if add.code == 0 {
        git_run(
            &[
                "commit",
                "-q",
                "-m",
                &format!("Start from the overfull {template} template"),
            ],
            target,
            io,
        )
    } else {
        add
    };
    Some(if commit.code == 0 {
        "Initialized a git repository (branch main) with an initial commit.".to_string()
    } else {
        format!("Initialized a git repository (branch main). Commit with:\n    {commit_cmd}")
    })
}

static MAILTO_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^([ \t]*)#[ \t]*mailto:[^\n\r\x{2028}\x{2029}]*").expect("static pattern")
});
static PLAIN_EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+$").expect("static pattern")
});

const MAILTO_HINT: &str = "Tip: set references.mailto in overfull.yml to your e-mail: CrossRef then answers from its faster \"polite pool\" (see the References guide).";

/// `config` with its commented-out `mailto` line set to `email`, or `None` when it has none.
#[must_use]
pub fn with_mailto(config: &str, email: &str) -> Option<String> {
    let c = MAILTO_LINE.captures(config)?;
    let whole = c.get(0)?;
    Some(format!(
        "{}{}mailto: {email}{}",
        &config[..whole.start()],
        &c[1],
        &config[whole.end()..]
    ))
}

fn can_ask(io: &Io) -> bool {
    io.is_tty && io.stdin_is_tty
}

/// `git config user.email` when git is installed and it is a plain address.
fn git_email(cwd: &str, io: &Io) -> Option<String> {
    which("git", &io.env, WhichOptions::default())?;
    let res = run(
        "git",
        &["config".to_string(), "user.email".to_string()],
        RunOptions {
            cwd: Some(cwd),
            env: Some(&io.env),
            timeout_ms: Some(5000),
            ..RunOptions::default()
        },
    );
    let email = if res.code == 0 {
        res.stdout.trim().to_string()
    } else {
        String::new()
    };
    PLAIN_EMAIL.is_match(&email).then_some(email)
}

static STDIN_ENDED: AtomicBool = AtomicBool::new(false);

/// Asks a yes/no question; the default is no. When the input ends before an answer, the answer
/// is no and the command goes on.
fn ask_yes_no(question: &str, io: &Io) -> bool {
    if STDIN_ENDED.load(Ordering::Relaxed) {
        return false;
    }
    io.out(&format!("{question} [y/N] "));
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(n) if n > 0 => {
            let a = line.trim().to_lowercase();
            a == "y" || a == "yes"
        }
        _ => {
            STDIN_ENDED.store(true, Ordering::Relaxed);
            io.out("no\n");
            false
        }
    }
}

/// Offers to set `references.mailto` in the overfull.yml just written, from `git config
/// user.email`. Asks only on a terminal; anywhere else nothing is written and a one-line hint is
/// returned. `None` when the file has no commented-out mailto line.
pub fn offer_mailto(config_path: &str, io: &Io) -> Result<Option<String>, CliError> {
    let Ok(bytes) = std::fs::read(config_path) else {
        return Ok(None);
    };
    let config = String::from_utf8_lossy(&bytes).into_owned();
    if !MAILTO_LINE.is_match(&config) {
        return Ok(None);
    }
    if !can_ask(io) {
        return Ok(Some(MAILTO_HINT.into()));
    }
    let dir = crate::jspath::dirname(config_path);
    let Some(email) = git_email(&dir, io) else {
        return Ok(Some(MAILTO_HINT.into()));
    };
    if !ask_yes_no(
        &format!(
            "Set references.mailto to {email} (your git user.email)? CrossRef and OpenAlex receive it with each lookup and answer faster."
        ),
        io,
    ) {
        return Ok(Some(MAILTO_HINT.into()));
    }
    let text = with_mailto(&config, &email).unwrap_or(config);
    std::fs::write(config_path, text).map_err(|e| CliError::Internal(e.to_string()))?;
    Ok(Some(format!(
        "Set references.mailto: {email} in overfull.yml."
    )))
}

/// The template name within edit distance 2 of `word` (a typo such as `papr`), if any.
fn close_template(word: &str) -> Option<&'static str> {
    let lower = word.to_lowercase();
    TEMPLATE_NAMES
        .iter()
        .map(|t| (*t, edit_distance(&lower, t)))
        .min_by_key(|&(_, d)| d)
        .filter(|&(_, d)| d <= 2)
        .map(|(t, _)| t)
}

fn options() -> Vec<Opt> {
    vec![
        Opt::flag("force"),
        Opt::flag("no-git"),
        Opt::flag("json"),
        Opt::flag("here"),
        Opt::string("main"),
        Opt::flag("agents"),
        Opt::flag("ci"),
        Opt::flag("make"),
        Opt::flag("hooks"),
        Opt::flag("vscode"),
        Opt::flag("all"),
        Opt::flag("dry-run"),
        Opt::flag("yes").short('y'),
    ]
}

/// `overfull init`.
pub fn init_command(args: &[String], io_in: &Io) -> Result<i32, CliError> {
    let p = parse(args, &options(), "init")?;
    // --yes, or no person to answer: no questions, the default answers.
    let yes_io;
    let io: &Io = if p.flag("yes") {
        yes_io = Io {
            cwd: io_in.cwd.clone(),
            env: io_in.env.clone(),
            stdout: io_in.stdout.clone(),
            stderr: io_in.stderr.clone(),
            is_tty: io_in.is_tty,
            stdin_is_tty: false,
            stderr_is_tty: io_in.stderr_is_tty,
        };
        &yes_io
    } else {
        io_in
    };
    if p.flag("help") {
        io.out(data::cli().help("init").unwrap_or_default());
        return Ok(0);
    }
    if p.flag("here") {
        return adopt_here(&p, io);
    }
    for flag in [
        "main", "agents", "ci", "make", "hooks", "vscode", "all", "dry-run",
    ] {
        if p.values.contains_key(flag) {
            return Err(CliError::Usage(format!(
                "--{flag} works only with --here (adding Overfull to the current folder)."
            )));
        }
    }
    if p.positionals.len() > 2 {
        return Err(CliError::Usage(format!(
            "Too many arguments: {}. Use `overfull init [thesis|paper] [dir]`.",
            p.positionals.join(" ")
        )));
    }
    let mut name = p.positionals.first().cloned();
    let mut dir = p.positionals.get(1).cloned();
    if let Some(n) = &name
        && let Some(removed) = removed_template(n)
    {
        return Err(CliError::Usage(format!(
            "The {n} template was removed in 3.3. The last version is at {removed}."
        )));
    }
    if let Some(n) = name.clone()
        && !TEMPLATE_NAMES.contains(&n.as_str())
        && dir.is_none()
    {
        // A near miss of a template name (`papr`) is a typo, not a folder name.
        if let Some(near) = close_template(&n) {
            return Err(CliError::Usage(format!(
                "Unknown template \"{n}\". Did you mean `{near}`? To create a thesis in a folder named {n}, run `overfull init thesis {n}`."
            )));
        }
        // `overfull init my-thesis` -> thesis template into my-thesis
        dir = Some(n);
        name = None;
    }
    let template = name.unwrap_or_else(|| "thesis".into());
    if !TEMPLATE_NAMES.contains(&template.as_str()) {
        let near = close_template(&template);
        return Err(CliError::Usage(format!(
            "Unknown template \"{template}\".{} Choose {}.",
            near.map(|n| format!(" Did you mean `{n}`?"))
                .unwrap_or_default(),
            TEMPLATE_NAMES.join(", ")
        )));
    }
    if !has_template(&template) {
        return Err(CliError::Usage(format!(
            "Template \"{template}\" is not bundled with this overfull install."
        )));
    }
    let target = resolve(&io.cwd, dir.as_deref().unwrap_or(&template));
    // A target under the current directory must not escape it through a symlink (an untrusted
    // checkout could hold `paper -> ~/.ssh`); a dangling symlink is refused anywhere.
    let rel = relative(&io.cwd, &target);
    if rel.is_empty() || (!rel.starts_with("..") && !is_absolute(&rel)) {
        inside_root_for_write(&io.cwd, &target, "Target directory")?;
    } else if is_dangling_symlink(&target) {
        return Err(CliError::Usage(format!(
            "Target directory \"{}\" is a dangling symlink.",
            dir.as_deref().unwrap_or("undefined")
        )));
    }
    if Path::new(&target).exists() && !p.flag("force") {
        let entries = std::fs::read_dir(&target)
            .map_err(|e| CliError::Internal(e.to_string()))?
            .count();
        if entries > 0 {
            return Err(CliError::Usage(format!(
                "{} is not empty. Choose another directory or pass --force.",
                if rel.is_empty() { "." } else { &rel }
            )));
        }
    }
    write_template(&template, &target).map_err(|e| CliError::Internal(e.to_string()))?;
    let git_note = if p.flag("no-git") {
        None
    } else {
        init_git(&target, &template, io)
    };
    let shown = if rel.is_empty() { ".".to_string() } else { rel };
    if p.flag("json") {
        let mut m = Map::new();
        m.insert("template".into(), template.into());
        m.insert("dir".into(), shown.into());
        m.insert("git".into(), git_note.map_or(Value::Null, Value::String));
        io.out(&json_out(m));
        return Ok(0);
    }
    let mailto_note = offer_mailto(&join(&target, "overfull.yml"), io)?;
    let cd = if shown == "." {
        String::new()
    } else {
        format!("  cd {shown}\n")
    };
    io.out(&format!(
        "Created a {template} project in {shown}/\n\n{}{}Next steps\n{cd}  With an AI agent: open the folder in your agent (Claude Code, Codex, Cursor, Copilot)\n    and describe what you want; AGENTS.md tells it how to build, cite and check.\n  By hand: edit metadata.tex and main.tex, then run `make build` and `make check`\n    (or `overfull build` and `overfull check`). Needs Docker or TeX Live.\n  `overfull doctor` shows which tools are available.\n",
        git_note.map(|g| format!("{g}\n\n")).unwrap_or_default(),
        mailto_note.map(|g| format!("{g}\n\n")).unwrap_or_default(),
    ));
    Ok(0)
}

fn hook_json(h: &GitHookResult) -> Value {
    let status = match h.status {
        GitHookStatus::Written => "written",
        GitHookStatus::WouldWrite => "would-write",
        GitHookStatus::Exists => "exists",
        GitHookStatus::NoGit => "no-git",
        GitHookStatus::Elsewhere => "elsewhere",
    };
    let mut m = Map::new();
    m.insert("status".into(), status.into());
    if let Some(p) = &h.path {
        m.insert("path".into(), p.clone().into());
    }
    if let Some(l) = &h.line {
        m.insert("line".into(), l.clone().into());
    }
    Value::Object(m)
}

/// `overfull init --here`: adds Overfull to the existing project in the current folder.
fn adopt_here(p: &Parsed, io: &Io) -> Result<i32, CliError> {
    if !p.positionals.is_empty() {
        return Err(CliError::Usage(
            "--here works in the current folder and takes no template or directory. Change into the project folder first.".into(),
        ));
    }
    let root = io.cwd.clone();
    let detected = detect_project(
        &root,
        &DetectOptions {
            main: p.str("main").map(str::to_string),
        },
    )?;
    let all = p.flag("all");
    let flagged = all
        || p.flag("agents")
        || p.flag("ci")
        || p.flag("make")
        || p.flag("hooks")
        || p.flag("vscode");
    let mut parts = Parts {
        agents: all || p.flag("agents"),
        ci: all || p.flag("ci"),
        make: all || p.flag("make"),
    };
    let hooks = all || p.flag("hooks");
    let vscode = p.flag("vscode");
    let asking = !flagged && can_ask(io) && !p.flag("json");
    if asking {
        io.out(&format!(
            "Found {} ({}, {}). overfull.yml will be written.\n",
            detected.main,
            detected.engine.name(),
            if detected.backend == crate::adopt::BibBackend::None {
                "no bibliography"
            } else {
                detected.backend.name()
            }
        ));
        parts.agents = ask_yes_no("Add AGENTS.md and skills for AI agents?", io);
        parts.ci = ask_yes_no(
            "Add a GitHub Actions workflow (.github/workflows/preflight.yml)?",
            io,
        );
        parts.make = ask_yes_no("Add a Makefile with build and check targets?", io);
    }
    let dry_run = p.flag("dry-run");
    let plan = plan_adopt(&detected, parts, vscode, &root)?;
    let mut result: AdoptResult = apply_plan(
        &root,
        &plan,
        &detected,
        ApplyOpts {
            force: p.flag("force"),
            dry_run,
        },
    )?;
    let git_hook = if hooks {
        Some(install_git_hook(&root, dry_run).map_err(|e| CliError::Internal(e.to_string()))?)
    } else {
        None
    };
    if let Some(h) = &git_hook
        && matches!(h.status, GitHookStatus::Written | GitHookStatus::WouldWrite)
    {
        result.written.push(crate::adopt::Written {
            path: relative(&root, h.path.as_deref().unwrap_or_default()).replace('\\', "/"),
            note: "git pre-commit hook: blocks hand-written .bib entries".into(),
        });
    }
    if p.flag("json") {
        let mut m = Map::new();
        m.insert(
            "detected".into(),
            serde_json::to_value(&detected).expect("serializable"),
        );
        m.insert("written".into(), json!(result.written));
        m.insert("skipped".into(), json!(result.skipped));
        m.insert("dryRun".into(), dry_run.into());
        if let Some(l) = &result.makefile_lines {
            m.insert("makefileLines".into(), l.clone().into());
        }
        if let Some(h) = &git_hook {
            m.insert("gitHook".into(), hook_json(h));
        }
        io.out(&json_out(m));
        return Ok(0);
    }
    let d = &detected;
    let mut lines: Vec<String> = vec![
        "Detected".into(),
        format!("  main file      {} ({})", d.main, d.main_how),
        format!("  job name       {} ({})", d.jobname, d.jobname_how),
        format!("  engine         {} ({})", d.engine.name(), d.engine_how),
        format!(
            "  bibliography   {} ({})",
            if d.bib.is_empty() {
                "none".to_string()
            } else {
                d.bib.join(", ")
            },
            d.bib_how
        ),
        format!("  backend        {} ({})", d.backend.name(), d.backend_how),
        format!(
            "  document class {}",
            d.document_class.as_deref().unwrap_or("not found")
        ),
        format!("  profile        {} ({})", d.profile, d.profile_how),
        String::new(),
    ];
    let verb = if dry_run { "Would write" } else { "Wrote" };
    if result.written.is_empty() {
        lines.push("Nothing was written: every file is already there.".into());
    } else {
        lines.push(format!("{verb}:"));
        for w in &result.written {
            lines.push(format!("  {}  ({})", w.path, w.note));
        }
    }
    if !result.skipped.is_empty() {
        lines.push(String::new());
        lines.push("Skipped:".into());
        for s in &result.skipped {
            lines.push(format!("  {}  ({})", s.path, s.reason));
        }
    }
    if let Some(label) = &d.end_label {
        lines.push(String::new());
        lines.push(format!(
            "The {} page limit counts only the main text. Put this line right after its last paragraph (before the references and appendix):",
            d.profile
        ));
        lines.push(String::new());
        lines.push(format!("  \\label{{{label}}}"));
    }
    if let Some(mf) = &result.makefile_lines {
        lines.push(String::new());
        lines
            .push("Your Makefile was not changed. To add the check, put these lines in it:".into());
        lines.push(String::new());
        for l in mf.trim_end().split('\n') {
            lines.push(format!("  {l}"));
        }
    }
    if let Some(h) = &git_hook {
        if h.status == GitHookStatus::NoGit {
            lines.push(String::new());
            lines.push("No git repository here, so no pre-commit hook was installed.".into());
        } else if let Some(line) = &h.line {
            lines.push(String::new());
            lines.push(
                if h.status == GitHookStatus::Exists {
                    "A pre-commit hook already exists and was not changed. To block hand-written .bib entries, add this line to it:"
                } else {
                    "The git hooks directory is outside this repository, so no pre-commit hook was installed. Add this line to your pre-commit hook:"
                }
                .into(),
            );
            lines.push(String::new());
            lines.push(format!("  {line}"));
        }
    }
    if !dry_run
        && result.written.iter().any(|w| w.path == "overfull.yml")
        && let Some(note) = offer_mailto(&join(&root, "overfull.yml"), io)?
    {
        lines.push(String::new());
        lines.push(note);
    }
    if !flagged && !asking {
        lines.push(String::new());
        lines.push(format!(
            "Asked nothing ({}): AGENTS.md, the CI workflow and the Makefile were not added. Add them with --agents, --ci, --make or --all.",
            if p.flag("yes") {
                "--yes"
            } else {
                "not an interactive terminal"
            }
        ));
    }
    lines.push(String::new());
    lines.push(".tex and .bib files were not touched.".into());
    if !dry_run && !result.written.is_empty() {
        lines.push("Next: `overfull build` (or `latexmk`), then `overfull check`.".into());
    }
    io.out(&format!("{}\n", lines.join("\n")));
    Ok(0)
}

/// `overfull adopt`: the same as `overfull init --here`.
pub fn adopt_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        io.out(data::cli().help("adopt").unwrap_or_default());
        return Ok(0);
    }
    let mut all = vec!["--here".to_string()];
    all.extend_from_slice(args);
    init_command(&all, io)
}
