//! `safety.ts`: GitHub Actions detection, the neutralizing writer, `stop-commands`, and the
//! validators for names and paths that reach a shell or the file system.

use crate::io::{CliError, Sink};
use crate::jspath::{dirname, is_absolute, relative, resolve};
use crate::text::{neutralize_workflow_commands, runner_trim_start};
use regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

/// True inside a GitHub Actions job, where printed lines can be workflow commands.
#[must_use]
pub fn in_github_actions(env: &HashMap<String, String>) -> bool {
    env.get("GITHUB_ACTIONS").is_some_and(|v| v == "true")
}

const CI_VARS: [&str; 8] = [
    "CI",
    "GITHUB_ACTIONS",
    "TF_BUILD",
    "GITLAB_CI",
    "BUILDKITE",
    "CIRCLECI",
    "JENKINS_URL",
    "TEAMCITY_VERSION",
];

/// True when running in a CI system (a marker variable that is set, not "false" and not "0").
#[must_use]
pub fn is_ci(env: &HashMap<String, String>) -> bool {
    CI_VARS.iter().any(|k| {
        env.get(*k)
            .is_some_and(|v| !v.is_empty() && v.to_lowercase() != "false" && v != "0")
    })
}

/// Wraps a writer so every line it prints is neutralized, across chunk boundaries. Lines end at
/// LF or CR; only the start of a line is held back, until it is clear whether it begins with a
/// command marker.
#[must_use]
pub fn neutralizing_writer(inner: Sink) -> Sink {
    let mut pending = String::new();
    let mut mid_line = false;
    Rc::new(RefCell::new(move |s: &str| {
        let mut out = String::new();
        let mut parts: Vec<&str> = Vec::new();
        let mut start = 0;
        for (i, c) in s.char_indices() {
            if c == '\r' || c == '\n' {
                parts.push(&s[start..=i]);
                start = i + 1;
            }
        }
        if start < s.len() {
            parts.push(&s[start..]);
        }
        for part in parts {
            let complete = part.ends_with(['\r', '\n']);
            if mid_line {
                out.push_str(part);
                if complete {
                    mid_line = false;
                }
                continue;
            }
            pending.push_str(part);
            let head = runner_trim_start(&pending);
            let maybe_marker = head.is_empty() || "::".starts_with(head) || "##[".starts_with(head);
            if complete || !maybe_marker {
                out.push_str(&neutralize_workflow_commands(&pending));
                pending.clear();
                mid_line = !complete;
            }
        }
        if !out.is_empty() {
            (inner.borrow_mut())(&out);
        }
    }))
}

/// `::stop-commands::<token>` and `::<token>::`: while active the runner executes no command.
#[must_use]
pub fn stop_commands() -> (String, String) {
    let mut bytes = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .is_err()
    {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes = (t ^ (u128::from(std::process::id()) << 64)).to_le_bytes();
    }
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    (
        format!("::stop-commands::overfull-{token}\n"),
        format!("::overfull-{token}::\n"),
    )
}

fn usage<T>(message: String) -> Result<T, CliError> {
    Err(CliError::Usage(message))
}

fn safe_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9._/-]+$").expect("static pattern"))
}

fn check_name(value: &str, what: &str, allow_slash: bool) -> Result<String, CliError> {
    let segments: Vec<&str> = value.split('/').collect();
    let ok = safe_name_re().is_match(value)
        && !value.starts_with('-')
        && !value.starts_with('/')
        && (allow_slash || !value.contains('/'))
        && !segments.contains(&"..")
        && !segments.iter().any(|s| s.starts_with('-'));
    if !ok {
        return usage(format!(
            "Unsafe {what} \"{value}\": use only letters, digits, \".\", \"_\", \"-\"{}, no leading \"-\" and no \"..\" (latexmk passes it to a shell).",
            if allow_slash { " and \"/\"" } else { "" }
        ));
    }
    Ok(value.to_string())
}

/// Validates a jobname: plain file name, no directories.
pub fn safe_jobname(value: &str) -> Result<String, CliError> {
    check_name(value, "jobname", false)
}

/// Validates a project-relative main file or output directory (may contain "/").
pub fn safe_rel_path(value: &str, what: &str) -> Result<String, CliError> {
    check_name(&value.replace('\\', "/"), what, true)
}

fn image_ref_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:[a-zA-Z0-9](?:[a-zA-Z0-9.-]*[a-zA-Z0-9])?(?::[0-9]+)?/)?[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*(?:/[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*)*(?::[A-Za-z0-9_][A-Za-z0-9_.-]{0,127})?(?:@sha256:[a-f0-9]{64})?$",
        )
        .expect("static pattern")
    })
}

/// A Docker image reference; rejects anything that could be read as a `docker run` option.
pub fn safe_image(value: &str, where_: &str) -> Result<String, CliError> {
    if value.starts_with('-') || !image_ref_re().is_match(value) {
        return usage(format!(
            "Invalid Docker image \"{value}\" ({where_}). Use a reference like texlive/texlive:latest."
        ));
    }
    Ok(value.to_string())
}

