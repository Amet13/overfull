//! `tools.ts`: finding programs on `PATH` and running them (latexmk, docker, pdffonts, veraPDF).

use crate::jspath::is_absolute;
use regex::Regex;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub type Env = HashMap<String, String>;

/// The operating system, as far as path and program lookup differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Posix,
    Win32,
}

impl Platform {
    #[must_use]
    pub fn current() -> Platform {
        if cfg!(windows) {
            Platform::Win32
        } else {
            Platform::Posix
        }
    }
}

/// The process's own environment, for lookups that name no environment.
#[must_use]
pub fn process_env() -> Env {
    std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect()
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WhichOptions {
    pub platform: Option<Platform>,
    pub allow_batch: bool,
}

fn win_is_absolute(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with(['/', '\\'])
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\'))
}

fn executable(path: &str, win: bool) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if win {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        true
    }
}

/// Absolute path of an executable on `PATH`, or `None`. On Windows only files that can start
/// without a shell (.exe, .com) count, unless `allow_batch`. Relative `PATH` entries (`.`,
/// `bin`) are skipped: they name the current directory, which may be an untrusted project.
#[must_use]
pub fn which(cmd: &str, env: &Env, opts: WhichOptions) -> Option<String> {
    let win = opts.platform.unwrap_or_else(Platform::current) == Platform::Win32;
    let exts: Vec<String> = if win {
        let pathext = env
            .get("PATHEXT")
            .cloned()
            .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
        pathext
            .split(';')
            .filter(|e| {
                !e.is_empty()
                    && (opts.allow_batch
                        || !e.eq_ignore_ascii_case(".bat") && !e.eq_ignore_ascii_case(".cmd"))
            })
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    let sep = if win { ';' } else { ':' };
    let path = env
        .get("PATH")
        .or_else(|| env.get("Path"))
        .cloned()
        .unwrap_or_default();
    for dir in path.split(sep) {
        if dir.is_empty()
            || !(if win {
                win_is_absolute(dir)
            } else {
                is_absolute(dir)
            })
        {
            continue;
        }
        for ext in &exts {
            let p = if win {
                format!("{}\\{cmd}{ext}", dir.trim_end_matches(['/', '\\']))
            } else {
                crate::jspath::join(dir, &format!("{cmd}{ext}"))
            };
            if executable(&p, win) {
                return Some(p);
            }
        }
    }
    None
}

/// On Windows: `cmd` exists only as a .bat/.cmd wrapper (which [`which`] does not return).
#[must_use]
pub fn batch_only(cmd: &str, env: &Env, platform: Platform) -> Option<String> {
    if platform != Platform::Win32
        || which(
            cmd,
            env,
            WhichOptions {
                platform: Some(platform),
                allow_batch: false,
            },
        )
        .is_some()
    {
        return None;
    }
    which(
        cmd,
        env,
        WhichOptions {
            platform: Some(platform),
            allow_batch: true,
        },
    )
    .filter(|f| f.to_lowercase().ends_with(".bat") || f.to_lowercase().ends_with(".cmd"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    /// Set when the command could not be started (ENOENT…).
    pub error: Option<String>,
}

#[derive(Default)]
pub struct RunOptions<'a> {
    pub cwd: Option<&'a str>,
    pub env: Option<&'a Env>,
    pub timeout_ms: Option<u64>,
    /// Called with each output line (stdout and stderr) as it arrives.
    pub on_line: Option<&'a mut dyn FnMut(&str)>,
    /// Run through the platform shell; only for known Windows batch wrappers.
    pub shell: bool,
}

impl std::fmt::Debug for RunOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunOptions")
            .field("cwd", &self.cwd)
            .field("timeout_ms", &self.timeout_ms)
            .field("shell", &self.shell)
            .finish_non_exhaustive()
    }
}

