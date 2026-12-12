//! `guard/watch.ts`: `overfull guard --after <harness>`, the hook that runs after every tool
//! call of an agent and catches .bib entries written without the file tools.
//!
//! It keeps a snapshot of the project's .bib files (size and modification time, and a hash of
//! each entry) in the user cache directory, outside the project. After a tool call, a file whose
//! size and time are unchanged is not read; one that changed is parsed, and its entries that are
//! new since the snapshot and were not added by `overfull cite` are reported to the agent, once.
//! The first run only takes the snapshot. Like `--hook`, it never breaks the agent's tools: on
//! any error it prints nothing.

use super::entries::canonical_entry;
use super::hook::Harness;
use super::project::{config_bibs, find_config_file};
use crate::jspath::{dirname, is_absolute, relative, resolve};
use crate::text::one_line;
use overfull_bib::{BibEntry, parse_bib};
use overfull_model::sha256_hex;
use overfull_refs::entry::has_valid_provenance;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::OnceLock;

/// A .bib file larger than this is not read.
const MAX_BIB_BYTES: u64 = 32 * 1024 * 1024;
/// Entries named in one message; the rest are counted.
const MAX_LISTED: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct FileState {
    pub size: u64,
    pub mtime_ms: f64,
    /// sha256 of each entry's canonical text.
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BibSnapshot {
    pub files: Vec<(String, FileState)>,
}

impl BibSnapshot {
    fn get(&self, file: &str) -> Option<&FileState> {
        self.files.iter().find(|(f, _)| f == file).map(|(_, s)| s)
    }

    fn to_json(&self) -> String {
        let mut files = Map::new();
        for (f, s) in &self.files {
            files.insert(
                f.clone(),
                json!({"size": s.size, "mtimeMs": number(s.mtime_ms), "entries": s.entries}),
            );
        }
        serde_json::to_string(&json!({"version": 1, "files": files})).expect("a JSON value")
    }

    /// `None` when the text is not a snapshot of this format.
    fn from_json(text: &str) -> Option<BibSnapshot> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v.get("version") != Some(&json!(1)) {
            return None;
        }
        let files = v.get("files")?.as_object()?;
        let mut out = BibSnapshot::default();
        for (name, s) in files {
            let (Some(size), Some(mtime)) = (
                s.get("size").and_then(Value::as_u64),
                s.get("mtimeMs").and_then(Value::as_f64),
            ) else {
                continue;
            };
            let entries = s
                .get("entries")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            out.files.push((
                name.clone(),
                FileState {
                    size,
                    mtime_ms: mtime,
                    entries,
                },
            ));
        }
        Some(out)
    }
}

/// A JSON number the way `JSON.stringify` prints it: whole values without a fraction.
fn number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9e15 {
        #[allow(clippy::cast_possible_truncation)]
        return json!(x as i64);
    }
    serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    pub file: String,
    pub key: String,
    pub line: u32,
}

pub type Env = HashMap<String, String>;

/// The per-user cache directory: %LOCALAPPDATA%, $XDG_CACHE_HOME or ~/.cache, plus /overfull.
#[must_use]
pub fn user_cache_dir(env: &Env) -> String {
    let nonempty = |k: &str| env.get(k).filter(|v| !v.is_empty()).cloned();
    let home = nonempty("HOME")
        .or_else(|| nonempty("USERPROFILE"))
        .or_else(|| std::env::home_dir().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_default();
    if cfg!(windows) {
        let base = nonempty("LOCALAPPDATA").unwrap_or_else(|| format!("{home}/AppData/Local"));
        return format!("{base}/overfull");
    }
    format!(
        "{}/overfull",
        nonempty("XDG_CACHE_HOME").unwrap_or_else(|| format!("{home}/.cache"))
    )
}

/// Where the snapshot of the project in `root` is kept: the user cache, keyed by the root.
#[must_use]
pub fn snapshot_path(root: &str, env: &Env) -> String {
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let key = &sha256_hex(&resolve(&cwd, root))[..16];
    format!("{}/{key}/guard-bib.json", user_cache_dir(env))
}

fn hash(e: &BibEntry) -> String {
    sha256_hex(&canonical_entry(e))
}

/// The .bib files to watch: those overfull.yml names or the main file loads, and any in the root.
fn bib_files(root: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut add = |f: String| {
        if !files.contains(&f) {
            files.push(f);
        }
    };
    for b in config_bibs(root).unwrap_or_default() {
        add(b.replace('\\', "/"));
    }
    static BIB: OnceLock<Regex> = OnceLock::new();
    let re = BIB.get_or_init(|| Regex::new(r"(?i)\.bib$").expect("static pattern"));
    if let Ok(rd) = std::fs::read_dir(root) {
        let mut names: Vec<String> = rd
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| re.is_match(n))
            .collect();
        names.sort();
        for n in names {
            add(n);
        }
    }
    files
        .into_iter()
        .filter(|f| {
            !is_absolute(f) && !relative(&resolve("/", root), &resolve(root, f)).starts_with("..")
        })
        .collect()
}

