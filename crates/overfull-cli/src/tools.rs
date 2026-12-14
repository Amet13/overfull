//! `tools.ts`: finding and running external programs (latexmk, docker, pdffonts, veraPDF) and
//! the `docker run` argument lists.

use regex::Regex;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

type Env = HashMap<String, String>;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("valid regex")
}

fn is_abs_win(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with("\\\\")
        || p.starts_with('/')
        || p.starts_with('\\')
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/'))
}

/// Absolute path of an executable on PATH, or `None`. On Windows only files that can start
/// without a shell (.exe, .com) count, unless `allow_batch`. Relative PATH entries are skipped:
/// they name the current directory, which is often a project that may not be trusted.
#[must_use]
pub fn which(cmd: &str, env: &Env, windows: bool, allow_batch: bool) -> Option<String> {
    static BATCH: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^\.(bat|cmd)$"));
    let exts: Vec<String> = if windows {
        env.get("PATHEXT")
            .map_or(".COM;.EXE;.BAT;.CMD", String::as_str)
            .split(';')
            .filter(|e| !e.is_empty() && (allow_batch || !BATCH.is_match(e)))
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    let path = env
        .get("PATH")
        .or_else(|| env.get("Path"))
        .map_or("", String::as_str);
    let sep = if windows { ';' } else { ':' };
    for dir in path.split(sep) {
        let abs = if windows {
            is_abs_win(dir)
        } else {
            dir.starts_with('/')
        };
        if dir.is_empty() || !abs {
            continue;
        }
        for ext in &exts {
            let p = if windows {
                format!("{}\\{cmd}{ext}", dir.trim_end_matches(['\\', '/']))
            } else {
                format!("{}/{cmd}{ext}", dir.trim_end_matches('/'))
            };
            if accessible(&p, windows) {
                return Some(p);
            }
        }
    }
    None
}

fn accessible(p: &str, windows: bool) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    if windows {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        true
    }
}

/// On Windows: `cmd` exists only as a .bat/.cmd wrapper (which [`which`] does not return).
#[must_use]
pub fn batch_only(cmd: &str, env: &Env, windows: bool) -> Option<String> {
    if !windows || which(cmd, env, windows, false).is_some() {
        return None;
    }
    which(cmd, env, windows, true).filter(|f| {
        let l = f.to_lowercase();
        l.ends_with(".bat") || l.ends_with(".cmd")
    })
}

/// The program [`run`] starts for `cmd`: a path stays as given; a bare name becomes its
/// absolute path on PATH, or `None`. Never a bare name (Windows would search the current
/// directory first).
#[must_use]
pub fn resolve_command(cmd: &str, env: &Env, windows: bool, allow_batch: bool) -> Option<String> {
    if cmd.contains('/') || cmd.contains('\\') {
        return Some(cmd.to_string());
    }
    which(cmd, env, windows, allow_batch)
}

/// What a finished command left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    /// Set when the command could not be started.
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct RunOptions<'a> {
    pub cwd: Option<&'a str>,
    /// The child's whole environment; `None` inherits ours.
    pub env: Option<&'a Env>,
    pub timeout_ms: Option<u64>,
}

fn failed(code: i32, error: String) -> RunResult {
    RunResult {
        code,
        stdout: String::new(),
        stderr: String::new(),
        error: Some(error),
    }
}

fn process_env() -> Env {
    std::env::vars().collect()
}

/// Runs a command without a shell, capturing output. Never panics. A bare `cmd` runs from its
/// absolute path on PATH; when it is not there nothing starts and the code is 127. A command
/// killed by the timeout ends with code 124.
#[must_use]
pub fn run(cmd: &str, args: &[String], opts: &RunOptions) -> RunResult {
    let own = process_env();
    let lookup = match opts.env {
        Some(e) if e.contains_key("PATH") || e.contains_key("Path") => e,
        _ => &own,
    };
    let Some(program) = resolve_command(cmd, lookup, cfg!(windows), false) else {
        return failed(127, format!("{cmd} was not found on PATH"));
    };
    let mut c = Command::new(&program);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(d) = opts.cwd {
        c.current_dir(d);
    }
    if let Some(e) = opts.env {
        c.env_clear().envs(e);
    }
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => return failed(127, e.to_string()),
    };
    let mut out = child.stdout.take().expect("piped");
    let mut err = child.stderr.take().expect("piped");
    let to = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let te = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if opts
            .timeout_ms
            .is_some_and(|t| start.elapsed() >= Duration::from_millis(t))
        {
            timed_out = true;
            let _ = child.kill();
            break child.wait().ok();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let stdout = String::from_utf8_lossy(&to.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&te.join().unwrap_or_default()).into_owned();
    let code = if timed_out {
        124
    } else {
        status.and_then(|s| s.code()).unwrap_or(124)
    };
    RunResult {
        code,
        stdout,
        stderr,
        error: None,
    }
}

/// True when `OVERFULL_NO_DOCKER=1` tells Overfull never to use Docker.
#[must_use]
pub fn docker_disabled(env: &Env) -> bool {
    env.get("OVERFULL_NO_DOCKER").is_some_and(|v| v == "1")
}

/// True when the Docker daemon answers.
#[must_use]
pub fn docker_available(env: &Env) -> bool {
    if docker_disabled(env) {
        return false;
    }
    let Some(docker) = which("docker", env, cfg!(windows), false) else {
        return false;
    };
    let args = ["info", "--format", "{{.ServerVersion}}"].map(String::from);
    run(
        &docker,
        &args,
        &RunOptions {
            timeout_ms: Some(8000),
            ..RunOptions::default()
        },
    )
    .code
        == 0
}

