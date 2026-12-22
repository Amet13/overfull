//! `main.ts`: help, `--version`, command dispatch, exit codes (0 ok, 1 problems, 2 usage, 70
//! internal) and the GitHub Actions output guard.

use crate::closest::closest;
use crate::data;
use crate::explain::explain_command;
use crate::guard::command::{guard_command, read_process_stdin};
use crate::io::{CliError, EXIT_INTERNAL, Io, json_out};
use crate::safety::{in_github_actions, neutralizing_writer, stop_commands};
use crate::text::{one_line, safe_lines};
use serde_json::{Map, Value};

fn safe_message(s: &str) -> String {
    safe_lines(s).join("\n")
}

/// Runs the CLI and returns the exit code.
#[must_use]
pub fn main_with(argv: &[String], io_in: Io) -> i32 {
    if !in_github_actions(&io_in.env) {
        return run(argv, &io_in);
    }
    // Printed text must never be read as workflow commands: stderr is always neutralized, stdout
    // too except for `check --annotations`, which prints (escaped) commands on purpose.
    let annotations =
        argv.first().is_some_and(|c| c == "check") && argv.iter().any(|a| a == "--annotations");
    let io = Io {
        cwd: io_in.cwd.clone(),
        env: io_in.env.clone(),
        stdout: if annotations {
            io_in.stdout.clone()
        } else {
            neutralizing_writer(io_in.stdout.clone())
        },
        stderr: neutralizing_writer(io_in.stderr.clone()),
        is_tty: io_in.is_tty,
        stdin_is_tty: io_in.stdin_is_tty,
        stderr_is_tty: io_in.stderr_is_tty,
    };
    if annotations {
        return run(argv, &io);
    }
    let (start, end) = stop_commands();
    io_in.err(&start);
    let code = run(argv, &io);
    io_in.err(&end);
    code
}

fn has_help(rest: &[String]) -> bool {
    rest.iter()
        .take_while(|a| *a != "--")
        .any(|a| a == "--help" || a == "-h")
}

/// A command not ported yet: its `--help` is the generated text, anything else exits 70.
fn stub(name: &str, rest: &[String], io: &Io) -> Result<i32, CliError> {
    if has_help(rest) {
        io.out(data::cli().help(name).unwrap_or_default());
        return Ok(0);
    }
    io.err(&format!("overfull {name}: not available in the Rust binary yet; use the Node.js build of overfull.\n"));
    Ok(EXIT_INTERNAL)
}

fn lsp_command(rest: &[String], io: &Io) -> Result<i32, CliError> {
    if has_help(rest) {
        io.out(data::cli().help("lsp").unwrap_or_default());
        return Ok(0);
    }
    // Editors add `--stdio`; it is the only transport.
    if let Some(first) = rest.iter().find(|a| *a != "--stdio") {
        return Err(CliError::Usage(format!(
            "Unexpected argument \"{}\". Run `overfull lsp --help`.",
            one_line(first)
        )));
    }
    Ok(crate::lsp::serve(
        &mut std::io::stdin().lock(),
        &|s| io.out(s),
        &io.env,
        &data::cli().version,
    ))
}

fn run(argv: &[String], io: &Io) -> i32 {
    let cli = data::cli();
    let cmd = argv.first().map_or("", String::as_str);
    let rest = argv.get(1..).unwrap_or_default();
    if cmd.is_empty() || cmd == "--help" || cmd == "-h" || cmd == "help" {
        if cmd == "help" && rest.first().is_some_and(|r| cli.help(r).is_some()) {
            return run(&[rest[0].clone(), "--help".into()], io);
        }
        io.out(&cli.main_help());
        return 0;
    }
    if cmd == "--version" || cmd == "-V" || cmd == "version" {
        io.out(&format!("{}\n", cli.version));
        return 0;
    }
    let names = cli.command_names();
    if !names.contains(&cmd) {
        let hint = closest(cmd, &names)
            .map(|h| format!(" Did you mean `overfull {h}`?"))
            .unwrap_or_default();
        io.err(&format!(
            "Unknown command \"{}\".{hint}\nRun `overfull --help` for the list of commands.\n",
            one_line(cmd)
        ));
        return 2;
    }
    if rest.iter().any(|a| a == "--version" || a == "-V") {
        io.out(&format!("{}\n", cli.version));
        return 0;
    }
    let json = rest.iter().any(|a| a == "--json");
    let result = match cmd {
        "explain" => explain_command(rest, io),
        "check" => crate::commands::check::check_command(rest, io),
        "cite" => crate::commands::cite::cite_command(rest, io),
        "fix" => crate::commands::fix::fix_command(
            rest,
            io,
            Some(&crate::commands::backend::CheckBackend),
        ),
        "pages" => crate::commands::pages::pages_command(rest, io),
        "diff" => crate::commands::diff::diff_command(rest, io),
        "pack" => crate::commands::pack::pack_command(
            rest,
            io,
            Some(&crate::commands::backend::ArxivArchiveChecker),
        ),
        "build" => crate::commands::build::build_command(rest, io),
        "init" => crate::commands::init::init_command(rest, io),
        "adopt" => crate::commands::init::adopt_command(rest, io),
        "mcp" => crate::commands::mcp::mcp_command(rest, io, &mut std::io::stdin()),
        "lsp" => lsp_command(rest, io),
        "doctor" => crate::doctor::doctor_command(rest, io),
        "guard" => guard_command(rest, io, &|| read_process_stdin(io)),
        _ => stub(cmd, rest, io),
    };
    match result {
        Ok(code) => code,
        Err(err) => {
            let (usage, message) = match err {
                CliError::Usage(m) => (true, m),
                CliError::Internal(m) => (false, m),
            };
            if json {
                // --json promises JSON on stdout, errors included.
                let mut e = Map::new();
                e.insert(
                    "code".into(),
                    if usage { "usage" } else { "internal" }.into(),
                );
                e.insert("message".into(), message.into());
                let mut m = Map::new();
                m.insert("error".into(), Value::Object(e));
                io.out(&json_out(m));
                return if usage { 2 } else { EXIT_INTERNAL };
            }
            if usage {
                io.err(&format!("overfull {cmd}: {}\n", safe_message(&message)));
                return 2;
            }
            io.err(&format!(
                "overfull {cmd}: internal error: {}\nSet OVERFULL_DEBUG=1 for a stack trace and report it at https://github.com/amet13/overfull/issues\n",
                safe_message(&message)
            ));
            EXIT_INTERNAL
        }
    }
}
