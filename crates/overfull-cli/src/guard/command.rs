//! `commands/guard.ts`: `overfull guard --staged | --hook | --after`.

use super::hook::{HOOK_HARNESSES, Harness, MAX_PAYLOAD_BYTES, NodeHookFs, run_hook};
use super::staged::{Verifier, guard_staged, no_lookup, vouched_lines};
use super::watch::run_after_hook;
use crate::args::{Opt, parse};
use crate::data;
use crate::io::{CliError, Io, json_out};
use crate::text::one_line;
use std::io::Read;

/// Reads stdin to the end, up to the payload limit (more than that is returned as too large).
#[must_use]
pub fn read_process_stdin(io: &Io) -> String {
    if io.stdin_is_tty {
        return String::new();
    }
    let mut bytes = Vec::new();
    let mut stdin = std::io::stdin().lock();
    let mut buf = vec![0u8; 65536];
    loop {
        match stdin.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() > MAX_PAYLOAD_BYTES {
                    return " ".repeat(MAX_PAYLOAD_BYTES + 1);
                }
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `overfull guard`. `read_stdin` supplies the hook payload (tests pass their own).
pub fn guard_command(
    args: &[String],
    io: &Io,
    read_stdin: &dyn Fn() -> String,
) -> Result<i32, CliError> {
    guard_with(args, io, read_stdin, &no_lookup)
}

pub fn guard_with(
    args: &[String],
    io: &Io,
    read_stdin: &dyn Fn() -> String,
    verify: Verifier<'_>,
) -> Result<i32, CliError> {
    // `--hook` and `--after` take an optional harness name; parseArgs wants a value, so pull it
    // out first.
    let hook_at = args.iter().position(|a| a == "--hook");
    let after_at = args.iter().position(|a| a == "--after");
    let flag_at = hook_at.or(after_at);
    let flag = if hook_at.is_some() {
        "--hook"
    } else {
        "--after"
    };
    let mut harness: Option<Harness> = None;
    let mut rest: Vec<String> = args.to_vec();
    if let Some(at) = flag_at {
        rest.remove(at);
        if let Some(next) = args.get(at + 1).filter(|n| !n.starts_with('-')) {
            let Some(h) = Harness::parse(next) else {
                return Err(CliError::Usage(format!(
                    "Unknown harness \"{}\" for {flag}. Choose {}.",
                    one_line(next),
                    HOOK_HARNESSES.join(" or ")
                )));
            };
            harness = Some(h);
            rest.remove(at);
        }
    }
    let p = parse(
        &rest,
        &[Opt::flag("staged"), Opt::flag("offline"), Opt::flag("json")],
        "guard",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("guard").unwrap_or_default());
        return Ok(0);
    }
    let hook = hook_at.is_some();
    let after = after_at.is_some();
    let staged = p.flag("staged");
    if [hook, after, staged].iter().filter(|b| **b).count() != 1 {
        return Err(CliError::Usage(
            "Choose one of --staged, --hook or --after.".into(),
        ));
    }

    if after {
        // Fail open, as --hook: the agent's tools must keep working whatever happens here.
        let output = run_after_hook(harness, &read_stdin(), &io.cwd, &io.env);
        if !output.is_empty() {
            io.out(&output);
        }
        return Ok(0);
    }

    if hook {
        // Fail open: whatever goes wrong here must not stop the agent's other tools.
        let run = run_hook(&read_stdin(), harness, &io.cwd, &NodeHookFs);
        if !run.output.is_empty() {
            io.out(&run.output);
        }
        return Ok(0);
    }

    let report = match guard_staged(&io.cwd, p.flag("offline"), verify) {
        Ok(r) => r,
        Err(e) => {
            // No git, or not a repository: the setup, not a bug in Overfull (exit 2, not 70).
            return Err(CliError::Usage(if e.not_found {
                "git was not found on PATH.".to_string()
            } else {
                format!(
                    "could not read the staged changes (is this a git repository?): {}",
                    one_line(&e.message)
                )
            }));
        }
    };
    if p.flag("json") {
        io.out(&json_out(report.to_json()));
        return Ok(i32::from(report.status() != "pass"));
    }
    let vouched = vouched_lines(&report);
    if report.status() == "pass" {
        if report.checked == 0 {
            io.out("overfull guard: no new or changed .bib entries.\n");
        } else {
            let n = report.checked;
            io.out(&format!(
                "overfull guard: {n} new or changed .bib {} checked, all fine.\n{}",
                if n == 1 { "entry" } else { "entries" },
                vouched.iter().map(|l| format!("{l}\n")).collect::<String>()
            ));
        }
        return Ok(0);
    }
    let n = report.blocked.len();
    let mut lines = vec![
        format!(
            "overfull guard: commit refused. {n} .bib {} written by hand and not verified.",
            if n == 1 { "entry was" } else { "entries were" }
        ),
        String::new(),
    ];
    for b in &report.blocked {
        lines.push(format!(
            "{}:{}  {}",
            one_line(&b.file),
            b.line,
            one_line(&b.key)
        ));
        lines.push(format!("  {}", b.reason));
        lines.push(format!("  add it properly:  {}", one_line(&b.cite)));
        lines.push(format!(
            "  or, if you wrote it yourself, add to the entry:  {}",
            b.author_provided
        ));
        lines.push(String::new());
    }
    if !vouched.is_empty() {
        lines.extend(vouched);
        lines.push(String::new());
    }
    lines.push("Then stage the file again and commit.".to_string());
    io.err(&format!("{}\n", lines.join("\n")));
    Ok(1)
}