/// Quotes an argument for cmd.exe (used only with a shell on Windows).
pub fn quote_windows_arg(arg: &str) -> Result<String, String> {
    if arg.chars().any(|c| {
        matches!(
            c,
            '"' | '%' | '!' | '^' | '&' | '|' | '<' | '>' | '\r' | '\n'
        )
    }) {
        return Err(format!("Unsupported character in argument: {arg}"));
    }
    // JavaScript's `\s` here is any white space.
    Ok(if arg.is_empty() || arg.chars().any(char::is_whitespace) {
        format!("\"{arg}\"")
    } else {
        arg.to_string()
    })
}

/// True when docker's stderr says the image cannot be pulled (not published, no access).
#[must_use]
pub fn image_unavailable(stderr: &str) -> bool {
    static R: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)manifest unknown|not found|denied|pull access|repository does not exist|unauthorized",
        )
    });
    R.is_match(stderr)
}

#[must_use]
pub fn image_unavailable_message(image: &str) -> String {
    format!(
        "The image {image} is not available. Build it locally with `docker build -f docker/Dockerfile -t overfull:dev .` from the Overfull repo and set OVERFULL_IMAGE=overfull:dev, or pass --image."
    )
}

/// Whether an image is present locally, pullable (registry answers), or unavailable.
#[must_use]
pub fn docker_image_status(image: &str) -> &'static str {
    if docker_image_present(image) {
        return "local";
    }
    let args = ["manifest", "inspect", image].map(String::from);
    let r = run(
        "docker",
        &args,
        &RunOptions {
            timeout_ms: Some(5000),
            ..RunOptions::default()
        },
    );
    if r.code == 0 {
        return "remote";
    }
    if r.code == 124 || r.error.is_some() {
        return "unknown";
    }
    if image_unavailable(&r.stderr) {
        "unavailable"
    } else {
        "unknown"
    }
}

#[must_use]
pub fn docker_image_present(image: &str) -> bool {
    let args = ["image", "inspect", image].map(String::from);
    run(
        "docker",
        &args,
        &RunOptions {
            timeout_ms: Some(8000),
            ..RunOptions::default()
        },
    )
    .code
        == 0
}

fn ids() -> Option<(u32, u32)> {
    // The crate forbids unsafe code, so the ids come from `id` (absent on Windows).
    #[cfg(unix)]
    {
        let get = |flag: &str| -> Option<u32> {
            let out = Command::new("id").arg(flag).output().ok()?;
            String::from_utf8_lossy(&out.stdout).trim().parse().ok()
        };
        Some((get("-u")?, get("-g")?))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn docker_user() -> Vec<String> {
    match ids() {
        Some((u, g)) => vec!["--user".into(), format!("{u}:{g}")],
        None => vec!["--user".into(), "65534:65534".into()],
    }
}

/// A `--mount` bind of `dir` at /work. A path containing `:` is unambiguous; a field with `,`
/// or `"` is CSV-quoted as docker's parser expects.
#[must_use]
pub fn bind_mount(dir: &str, readonly: bool) -> Vec<String> {
    let field = format!("source={dir}");
    let source = if field.contains('"') || field.contains(',') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field
    };
    vec![
        "--mount".into(),
        format!(
            "type=bind,{source},target=/work{}",
            if readonly { ",readonly" } else { "" }
        ),
    ]
}

/// Arguments for `docker run` that mount `dir` at /work and run as the current user.
/// `subdir` sets the working directory below /work; `env` adds variables after `HOME=/tmp`
/// (a variable named `HOME` replaces it, keeping its place).
#[must_use]
pub fn docker_run_args(
    image: &str,
    dir: &str,
    command: &[String],
    subdir: Option<&str>,
    env: &[(String, String)],
) -> Vec<String> {
    let mut vars: Vec<(String, String)> = vec![("HOME".into(), "/tmp".into())];
    for (k, v) in env {
        match vars.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1.clone_from(v),
            None => vars.push((k.clone(), v.clone())),
        }
    }
    let mut out: Vec<String> = vec!["run".into(), "--rm".into()];
    if let Some((u, g)) = ids() {
        out.extend(["--user".into(), format!("{u}:{g}")]);
    }
    for (k, v) in vars {
        out.extend(["-e".into(), format!("{k}={v}")]);
    }
    out.extend(bind_mount(dir, false));
    let workdir = match subdir {
        Some(s) if !s.is_empty() && s != "." => format!("/work/{}", s.replace('\\', "/")),
        _ => "/work".to_string(),
    };
    out.extend(["-w".into(), workdir, image.into()]);
    out.extend(command.iter().cloned());
    out
}

/// `docker run` arguments for a read-only tool (veraPDF, pdffonts): no network, the project
/// mounted read-only, an unprivileged user, and the tool as the entrypoint.
#[must_use]
pub fn docker_tool_args(image: &str, dir: &str, tool: &str, args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = [
        "run",
        "--rm",
        "--network",
        "none",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
    ]
    .map(String::from)
    .to_vec();
    out.extend(docker_user());
    out.extend(["-e".into(), "HOME=/tmp".into()]);
    out.extend(bind_mount(dir, true));
    out.extend([
        "-w".into(),
        "/work".into(),
        "--entrypoint".into(),
        tool.into(),
        image.into(),
    ]);
    out.extend(args.iter().cloned());
    out
}