/// The program [`run`] starts for `cmd`: a path stays as given; a bare name becomes its absolute
/// path on `PATH`, or `None` when it is not there. Never a bare name: on Windows, starting one
/// searches the current directory first.
#[must_use]
pub fn resolve_command(cmd: &str, env: &Env, opts: WhichOptions) -> Option<String> {
    if cmd.contains(['\\', '/']) {
        return Some(cmd.to_string());
    }
    which(cmd, env, opts)
}

/// Splits `pending + chunk` into complete lines (`\r?\n`), keeping the last part pending.
fn feed(pending: &mut String, chunk: &str, on_line: &mut dyn FnMut(&str)) {
    pending.push_str(chunk);
    let mut parts: Vec<&str> = pending.split('\n').collect();
    let rest = parts.pop().unwrap_or("").to_string();
    for l in parts {
        on_line(l.strip_suffix('\r').unwrap_or(l));
    }
    *pending = rest;
}

fn pump(mut r: impl Read + Send + 'static, tx: mpsc::Sender<(bool, Vec<u8>)>, is_err: bool) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 || tx.send((is_err, buf[..n].to_vec())).is_err() {
                break;
            }
        }
    });
}

/// Decodes the valid UTF-8 prefix of `carry + bytes`, keeping an incomplete tail in `carry`.
fn decode(carry: &mut Vec<u8>, bytes: &[u8]) -> String {
    carry.extend_from_slice(bytes);
    match std::str::from_utf8(carry) {
        Ok(s) => {
            let s = s.to_string();
            carry.clear();
            s
        }
        Err(e) if e.error_len().is_none() => {
            let valid = e.valid_up_to();
            let s = String::from_utf8_lossy(&carry[..valid]).into_owned();
            carry.drain(..valid);
            s
        }
        Err(_) => {
            let s = String::from_utf8_lossy(carry).into_owned();
            carry.clear();
            s
        }
    }
}

/// Runs a command without a shell, capturing output. Never fails. A bare `cmd` runs from its
/// absolute path on `PATH` (see [`resolve_command`]); when it is not there nothing starts and
/// the result has code 127.
pub fn run(cmd: &str, args: &[String], mut opts: RunOptions<'_>) -> RunResult {
    let process = process_env();
    let lookup = match opts.env {
        Some(e) if e.contains_key("PATH") || e.contains_key("Path") => e,
        _ => &process,
    };
    let Some(program) = resolve_command(
        cmd,
        lookup,
        WhichOptions {
            platform: None,
            allow_batch: opts.shell,
        },
    ) else {
        return RunResult {
            code: 127,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(format!("{cmd} was not found on PATH")),
        };
    };
    let mut file = program;
    if opts.shell && cfg!(windows) {
        match quote_windows_arg(&file) {
            Ok(q) => file = q,
            Err(e) => {
                return RunResult {
                    code: 127,
                    stdout: String::new(),
                    stderr: String::new(),
                    error: Some(e),
                };
            }
        }
    }
    let mut command = if opts.shell && cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(&file);
        c
    } else {
        Command::new(&file)
    };
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = opts.cwd {
        command.current_dir(cwd);
    }
    if let Some(env) = opts.env {
        command.env_clear().envs(env);
    }
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return RunResult {
                code: 127,
                stdout: String::new(),
                stderr: String::new(),
                error: Some(e.to_string()),
            };
        }
    };
    let (tx, rx) = mpsc::channel();
    if let Some(o) = child.stdout.take() {
        pump(o, tx.clone(), false);
    }
    if let Some(e) = child.stderr.take() {
        pump(e, tx.clone(), true);
    }
    drop(tx);
    let deadline = opts
        .timeout_ms
        .map(|ms| Instant::now() + Duration::from_millis(ms));
    let (mut stdout, mut stderr, mut pending) = (String::new(), String::new(), String::new());
    let (mut out_carry, mut err_carry) = (Vec::new(), Vec::new());
    let mut killed = false;
    loop {
        let wait = deadline.map_or(Duration::from_millis(200), |d| {
            d.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(200))
        });
        match rx.recv_timeout(wait) {
            Ok((is_err, bytes)) => {
                let text = if is_err {
                    decode(&mut err_carry, &bytes)
                } else {
                    decode(&mut out_carry, &bytes)
                };
                if is_err {
                    stderr.push_str(&text);
                } else {
                    stdout.push_str(&text);
                }
                if let Some(cb) = opts.on_line.as_deref_mut() {
                    feed(&mut pending, &text, cb);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !killed && deadline.is_some_and(|d| Instant::now() >= d) {
                    let _ = child.kill();
                    killed = true;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().ok();
    if !pending.is_empty()
        && let Some(cb) = opts.on_line.as_deref_mut()
    {
        cb(&pending);
    }
    let code = match status.and_then(|s| s.code()) {
        Some(c) => c,
        None if killed || status.is_some() => 124,
        None => 1,
    };
    RunResult {
        code,
        stdout,
        stderr,
        error: None,
    }
}

fn strs(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_string()).collect()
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
    let Some(docker) = which("docker", env, WhichOptions::default()) else {
        return false;
    };
    run(
        &docker,
        &strs(&["info", "--format", "{{.ServerVersion}}"]),
        RunOptions {
            timeout_ms: Some(8000),
            ..RunOptions::default()
        },
    )
    .code
        == 0
}

/// Quotes an argument for cmd.exe (used only with `shell: true` on Windows).
pub fn quote_windows_arg(arg: &str) -> Result<String, String> {
    if arg.contains(['"', '%', '!', '^', '&', '|', '<', '>', '\r', '\n']) {
        return Err(format!("Unsupported character in argument: {arg}"));
    }
    let ws = arg.chars().any(is_js_space);
    Ok(if ws || arg.is_empty() {
        format!("\"{arg}\"")
    } else {
        arg.to_string()
    })
}

fn is_js_space(c: char) -> bool {
    crate::text::js_trim(&c.to_string()).is_empty()
}

/// True when docker's stderr says the image cannot be pulled (not published, no access).
#[must_use]
pub fn image_unavailable(stderr: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)manifest unknown|not found|denied|pull access|repository does not exist|unauthorized",
        )
        .expect("static pattern")
    })
    .is_match(stderr)
}

