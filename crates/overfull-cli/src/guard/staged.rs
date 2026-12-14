//! `guard/staged.ts`: the pre-commit check for .bib files.
//!
//! Reads the staged version of every changed .bib file and, for each entry that was added or
//! changed since HEAD, requires one of: a valid `overfull cite` provenance marker,
//! `note = {overfull: author-provided}` or `overfull: skip`, or (unless offline) a match in the
//! indexes. Removed entries, entries that only moved, and whitespace or field-order changes pass.

use super::entries::canonical_entry;
use crate::text::{is_js_space, one_line};
use overfull_bib::{BibEntry, parse_bib};
use overfull_refs::{
    RefResult, cite_hint,
    entry::{has_valid_provenance, is_author_provided},
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::process::{Command, Stdio};

const AUTHOR_PROVIDED_LINE: &str = "note = {overfull: author-provided}";
const MAX_BLOB_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    pub file: String,
    pub key: String,
    pub line: u32,
    /// `provenance`, `author-provided`, `skip` or `verified`.
    pub via: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub file: String,
    pub key: String,
    pub line: u32,
    pub reason: String,
    /// The command that adds the reference properly.
    pub cite: String,
    /// The line the author adds to vouch for an entry they wrote themselves.
    pub author_provided: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedReport {
    pub blocked_status: bool,
    /// .bib files with staged changes.
    pub files: Vec<String>,
    /// Entries that were added or changed.
    pub checked: usize,
    pub passed: Vec<Passed>,
    pub blocked: Vec<Blocked>,
}

impl StagedReport {
    #[must_use]
    pub fn status(&self) -> &'static str {
        if self.blocked_status {
            "blocked"
        } else {
            "pass"
        }
    }

    /// The `--json` object (without the envelope fields).
    #[must_use]
    pub fn to_json(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("status".into(), self.status().into());
        m.insert("files".into(), json!(self.files));
        m.insert("checked".into(), self.checked.into());
        m.insert(
            "passed".into(),
            Value::Array(
                self.passed
                    .iter()
                    .map(|p| json!({"file": p.file, "key": p.key, "line": p.line, "via": p.via}))
                    .collect(),
            ),
        );
        m.insert(
            "blocked".into(),
            Value::Array(
                self.blocked
                    .iter()
                    .map(|b| {
                        json!({"file": b.file, "key": b.key, "line": b.line, "reason": b.reason,
                            "cite": b.cite, "authorProvided": b.author_provided})
                    })
                    .collect(),
            ),
        );
        m
    }
}

/// Why git could not be run: the setup, not a bug (reported as a usage error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitError {
    /// git is not on PATH.
    pub not_found: bool,
    pub message: String,
}

