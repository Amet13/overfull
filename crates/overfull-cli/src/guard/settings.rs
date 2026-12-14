//! `guard/settings.ts`: hook configuration files of the agent kit (`.claude/settings.json`,
//! `.gemini/settings.json`, `.codex/hooks.json`) and how `init --here --agents` adds the
//! Overfull hook to a file that already exists, and installs the git pre-commit hook.

use crate::jspath::{dirname, resolve};
use serde_json::{Map, Value};
use std::process::{Command, Stdio};

/// Kit files that hold hook configuration and are merged, not overwritten.
pub const HOOK_SETTINGS_FILES: [&str; 3] = [
    ".claude/settings.json",
    ".gemini/settings.json",
    ".codex/hooks.json",
];

fn commands_of(group: &Value) -> Vec<String> {
    let Some(hooks) = group.get("hooks").and_then(Value::as_array) else {
        return Vec::new();
    };
    hooks
        .iter()
        .filter_map(|h| h.get("command").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// What `JSON.parse` followed by `JSON.stringify` does to a value: integral floats lose their
/// fraction, and integer-like keys come first, in ascending order.
pub(crate) fn js_normalize(v: Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(js_normalize).collect()),
        Value::Object(o) => {
            let mut entries: Vec<(String, Value)> =
                o.into_iter().map(|(k, v)| (k, js_normalize(v))).collect();
            let index = |k: &str| -> Option<u32> {
                (k == "0"
                    || (!k.starts_with('0')
                        && !k.is_empty()
                        && k.bytes().all(|b| b.is_ascii_digit())))
                .then(|| k.parse::<u32>().ok().filter(|n| *n != u32::MAX))
                .flatten()
            };
            let (mut ints, rest): (Vec<_>, Vec<_>) =
                entries.drain(..).partition(|(k, _)| index(k).is_some());
            ints.sort_by_key(|(k, _)| index(k));
            Value::Object(ints.into_iter().chain(rest).collect())
        }
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 =>
            {
                #[allow(clippy::cast_possible_truncation)]
                Value::from(f as i64)
            }
            _ => Value::Number(n),
        },
        other => other,
    }
}

/// The outcome of [`merge_hook_settings`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub text: Option<String>,
    pub error: Option<String>,
}

/// Adds the hook groups of `wanted` to `existing` (JSON text of a settings file). A group whose
/// command is already present is not added again. Returns the new text, or none when there is
/// nothing to change; `error` when `existing` or `wanted` is not a JSON object (the file is
/// then left alone).
#[must_use]
pub fn merge_hook_settings(existing: &str, wanted: &str) -> Merged {
    let err = |m: &str| Merged {
        text: None,
        error: Some(m.to_string()),
    };
    let (Ok(have), Ok(want)) = (
        serde_json::from_str::<Value>(existing),
        serde_json::from_str::<Value>(wanted),
    ) else {
        return err("is not valid JSON; left alone");
    };
    let (Value::Object(have), Value::Object(want)) = (js_normalize(have), js_normalize(want))
    else {
        return err("is not a JSON object; left alone");
    };
    let want_hooks: Map<String, Value> = match want.get("hooks") {
        Some(Value::Object(o)) => o.clone(),
        _ => Map::new(),
    };
    let mut hooks: Map<String, Value> = match have.get("hooks") {
        None => Map::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => return err("has a \"hooks\" value that is not an object; left alone"),
    };
    let mut changed = false;
    for (event, groups) in &want_hooks {
        let Value::Array(groups) = groups else {
            continue;
        };
        let mut list: Vec<Value> = match hooks.get(event) {
            None => Vec::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(_) => {
                return err(&format!(
                    "has \"hooks.{event}\" that is not a list; left alone"
                ));
            }
        };
        let present: Vec<String> = list.iter().flat_map(commands_of).collect();
        for g in groups {
            if commands_of(g).iter().all(|c| present.contains(c)) {
                continue;
            }
            list.push(g.clone());
            changed = true;
        }
        hooks.insert(event.clone(), Value::Array(list));
    }
    if !changed {
        return Merged::default();
    }
    let mut merged = have;
    merged.insert("hooks".into(), Value::Object(hooks));
    Merged {
        text: Some(format!(
            "{}\n",
            serde_json::to_string_pretty(&Value::Object(merged)).expect("a JSON value")
        )),
        error: None,
    }
}