struct BibRead {
    size: u64,
    mtime_ms: f64,
    text: Option<String>,
}

/// Size, time and text of a regular file; `None` when absent. A symbolic link is not followed.
fn read_bib(path: &str) -> Option<BibRead> {
    use std::io::Read;
    let link = std::fs::symlink_metadata(path).ok()?;
    if !link.file_type().is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // The path may have been replaced between the two calls: the open file must be the one
        // that was checked.
        if (meta.dev(), meta.ino()) != (link.dev(), link.ino()) {
            return None;
        }
    }
    if !meta.is_file() {
        return None;
    }
    let size = meta.len();
    let text = if size <= MAX_BIB_BYTES {
        let mut bytes = Vec::new();
        (&file).read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };
    let mtime = meta.modified().ok()?;
    let ms = match mtime.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as f64 * 1000.0 + f64::from(d.subsec_nanos()) / 1e6,
        Err(e) => {
            let d = e.duration();
            -(d.as_secs() as f64 * 1000.0) - f64::from(d.subsec_nanos()) / 1e6
        }
    };
    Some(BibRead {
        size,
        mtime_ms: ms,
        text,
    })
}

/// Compares the .bib files of `root` with `previous` and returns the new snapshot and the entries
/// that are new since it and carry no valid `overfull cite` marker. Without a previous snapshot
/// nothing is new: the first run only records the files.
#[must_use]
pub fn bib_changes(root: &str, previous: Option<&BibSnapshot>) -> (BibSnapshot, Vec<NewEntry>) {
    let mut snapshot = BibSnapshot::default();
    let mut added = Vec::new();
    for file in bib_files(root) {
        let Some(read) = read_bib(&format!("{root}/{file}")) else {
            continue;
        };
        let before = previous.and_then(|p| p.get(&file));
        if let Some(b) = before {
            #[allow(clippy::float_cmp)]
            if b.size == read.size && b.mtime_ms == read.mtime_ms {
                set(&mut snapshot, &file, b.clone());
                continue;
            }
        }
        let entries = read.text.as_deref().map(parse_bib).unwrap_or_default();
        set(
            &mut snapshot,
            &file,
            FileState {
                size: read.size,
                mtime_ms: read.mtime_ms,
                entries: entries.iter().map(hash).collect(),
            },
        );
        if previous.is_none() {
            continue;
        }
        let known: Vec<&String> = before
            .map(|b| b.entries.iter().collect())
            .unwrap_or_default();
        for e in &entries {
            if known.contains(&&hash(e)) || has_valid_provenance(e) {
                continue;
            }
            added.push(NewEntry {
                file: file.clone(),
                key: e.key.clone(),
                line: e.line,
            });
        }
    }
    (snapshot, added)
}

fn set(snapshot: &mut BibSnapshot, file: &str, state: FileState) {
    if let Some(slot) = snapshot.files.iter_mut().find(|(f, _)| f == file) {
        slot.1 = state;
    } else {
        snapshot.files.push((file.to_string(), state));
    }
}

fn read_snapshot(path: &str) -> Option<BibSnapshot> {
    BibSnapshot::from_json(&String::from_utf8_lossy(&std::fs::read(path).ok()?))
}

fn write_snapshot(path: &str, snapshot: &BibSnapshot) -> std::io::Result<()> {
    std::fs::create_dir_all(dirname(path))?;
    let tmp = format!("{path}.{}.tmp", std::process::id());
    std::fs::write(&tmp, snapshot.to_json())?;
    std::fs::rename(tmp, path)
}