fn git(cwd: &str, args: &[&str]) -> Result<String, GitError> {
    let mut full = vec!["-c", "core.quotepath=off"];
    full.extend_from_slice(args);
    let out = Command::new("git")
        .args(&full)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| GitError {
            not_found: e.kind() == std::io::ErrorKind::NotFound,
            message: e.to_string(),
        })?;
    if !out.status.success() || out.stdout.len() > MAX_BLOB_BYTES {
        // Node's message for a failed child: the command line, then what it printed on stderr.
        let message = if out.stdout.len() > MAX_BLOB_BYTES {
            "stdout maxBuffer length exceeded".to_string()
        } else {
            format!(
                "Command failed: git {}\n{}",
                full.join(" "),
                String::from_utf8_lossy(&out.stderr)
            )
        };
        return Err(GitError {
            not_found: false,
            message,
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A blob's text, or "" when it does not exist (no HEAD yet, a new file).
fn blob(cwd: &str, spec: &str) -> String {
    git(cwd, &["cat-file", "blob", spec]).unwrap_or_default()
}

struct Change {
    /// Path in the index.
    path: String,
    /// Path at HEAD (empty for a new file; differs on a rename).
    old_path: String,
}

fn is_bib(p: &str) -> bool {
    p.len() >= 4 && p.is_char_boundary(p.len() - 4) && p[p.len() - 4..].eq_ignore_ascii_case(".bib")
}

/// Staged additions, modifications and renames of .bib files (deletions have nothing to check).
fn staged_bib_changes(cwd: &str) -> Result<Vec<Change>, GitError> {
    let out = git(
        cwd,
        &[
            "diff",
            "--cached",
            "-M",
            "--name-status",
            "--diff-filter=ACMR",
            "-z",
        ],
    )?;
    let tok: Vec<&str> = out.split('\0').collect();
    let mut changes = Vec::new();
    let mut i = 0;
    let next = |i: &mut usize| -> &str {
        let t = tok.get(*i).copied().unwrap_or("");
        *i += 1;
        t
    };
    while i < tok.len() {
        let status = next(&mut i);
        if status.is_empty() {
            continue;
        }
        let kind = status.chars().next().unwrap_or(' ');
        if kind == 'R' || kind == 'C' {
            let from = next(&mut i).to_string();
            let to = next(&mut i).to_string();
            if is_bib(&to) {
                changes.push(Change {
                    path: to,
                    old_path: if kind == 'R' { from } else { String::new() },
                });
            }
        } else {
            let p = next(&mut i).to_string();
            if is_bib(&p) {
                changes.push(Change {
                    old_path: if kind == 'M' {
                        p.clone()
                    } else {
                        String::new()
                    },
                    path: p,
                });
            }
        }
    }
    Ok(changes)
}

fn cite_command_for(entry: &BibEntry, result: &RefResult) -> String {
    // The title is untrusted text that may be pasted into a shell: no `$`, backtick or backslash.
    let mut safe = entry.clone();
    if let Some(title) = entry.get("title").filter(|t| !t.is_empty()) {
        let cleaned: String = title
            .chars()
            .map(|c| {
                if matches!(c, '`' | '$' | '\\' | '!') {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        for (k, v) in &mut safe.fields {
            if k == "title" {
                v.clone_from(&cleaned);
            }
        }
    }
    cite_hint(result, Some(&safe))
}

/// Asks the indexes about entries; the result of entry `i` is `Some(results[i])`. A provider
/// that returns fewer results leaves the rest unanswered.
pub type Verifier<'a> = &'a dyn Fn(&[BibEntry]) -> Vec<RefResult>;

/// The verifier of a binary without the lookup layer: every entry is unverifiable.
#[must_use]
pub fn no_lookup(entries: &[BibEntry]) -> Vec<RefResult> {
    entries
        .iter()
        .map(|e| {
            serde_json::from_value(json!({
                "key": e.key,
                "status": "unverifiable",
                "reason": "the reference lookup is not available in the Rust binary yet",
            }))
            .expect("a RefResult")
        })
        .collect()
}

fn has_skip_note(note: &str) -> bool {
    // /overfull\s*:\s*skip/i (ASCII case folding only, as JavaScript without the u flag).
    let lower = note.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("overfull") {
        let rest = &lower[from + at + "overfull".len()..];
        let rest = rest.trim_start_matches(is_js_space);
        if let Some(r) = rest.strip_prefix(':')
            && r.trim_start_matches(is_js_space).starts_with("skip")
        {
            return true;
        }
        from += at + 1;
    }
    false
}

pub fn guard_staged(
    cwd: &str,
    offline: bool,
    verify: Verifier<'_>,
) -> Result<StagedReport, GitError> {
    // `--show-toplevel` fails outside a repository: the caller reports it.
    let root = git(cwd, &["rev-parse", "--show-toplevel"])?
        .trim_matches(is_js_space)
        .to_string();
    let changes = staged_bib_changes(&root)?;
    let mut report = StagedReport {
        blocked_status: false,
        files: changes.iter().map(|c| c.path.clone()).collect(),
        checked: 0,
        passed: Vec::new(),
        blocked: Vec::new(),
    };

    // Everything already at HEAD in the changed files: an entry that only moved between them is
    // unchanged.
    let mut known: HashSet<String> = HashSet::new();
    for c in &changes {
        if c.old_path.is_empty() {
            continue;
        }
        for e in parse_bib(&blob(&root, &format!("HEAD:{}", c.old_path))) {
            known.insert(canonical_entry(&e));
        }
    }

    let mut pending: Vec<(BibEntry, String)> = Vec::new();
    for c in &changes {
        for e in parse_bib(&blob(&root, &format!(":{}", c.path))) {
            if known.contains(&canonical_entry(&e)) {
                continue;
            }
            let mut entry = e.clone();
            entry.file = Some(c.path.clone());
            let note = format!(
                "{} {}",
                entry.get("note").unwrap_or(""),
                entry.get("annote").unwrap_or("")
            );
            let via = if has_valid_provenance(&entry) {
                Some("provenance")
            } else if is_author_provided(&entry) {
                Some("author-provided")
            } else if has_skip_note(&note) {
                Some("skip")
            } else {
                None
            };
            report.checked += 1;
            match via {
                Some(via) => report.passed.push(Passed {
                    file: c.path.clone(),
                    key: e.key.clone(),
                    line: e.line,
                    via,
                }),
                None => pending.push((entry, c.path.clone())),
            }
        }
    }

    let mut results: Vec<RefResult> = Vec::new();
    if !pending.is_empty() && !offline {
        let entries: Vec<BibEntry> = pending.iter().map(|p| p.0.clone()).collect();
        results = verify(&entries);
    }
    for (i, (entry, file)) in pending.iter().enumerate() {
        let r = results.get(i);
        if r.is_some_and(|r| r.status == "verified") {
            report.passed.push(Passed {
                file: file.clone(),
                key: entry.key.clone(),
                line: entry.line,
                via: "verified",
            });
            continue;
        }
        let why = if offline {
            "not added by `overfull cite`, and --offline skips the lookup".to_string()
        } else if r.is_some_and(|r| r.status == "error" || r.status == "unverifiable") {
            let reason = r
                .and_then(|r| r.reason.as_deref())
                .filter(|s| !s.is_empty())
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            format!("not added by `overfull cite`, and the indexes could not be asked{reason}")
        } else {
            "not added by `overfull cite`, and no index confirms it".to_string()
        };
        let result = r.cloned().unwrap_or_else(|| {
            serde_json::from_value(json!({"key": entry.key, "status": "unverifiable"}))
                .expect("a RefResult")
        });
        report.blocked.push(Blocked {
            file: file.clone(),
            key: entry.key.clone(),
            line: entry.line,
            reason: why,
            cite: cite_command_for(entry, &result),
            author_provided: AUTHOR_PROVIDED_LINE.to_string(),
        });
    }
    if !report.blocked.is_empty() {
        report.blocked_status = true;
    }
    Ok(report)
}

/// Entries that pass on the author's word alone: the person committing should see them, since
/// an agent can write that note too.
#[must_use]
pub fn vouched_lines(report: &StagedReport) -> Vec<String> {
    let vouched: Vec<&Passed> = report
        .passed
        .iter()
        .filter(|p| p.via == "author-provided")
        .collect();
    if vouched.is_empty() {
        return Vec::new();
    }
    let list = vouched
        .iter()
        .map(|v| format!("{} ({}:{})", one_line(&v.key), one_line(&v.file), v.line))
        .collect::<Vec<_>>()
        .join(", ");
    vec![
        format!(
            "Vouched for by the author, not verified ({}): {list}.",
            vouched.len()
        ),
        "  Commit these only if you wrote them yourself; an agent adds references with `overfull cite`.".to_string(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_note() {
        assert!(has_skip_note("x overfull : skip y"));
        assert!(has_skip_note("OVERFULL:SKIP"));
        assert!(!has_skip_note("overfull: author-provided"));
        assert!(has_skip_note("overfull overfull:skip"));
    }

    #[test]
    fn bib_extension() {
        assert!(is_bib("a/b.BIB"));
        assert!(!is_bib("a.bibx"));
    }
}