fn is_inside(root: &str, target: &str) -> bool {
    let rel = relative(root, target);
    rel.is_empty() || (!rel.starts_with("../") && rel != ".." && !is_absolute(&rel))
}

fn real(path: &str) -> Option<String> {
    std::fs::canonicalize(path)
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Resolves `path` against the project root and refuses anything outside it, including through
/// symlinks. `what` names the path in the error.
pub fn inside_root(root: &str, path: &str, what: &str) -> Result<String, CliError> {
    let abs = resolve(root, path);
    let mut ok = is_inside(root, &abs);
    if ok
        && std::path::Path::new(&abs).exists()
        && let (Some(r), Some(a)) = (real(root), real(&abs))
    {
        ok = is_inside(&r, &a);
    }
    if !ok {
        return usage(format!(
            "{what} \"{path}\" is outside the project directory ({root}). Overfull only reads and writes files inside the project."
        ));
    }
    Ok(abs)
}

/// Like `inside_root`, but `None` instead of an error (for paths found inside files).
#[must_use]
pub fn inside_root_or_none(root: &str, path: &str) -> Option<String> {
    inside_root(root, path, "path").ok()
}

/// Resolves a path the CLI is about to write and refuses it unless it stays inside `root` after
/// symlinks; a dangling symlink anywhere on the way is refused.
pub fn inside_root_for_write(root: &str, path: &str, what: &str) -> Result<String, CliError> {
    let abs = inside_root(root, path, what)?;
    let refuse = |why: &str| {
        CliError::Usage(format!(
            "{what} \"{path}\" {why}. Overfull only writes files inside the project directory ({root})."
        ))
    };
    let mut probe = abs.clone();
    loop {
        if let Ok(st) = std::fs::symlink_metadata(&probe) {
            if st.file_type().is_symlink() && !std::path::Path::new(&probe).exists() {
                return Err(refuse("goes through a dangling symlink"));
            }
            break;
        }
        let parent = dirname(&probe);
        if parent == probe {
            break;
        }
        probe = parent;
    }
    let (Some(real_root), Some(real_probe)) = (real(root), real(&probe)) else {
        return Err(refuse("cannot be resolved"));
    };
    if !is_inside(&real_root, &real_probe) {
        return Err(refuse("leads outside the project through a symlink"));
    }
    Ok(abs)
}

/// Where a report file goes, and whether that place is inside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportTarget {
    pub path: String,
    pub in_project: bool,
}

/// Resolves a report file to write: inside the project it must stay there after symlinks and
/// must not be a symlink itself; an absolute path outside the project is the caller's choice.
pub fn report_target(root: &str, path: &str, what: &str) -> Result<ReportTarget, CliError> {
    let abs = resolve(root, path);
    let real_root = real(root).unwrap_or_else(|| root.to_string());
    if is_absolute(path) && !is_inside(root, &abs) && !is_inside(&real_root, &abs) {
        return Ok(ReportTarget {
            path: abs,
            in_project: false,
        });
    }
    if std::fs::symlink_metadata(&abs).is_ok_and(|m| m.file_type().is_symlink()) {
        return usage(format!(
            "{what} \"{path}\" is a symlink. Overfull does not write reports through symlinks inside the project; remove it or choose another file."
        ));
    }
    Ok(ReportTarget {
        path: inside_root_for_write(root, path, what)?,
        in_project: true,
    })
}

/// Writes a report file, creating its folder. Inside the project the file is opened without
/// following a symlink.
pub fn write_report(target: &ReportTarget, text: &str) -> Result<(), CliError> {
    use std::io::Write;
    let internal = |e: std::io::Error| CliError::Internal(e.to_string());
    std::fs::create_dir_all(dirname(&target.path)).map_err(internal)?;
    if !target.in_project {
        return std::fs::write(&target.path, text).map_err(internal);
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o666).custom_flags(libc::O_NOFOLLOW);
    }
    match opts.open(&target.path) {
        Ok(mut f) => f.write_all(text.as_bytes()).map_err(internal),
        #[cfg(unix)]
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => usage(format!(
            "Report file \"{}\" is a symlink; not written.",
            target.path
        )),
        Err(e) => Err(internal(e)),
    }
}

/// True when `path` is a symlink whose target does not exist.
#[must_use]
pub fn is_dangling_symlink(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
        && !std::path::Path::new(path).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_neutralizes_across_chunks() {
        let buf = Rc::new(RefCell::new(String::new()));
        let b = buf.clone();
        let sink: Sink = Rc::new(RefCell::new(move |s: &str| b.borrow_mut().push_str(s)));
        let w = neutralizing_writer(sink);
        for chunk in [":", ":warning::x\nok ::", "y\r\n##[e", "rror]\n"] {
            (w.borrow_mut())(chunk);
        }
        assert_eq!(
            *buf.borrow(),
            "\u{200b}::warning::x\nok ::y\r\n\u{200b}##[error]\n"
        );
    }

    #[test]
    fn ci_detection() {
        let env: HashMap<String, String> = [("CI".to_string(), "false".to_string())].into();
        assert!(!is_ci(&env));
        let env: HashMap<String, String> = [("GITLAB_CI".to_string(), "true".to_string())].into();
        assert!(is_ci(&env));
    }
}
