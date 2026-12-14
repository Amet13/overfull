//! `commands/mcp.ts`: `overfull mcp`, the Model Context Protocol server on stdin/stdout.

use crate::args::{Opt, parse};
use crate::config::locate_project;
use crate::data;
use crate::io::{CliError, Io};
use crate::jspath::resolve;
use crate::mcp::protocol::{Server, mcp_instructions};
use crate::mcp::stdio::serve_stream;
use crate::mcp::tools::{ToolCtx, create_tools};
use std::io::Read;

/// `overfull mcp`; `input` is the client's stream (stdin for the real process).
pub fn mcp_command(args: &[String], io: &Io, input: &mut dyn Read) -> Result<i32, CliError> {
    let p = parse(args, &[Opt::string("cwd"), Opt::flag("allow-build")], "mcp")?;
    if p.flag("help") {
        io.out(data::cli().help("mcp").unwrap_or_default());
        return Ok(0);
    }
    if let Some(first) = p.positionals.first() {
        return Err(CliError::Usage(format!(
            "Unexpected argument \"{first}\". Run `overfull mcp --help`."
        )));
    }
    let dir = resolve(&io.cwd, p.str("cwd").unwrap_or("."));
    if !std::fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(CliError::Usage(format!(
            "--cwd \"{}\" is not a directory.",
            p.str("cwd").unwrap_or("undefined")
        )));
    }
    // Started in a subfolder, the project is the folder of the nearest overfull.yml above.
    let location = locate_project(&dir, None);
    if let Some(above) = &location.above {
        io.err(&format!("overfull mcp: using {above}\n"));
    }
    let allow_build = p.flag("allow-build");
    let ctx = ToolCtx {
        cwd: location.root.clone(),
        env: io.env.clone(),
        allow_build,
    };
    let mut server = Server::new(
        &data::cli().version,
        create_tools(&ctx),
        Some(mcp_instructions(allow_build)),
    );
    if io.stdin_is_tty {
        io.err("overfull mcp: speaks MCP over stdin/stdout and is started by an MCP client. Press Ctrl-D to stop; see `overfull mcp --help`.\n");
    }
    serve_stream(input, &|line| io.out(&format!("{line}\n")), &mut server);
    Ok(0)
}