/// A file name or citation key as the agent is shown it. The text comes from a file that a
/// download or a script may have written, so it must not read as an instruction: only the
/// characters keys and paths use are kept, each other one becomes `?`, and it is cut to 80
/// characters.
#[must_use]
pub fn shown_name(text: &str) -> String {
    static KEEP: OnceLock<Regex> = OnceLock::new();
    let re = KEEP.get_or_init(|| Regex::new(r"[^\p{L}\p{N}_.:/+\-]").expect("static pattern"));
    let safe = re.replace_all(&one_line(text), "?").into_owned();
    let units: Vec<u16> = safe.encode_utf16().collect();
    if units.len() > 80 {
        let cut = String::from_utf16_lossy(&units[..79]);
        return format!("{cut}…");
    }
    safe
}

/// What the agent is told about entries that appeared without `overfull cite`.
#[must_use]
pub fn added_message(added: &[NewEntry]) -> String {
    let listed = added
        .iter()
        .take(MAX_LISTED)
        .map(|a| format!("{}:{} {}", shown_name(&a.file), a.line, shown_name(&a.key)))
        .collect::<Vec<_>>()
        .join(", ");
    let more = if added.len() > MAX_LISTED {
        format!(", and {} more", added.len() - MAX_LISTED)
    } else {
        String::new()
    };
    format!(
        "New .bib entries appeared that were not added by `overfull cite`: {listed}{more}. A hand-written reference can be wrong or invented. If you wrote them (with a shell command, a script or a download), remove them and add each reference with `overfull cite <doi | arXiv:id | \"title\">`. If the author added them, leave them and tell the author they are not verified."
    )
}

/// The output that shows `message` to the agent after a tool call, per harness, without hiding
/// the tool's own result.
fn after_output(harness: Harness, message: &str) -> Value {
    match harness {
        Harness::Claude => json!({"decision": "block", "reason": message}),
        Harness::Gemini => {
            json!({"hookSpecificOutput": {"hookEventName": "AfterTool", "additionalContext": message}})
        }
        Harness::Codex => {
            json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": message}})
        }
    }
}

/// The harness of an after-tool payload: Gemini names its event AfterTool, Codex sends a turn_id.
#[must_use]
pub fn after_harness(payload: &Value) -> Harness {
    if payload.get("hook_event_name").and_then(Value::as_str) == Some("AfterTool") {
        return Harness::Gemini;
    }
    if payload.get("turn_id").is_some_and(Value::is_string) {
        return Harness::Codex;
    }
    Harness::Claude
}

/// Runs the after-tool hook in `cwd` (the payload's `cwd` when it names one): returns the text to
/// print, empty when there is nothing to tell. Never fails.
#[must_use]
pub fn run_after_hook(
    harness: Option<Harness>,
    payload_text: &str,
    cwd: &str,
    env: &Env,
) -> String {
    let payload: Option<Value> = serde_json::from_str(payload_text).ok();
    let mut dir = cwd.to_string();
    if let Some(Value::String(named)) = payload.as_ref().and_then(|p| p.get("cwd"))
        && is_absolute(named)
    {
        dir.clone_from(named);
    }
    let Some(config) = find_config_file(&dir) else {
        return String::new();
    };
    let root = dirname(&config);
    let path = snapshot_path(&root, env);
    let (snapshot, added) = bib_changes(&root, read_snapshot(&path).as_ref());
    if write_snapshot(&path, &snapshot).is_err() || added.is_empty() {
        return String::new();
    }
    let harness =
        harness.unwrap_or_else(|| after_harness(payload.as_ref().unwrap_or(&Value::Null)));
    format!(
        "{}\n",
        serde_json::to_string(&after_output(harness, &added_message(&added)))
            .expect("a JSON value")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(shown_name("a b\nc;d"), "a?b?c?d");
        assert_eq!(shown_name(&"x".repeat(100)).chars().count(), 80);
    }

    #[test]
    fn snapshot_round_trip() {
        let s = BibSnapshot {
            files: vec![(
                "a.bib".into(),
                FileState {
                    size: 3,
                    mtime_ms: 1_700_000_000_123.5,
                    entries: vec!["x".into()],
                },
            )],
        };
        assert_eq!(BibSnapshot::from_json(&s.to_json()), Some(s));
    }

    #[test]
    fn harness_of_after_payload() {
        assert_eq!(
            after_harness(&json!({"hook_event_name": "AfterTool"})),
            Harness::Gemini
        );
        assert_eq!(after_harness(&json!({"turn_id": "1"})), Harness::Codex);
        assert_eq!(after_harness(&json!(null)), Harness::Claude);
    }
}
