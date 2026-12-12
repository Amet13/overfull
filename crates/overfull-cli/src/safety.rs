//! The output-safety half of `safety.ts`: GitHub Actions detection, the neutralizing writer and
//! `stop-commands`. (The path validators come with the commands that use them.)

use crate::io::Sink;
use crate::text::{neutralize_workflow_commands, runner_trim_start};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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
