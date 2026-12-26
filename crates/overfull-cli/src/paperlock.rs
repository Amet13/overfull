//! paperlock's findings in the report, when the project has a `paperlock.toml`.

use crate::check::{exists, problem, skipped};
use crate::jspath::join;
use crate::tools::{Env, RunOptions, run};
use overfull_model::{CheckId, CheckResult, CheckStatus, Location, Problem, Severity, status_of};
use serde::Deserialize;
use serde_json::{Map, json};

const CONFIG: &str = "paperlock.toml";
const TIMEOUT_MS: u64 = 120_000;

/// One finding of `paperlock check --json` (`paper-pipeline/finding/v1`).
#[derive(Deserialize)]
struct Finding {
    file: String,
    #[serde(default)]
    line: u32,
    rule: String,
    severity: String,
    message: String,
    #[serde(default)]
    fix_hint: Option<String>,
    #[serde(default)]
    docs_url: Option<String>,
}

fn to_problem(f: Finding) -> Problem {
    let severity = if f.severity == "error" {
        Severity::Error
    } else {
        Severity::Warning
    };
    let mut p = problem(&f.rule, CheckId::Paperlock, severity, f.message);
    // paperlock repeats the `./` it was given the main file with; no other check writes it,
    // and `sub/./main.tex` matches no file in an annotation.
    let file = f
        .file
        .strip_prefix("./")
        .map(String::from)
        .unwrap_or(f.file);
    p.location = Some(Location {
        file: Some(file),
        line: (f.line > 0).then_some(f.line),
        ..Location::default()
    });
    p.fix = f.fix_hint;
    p.data = f
        .docs_url
        .map(|u| Map::from_iter([("docs_url".to_string(), json!(u))]));
    p
}

fn failed(why: &str) -> CheckResult {
    let mut p = problem(
        "paperlock-failed",
        CheckId::Paperlock,
        Severity::Error,
        format!("paperlock could not check the paper: {why}"),
    );
    p.fix = Some("Run `paperlock check` in this folder to see the whole message.".into());
    CheckResult {
        check: CheckId::Paperlock,
        status: CheckStatus::Fail,
        problems: vec![p],
        summary: None,
        skipped_reason: None,
        stats: None,
        omitted: None,
    }
}

/// Runs `paperlock check` in the project folder. `None` when the project has no
/// `paperlock.toml`, unless the check was asked for by name.
pub fn check(root: &str, main: &str, env: &Env, asked: bool) -> Option<CheckResult> {
    if !exists(&join(root, CONFIG)) {
        return asked.then(|| {
            skipped(
                CheckId::Paperlock,
                format!("No {CONFIG} in the project folder"),
            )
        });
    }
    let mut args: Vec<String> = ["check", "--json", "--fail-on", "never"]
        .map(String::from)
        .to_vec();
    if exists(&join(root, main)) {
        // `./` keeps a file name that starts with `-` from being read as an option.
        args.push(format!("./{main}"));
    }
    let out = run(
        "paperlock",
        &args,
        RunOptions {
            cwd: Some(root),
            env: Some(env),
            timeout_ms: Some(TIMEOUT_MS),
            on_line: None,
            shell: false,
        },
    );
    if out.code == 127 {
        return Some(skipped(
            CheckId::Paperlock,
            format!(
                "{CONFIG} is here but `paperlock` is not on PATH (https://github.com/Amet13/paperlock)"
            ),
        ));
    }
    let Ok(findings) = serde_json::from_str::<Vec<Finding>>(&out.stdout) else {
        let why = out
            .error
            .as_deref()
            .into_iter()
            .chain(out.stderr.lines())
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("it printed no findings list");
        return Some(failed(why));
    };
    let problems: Vec<Problem> = findings.into_iter().map(to_problem).collect();
    Some(CheckResult {
        check: CheckId::Paperlock,
        status: status_of(&problems),
        problems,
        summary: None,
        skipped_reason: None,
        stats: None,
        omitted: None,
    })
}