const PRE_COMMIT_SCRIPT: &str = "#!/bin/sh
# Installed by `overfull init --here --hooks`: blocks hand-written .bib entries.
# Without overfull on PATH it only prints a notice and lets the commit through.
if ! command -v overfull >/dev/null 2>&1; then
  echo \"overfull guard: overfull is not on PATH, so .bib entries were not checked.\" >&2
  exit 0
fi
exec overfull guard --staged
";

/// The line that adds the guard to a pre-commit hook that already exists.
const PRE_COMMIT_LINE: &str = "overfull guard --staged || exit 1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHookStatus {
    Written,
    WouldWrite,
    Exists,
    NoGit,
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHookResult {
    pub status: GitHookStatus,
    pub path: Option<String>,
    /// Printed when the hook was not installed.
    pub line: Option<String>,
}

fn git_out(root: &str, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn result(status: GitHookStatus, path: Option<String>, line: bool) -> GitHookResult {
    GitHookResult {
        status,
        path,
        line: line.then(|| PRE_COMMIT_LINE.to_string()),
    }
}

/// Installs `.git/hooks/pre-commit` for `root` when it does not exist. Never overwrites a hook,
/// and never writes outside the repository's own git directory (a `core.hooksPath` elsewhere
/// gets the line to add instead).
pub fn install_git_hook(root: &str, dry_run: bool) -> std::io::Result<GitHookResult> {
    let no_git = || result(GitHookStatus::NoGit, None, false);
    let Ok(base) = std::fs::canonicalize(root) else {
        return Ok(no_git());
    };
    let base = base.to_string_lossy().into_owned();
    let Some(git_dir_raw) = git_out(root, &["rev-parse", "--absolute-git-dir"]) else {
        return Ok(no_git());
    };
    let Some(hook_raw) = git_out(root, &["rev-parse", "--git-path", "hooks/pre-commit"]) else {
        return Ok(no_git());
    };
    let Ok(git_dir) = std::fs::canonicalize(resolve(&base, &git_dir_raw)) else {
        return Ok(no_git());
    };
    let git_dir = git_dir.to_string_lossy().into_owned();
    let hook = resolve(&base, &hook_raw);
    if !hook.starts_with(&format!("{git_dir}/")) {
        return Ok(result(GitHookStatus::Elsewhere, Some(hook), true));
    }
    if dry_run {
        return Ok(if std::path::Path::new(&hook).exists() {
            result(GitHookStatus::Exists, Some(hook), true)
        } else {
            result(GitHookStatus::WouldWrite, Some(hook), false)
        });
    }
    // No existence check before the write: create_new fails when a hook is already there, so
    // nothing can slip in between.
    std::fs::create_dir_all(dirname(&hook))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    match options.open(&hook) {
        Ok(mut file) => {
            use std::io::Write;
            file.write_all(PRE_COMMIT_SCRIPT.as_bytes())?;
            Ok(result(GitHookStatus::Written, Some(hook), false))
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Ok(result(GitHookStatus::Exists, Some(hook), true))
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WANTED: &str = r#"{"hooks":{"PreToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"overfull guard --hook"}]}]}}"#;

    #[test]
    fn adds_the_hook_once_and_keeps_other_keys() {
        let m = merge_hook_settings(r#"{"model":"x","hooks":{"Stop":[]}}"#, WANTED);
        let text = m.text.expect("changed");
        assert!(text.contains("\"model\": \"x\""));
        assert!(text.contains("overfull guard --hook"));
        let again = merge_hook_settings(&text, WANTED);
        assert_eq!(again, Merged::default());
    }

    #[test]
    fn leaves_bad_files_alone() {
        assert_eq!(
            merge_hook_settings("nope", WANTED).error.as_deref(),
            Some("is not valid JSON; left alone")
        );
        assert_eq!(
            merge_hook_settings("[]", WANTED).error.as_deref(),
            Some("is not a JSON object; left alone")
        );
        assert_eq!(
            merge_hook_settings(r#"{"hooks":[]}"#, WANTED)
                .error
                .as_deref(),
            Some("has a \"hooks\" value that is not an object; left alone")
        );
        assert_eq!(
            merge_hook_settings(r#"{"hooks":{"PreToolUse":1}}"#, WANTED)
                .error
                .as_deref(),
            Some("has \"hooks.PreToolUse\" that is not a list; left alone")
        );
    }
}