#[must_use]
pub fn image_unavailable_message(image: &str) -> String {
    format!(
        "The image {image} is not available. Build it locally with `docker build -f docker/Dockerfile -t overfull:dev .` from the Overfull repo and set OVERFULL_IMAGE=overfull:dev, or pass --image."
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageStatus {
    Local,
    Remote,
    Unavailable,
    Unknown,
}

/// Whether an image is present locally, pullable (registry answers), or unavailable.
#[must_use]
pub fn docker_image_status(image: &str) -> ImageStatus {
    if docker_image_present(image) {
        return ImageStatus::Local;
    }
    let r = run(
        "docker",
        &strs(&["manifest", "inspect", image]),
        RunOptions {
            timeout_ms: Some(5000),
            ..RunOptions::default()
        },
    );
    if r.code == 0 {
        return ImageStatus::Remote;
    }
    if r.code == 124 || r.error.is_some() {
        return ImageStatus::Unknown;
    }
    if image_unavailable(&r.stderr) {
        ImageStatus::Unavailable
    } else {
        ImageStatus::Unknown
    }
}

#[must_use]
pub fn docker_image_present(image: &str) -> bool {
    run(
        "docker",
        &strs(&["image", "inspect", image]),
        RunOptions {
            timeout_ms: Some(8000),
            ..RunOptions::default()
        },
    )
    .code
        == 0
}

/// The user and group of this process: that of `/proc/self`.
fn current_ids() -> Option<(u32, u32)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata("/proc/self").ok()?;
        Some((m.uid(), m.gid()))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn docker_user() -> Vec<String> {
    match current_ids() {
        Some((u, g)) => strs(&["--user", &format!("{u}:{g}")]),
        None => strs(&["--user", "65534:65534"]),
    }
}

/// A `--mount` bind of `dir` at /work. A field with `,` or `"` is CSV-quoted as docker's
/// parser expects.
#[must_use]
pub fn bind_mount(dir: &str, readonly: bool) -> Vec<String> {
    let field = format!("source={dir}");
    let source = if field.contains(['"', ',']) {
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
/// `subdir` sets the working directory below /work.
#[must_use]
pub fn docker_run_args(
    image: &str,
    dir: &str,
    command: &[String],
    subdir: Option<&str>,
    env: &[(String, String)],
) -> Vec<String> {
    let mut out = strs(&["run", "--rm"]);
    if let Some((u, g)) = current_ids() {
        out.extend(strs(&["--user", &format!("{u}:{g}")]));
    }
    let mut vars: Vec<(String, String)> = vec![("HOME".into(), "/tmp".into())];
    for (k, v) in env {
        if let Some(slot) = vars.iter_mut().find(|(e, _)| e == k) {
            slot.1.clone_from(v);
        } else {
            vars.push((k.clone(), v.clone()));
        }
    }
    for (k, v) in vars {
        out.push("-e".into());
        out.push(format!("{k}={v}"));
    }
    out.extend(bind_mount(dir, false));
    let workdir = match subdir {
        Some(s) if !s.is_empty() && s != "." => format!("/work/{}", s.replace('\\', "/")),
        _ => "/work".into(),
    };
    out.extend(["-w".into(), workdir, image.to_string()]);
    out.extend(command.iter().cloned());
    out
}

/// `docker run` arguments for a read-only tool (veraPDF, pdffonts) used by `overfull check`:
/// no network, the project mounted read-only, an unprivileged user, and the tool as the
/// entrypoint.
#[must_use]
pub fn docker_tool_args(image: &str, dir: &str, tool: &str, args: &[String]) -> Vec<String> {
    let mut out = strs(&[
        "run",
        "--rm",
        "--network",
        "none",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
    ]);
    out.extend(docker_user());
    out.extend(strs(&["-e", "HOME=/tmp"]));
    out.extend(bind_mount(dir, true));
    out.extend(strs(&["-w", "/work", "--entrypoint", tool, image]));
    out.extend(args.iter().cloned());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_programs_only_on_absolute_path_entries() {
        let env: Env = [("PATH".to_string(), ".:bin:/bin:/usr/bin".to_string())].into();
        assert_eq!(
            which("sh", &env, WhichOptions::default()).map(|p| p.ends_with("/sh")),
            Some(true)
        );
        assert_eq!(
            which("no-such-program-x", &env, WhichOptions::default()),
            None
        );
        let rel: Env = [("PATH".to_string(), ".".to_string())].into();
        assert_eq!(which("sh", &rel, WhichOptions::default()), None);
    }

    #[test]
    fn runs_and_reports() {
        let r = run(
            "sh",
            &strs(&["-c", "echo out; echo err >&2; exit 3"]),
            RunOptions::default(),
        );
        assert_eq!(
            (r.code, r.stdout.as_str(), r.stderr.as_str()),
            (3, "out\n", "err\n")
        );
        let r = run("no-such-program-x", &[], RunOptions::default());
        assert_eq!(r.code, 127);
        let mut lines = Vec::new();
        let mut cb = |l: &str| lines.push(l.to_string());
        run(
            "sh",
            &strs(&["-c", "printf 'a\\r\\nb\\nc'"]),
            RunOptions {
                on_line: Some(&mut cb),
                ..RunOptions::default()
            },
        );
        assert_eq!(lines, ["a", "b", "c"]);
        let r = run(
            "sleep",
            &strs(&["5"]),
            RunOptions {
                timeout_ms: Some(100),
                ..RunOptions::default()
            },
        );
        assert_eq!(r.code, 124);
    }

    #[test]
    fn docker_arguments() {
        assert_eq!(
            bind_mount("/a,b", true)[1],
            "type=bind,\"source=/a,b\",target=/work,readonly"
        );
        let a = docker_tool_args("img", "/p", "verapdf", &strs(&["x"]));
        assert!(a.ends_with(&strs(&["--entrypoint", "verapdf", "img", "x"])));
    }
}
