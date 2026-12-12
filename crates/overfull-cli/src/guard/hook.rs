//! `guard/hook.ts`: answers an agent harness's pre-tool-use hook.
//!
//! The payload is untrusted JSON from stdin. It is only read: nothing in it is executed, file
//! contents in it are never echoed back, and anything that is not recognised (unknown harness,
//! other tool, malformed JSON, no path) is allowed. Only .bib files in an Overfull project (an
//! overfull.yml in the file's folder or above) are guarded; a write that only removes whole
//! entries is allowed; a write whose result cannot be worked out is denied.

use super::entries::only_removes_entries;
use super::project::find_config_file;
use crate::jspath::{dirname, extname, is_absolute, resolve};
use crate::text::{is_js_space, js_trim};
use serde_json::{Map, Value, json};
use std::io::Read;

pub const HOOK_HARNESSES: [&str; 3] = ["claude", "gemini", "codex"];

/// Payloads larger than this are not parsed (and are allowed).
pub const MAX_PAYLOAD_BYTES: usize = 1024 * 1024;

/// A .bib file larger than this is not read: an edit of it is denied.
const MAX_BIB_BYTES: u64 = 32 * 1024 * 1024;

const DENY_REASON: &str = "Adding or changing entries in .bib files directly is blocked in this project, because a hand-written reference can be wrong or invented. Add a reference with `overfull cite <doi | arXiv:id | \"title\">`, which looks it up and writes a verified entry. Removing whole entries is allowed. If the author wants an entry the indexes do not know, they add it by hand outside the agent.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harness {
    Claude,
    Gemini,
    Codex,
}

impl Harness {
    #[must_use]
    pub fn parse(name: &str) -> Option<Harness> {
        match name {
            "claude" => Some(Harness::Claude),
            "gemini" => Some(Harness::Gemini),
            "codex" => Some(Harness::Codex),
            _ => None,
        }
    }

    fn write_tools(self) -> &'static [&'static str] {
        match self {
            Harness::Claude => &["Write", "Edit", "MultiEdit", "NotebookEdit"],
            Harness::Gemini => &["write_file", "replace"],
            Harness::Codex => &["apply_patch"],
        }
    }

    fn deny(self, reason: &str) -> Value {
        match self {
            Harness::Gemini => json!({ "decision": "deny", "reason": reason }),
            Harness::Claude | Harness::Codex => json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": reason,
                }
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(String),
}

/// What the guard reads from disk; tests replace it.
pub trait HookFs {
    /// The file's text; `Ok(None)` when it does not exist; `Err` when it cannot be read.
    fn read(&self, path: &str) -> Result<Option<String>, ()>;
    /// True when an overfull.yml is in `dir` or a folder above it (up to the git root).
    fn in_project(&self, dir: &str) -> bool;
}

#[derive(Debug)]
pub struct NodeHookFs;

impl HookFs for NodeHookFs {
    fn read(&self, path: &str) -> Result<Option<String>, ()> {
        // One open file: its size and its text come from the same file.
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(()),
        };
        if file.metadata().map_err(|_| ())?.len() > MAX_BIB_BYTES {
            return Err(());
        }
        let mut bytes = Vec::new();
        (&file).read_to_end(&mut bytes).map_err(|_| ())?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn in_project(&self, dir: &str) -> bool {
        find_config_file(dir).is_some()
    }
}

type After = Box<dyn Fn(Option<&str>) -> Option<String>>;

/// A file a tool call writes. `after` gives the file's new text from its current text
/// (`None` when the file does not exist), or `None` when it cannot be worked out.
struct Target {
    path: Value,
    after: After,
}

struct Edit {
    old: Value,
    new: Value,
    all: bool,
}

/// Applies string replacements the way the editors do; `None` when one does not apply.
fn apply_edits(before: Option<&str>, edits: &[Edit]) -> Option<String> {
    let mut text: Option<String> = before.map(str::to_string);
    for e in edits {
        let (Value::String(old), Value::String(new)) = (&e.old, &e.new) else {
            return None;
        };
        if old.is_empty() {
            // An empty old string creates the file.
            if text.as_deref().is_some_and(|t| !t.is_empty()) {
                return None;
            }
            text = Some(new.clone());
            continue;
        }
        let t = text.as_deref()?;
        if !t.contains(old.as_str()) {
            return None;
        }
        text = Some(if e.all {
            t.replace(old.as_str(), new)
        } else {
            t.replacen(old.as_str(), new, 1)
        });
    }
    text
}

fn content_of(input: &Map<String, Value>) -> After {
    let content = match input.get("content") {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    Box::new(move |_| content.clone())
}

fn field(input: &Map<String, Value>, name: &str) -> Value {
    input.get(name).cloned().unwrap_or(Value::Null)
}

fn is_record(v: &Value) -> bool {
    v.is_object()
}

fn targets(harness: Harness, tool: &str, input: &Map<String, Value>) -> Vec<Target> {
    match harness {
        Harness::Claude => {
            if tool == "NotebookEdit" {
                return vec![Target {
                    path: field(input, "notebook_path"),
                    after: Box::new(|_| None),
                }];
            }
            if tool == "Write" {
                return vec![Target {
                    path: field(input, "file_path"),
                    after: content_of(input),
                }];
            }
            let raw: Option<Vec<Value>> = if tool == "MultiEdit" {
                match input.get("edits") {
                    Some(Value::Array(a)) => Some(a.clone()),
                    _ => None,
                }
            } else {
                Some(vec![Value::Object(input.clone())])
            };
            let edits: Option<Vec<Edit>> = raw.map(|list| {
                list.iter()
                    .map(|e| match e {
                        Value::Object(o) => Edit {
                            old: field(o, "old_string"),
                            new: field(o, "new_string"),
                            all: o.get("replace_all") == Some(&Value::Bool(true)),
                        },
                        _ => Edit {
                            old: Value::Null,
                            new: Value::Null,
                            all: false,
                        },
                    })
                    .collect()
            });
            vec![Target {
                path: field(input, "file_path"),
                after: Box::new(move |before| match &edits {
                    Some(e) if !e.is_empty() => apply_edits(before, e),
                    _ => None,
                }),
            }]
        }
        Harness::Gemini => {
            if tool == "write_file" {
                return vec![Target {
                    path: field(input, "file_path"),
                    after: content_of(input),
                }];
            }
            let all = input
                .get("expected_replacements")
                .and_then(Value::as_f64)
                .is_some_and(|n| n > 1.0);
            let edit = Edit {
                old: field(input, "old_string"),
                new: field(input, "new_string"),
                all,
            };
            vec![Target {
                path: field(input, "file_path"),
                after: Box::new(move |before| apply_edits(before, std::slice::from_ref(&edit))),
            }]
        }
        Harness::Codex => match input.get("command") {
            Some(Value::String(c)) => patch_targets(c),
            _ => Vec::new(),
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpKind {
    Add,
    Delete,
    Update,
}

struct PatchOp {
    kind: OpKind,
    path: String,
    move_to: Option<String>,
    lines: Vec<String>,
}

const PATCH_OPS: [(&str, OpKind); 3] = [
    ("*** Add File:", OpKind::Add),
    ("*** Delete File:", OpKind::Delete),
    ("*** Update File:", OpKind::Update),
];

/// The file operations of a Codex apply_patch text (markers may carry surrounding whitespace).
fn parse_patch(patch: &str) -> Vec<PatchOp> {
    let mut ops: Vec<PatchOp> = Vec::new();
    let mut open = false;
    for raw in patch.split('\n') {
        let line = js_trim(raw);
        if let Some((marker, kind)) = PATCH_OPS.iter().find(|(m, _)| line.starts_with(m)) {
            ops.push(PatchOp {
                kind: *kind,
                path: js_trim(&line[marker.len()..]).to_string(),
                move_to: None,
                lines: Vec::new(),
            });
            open = true;
        } else if let Some(rest) = line.strip_prefix("*** Move to:") {
            if open && let Some(op) = ops.last_mut() {
                op.move_to = Some(js_trim(rest).to_string());
            }
        } else if line == "*** Begin Patch" || line == "*** End Patch" {
            open = false;
        } else if open
            && line != "*** End of File"
            && let Some(op) = ops.last_mut()
        {
            op.lines
                .push(raw.strip_suffix('\r').unwrap_or(raw).to_string());
        }
    }
    ops
}

fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_space)
}

/// Index of `seq` in `lines` at or after `from`, exact first, then ignoring outer whitespace.
fn seek(lines: &[String], seq: &[String], from: usize) -> Option<usize> {
    let norms: [fn(&str) -> &str; 3] = [|s| s, trim_end, js_trim];
    for norm in norms {
        let mut i = from;
        while i + seq.len() <= lines.len() {
            if seq
                .iter()
                .enumerate()
                .all(|(j, s)| norm(&lines[i + j]) == norm(s))
            {
                return Some(i);
            }
            i += 1;
        }
    }
    None
}

struct Hunk {
    header: Option<String>,
    old: Vec<String>,
    new: Vec<String>,
}

/// Applies the hunks of one "*** Update File" section; `None` when one does not apply.
fn apply_hunks(before: Option<&str>, body: &[String]) -> Option<String> {
    let before = before?;
    let mut hunks: Vec<Hunk> = Vec::new();
    for line in body {
        if js_trim(line).starts_with("@@") {
            let header = js_trim(&js_trim(line)[2..]).to_string();
            hunks.push(Hunk {
                header: (!header.is_empty()).then_some(header),
                old: Vec::new(),
                new: Vec::new(),
            });
            continue;
        }
        if hunks.is_empty() {
            hunks.push(Hunk {
                header: None,
                old: Vec::new(),
                new: Vec::new(),
            });
        }
        let h = hunks.last_mut()?;
        let mut chars = line.chars();
        let tag = chars.next();
        let text = chars.as_str().to_string();
        match tag {
            None | Some(' ') => {
                h.old.push(text.clone());
                h.new.push(text);
            }
            Some('-') => h.old.push(text),
            Some('+') => h.new.push(text),
            _ => return None,
        }
    }
    let mut file: Vec<String> = before.split('\n').map(str::to_string).collect();
    let mut cursor = 0usize;
    for h in &hunks {
        if let Some(header) = &h.header {
            let at = seek(&file, std::slice::from_ref(header), cursor)?;
            cursor = at + 1;
        }
        if h.old.is_empty() {
            // Pure addition: at the end of the file.
            let end = if file.last().is_some_and(String::is_empty) {
                file.len() - 1
            } else {
                file.len()
            };
            file.splice(end..end, h.new.iter().cloned());
            continue;
        }
        let at = seek(&file, &h.old, cursor)?;
        file.splice(at..at + h.old.len(), h.new.iter().cloned());
        cursor = at + h.new.len();
    }
    Some(file.join("\n"))
}

/// The files a Codex patch writes. Moving a file is not worked out (its targets are denied).
fn patch_targets(patch: &str) -> Vec<Target> {
    let mut out = Vec::new();
    for op in parse_patch(patch) {
        let path = Value::String(op.path.clone());
        if op.kind == OpKind::Delete {
            out.push(Target {
                path,
                after: Box::new(|_| Some(String::new())),
            });
        } else if op.kind == OpKind::Add {
            let text = op
                .lines
                .iter()
                .map(|l| l.strip_prefix('+').unwrap_or(l).to_string())
                .collect::<Vec<_>>()
                .join("\n");
            out.push(Target {
                path,
                after: Box::new(move |_| Some(format!("{text}\n"))),
            });
        } else if let Some(to) = op.move_to {
            out.push(Target {
                path,
                after: Box::new(|_| None),
            });
            out.push(Target {
                path: Value::String(to),
                after: Box::new(|_| None),
            });
        } else {
            let lines = op.lines;
            out.push(Target {
                path,
                after: Box::new(move |before| apply_hunks(before, &lines)),
            });
        }
    }
    out
}

/// Picks the harness from the payload shape; `None` when it is none of the known ones.
#[must_use]
pub fn detect_harness(payload: &Value) -> Option<Harness> {
    let p = payload.as_object()?;
    let str_of = |k: &str| p.get(k).and_then(Value::as_str);
    if str_of("hook_event_name") == Some("BeforeTool") {
        return Some(Harness::Gemini);
    }
    // Codex and Claude Code both send PreToolUse; Codex adds turn_id and names edits apply_patch.
    if str_of("tool_name") == Some("apply_patch") || str_of("turn_id").is_some() {
        return Some(Harness::Codex);
    }
    if str_of("hook_event_name") == Some("PreToolUse") {
        return Some(Harness::Claude);
    }
    let tool = str_of("tool_name")?;
    if Harness::Gemini.write_tools().contains(&tool) {
        return Some(Harness::Gemini);
    }
    if Harness::Claude.write_tools().contains(&tool) {
        return Some(Harness::Claude);
    }
    None
}

/// True for a path whose extension is .bib, in any letter case.
fn is_bib_path(path: &str) -> bool {
    extname(path).to_lowercase() == ".bib"
}

/// Decides one payload. `harness` is the adapter to use, or `None` to detect it. `cwd` is where
/// relative paths resolve when the payload has no `cwd` of its own.
pub fn decide(payload: &Value, harness: Option<Harness>, cwd: &str, fs: &dyn HookFs) -> Decision {
    let Some(kind) = harness.or_else(|| detect_harness(payload)) else {
        return Decision::Allow;
    };
    let Some(p) = payload.as_object() else {
        return Decision::Allow;
    };
    let Some(tool) = p.get("tool_name").and_then(Value::as_str) else {
        return Decision::Allow;
    };
    if !kind.write_tools().contains(&tool) {
        return Decision::Allow;
    }
    let Some(input) = p.get("tool_input").filter(|v| is_record(v)) else {
        return Decision::Allow;
    };
    let input = input.as_object().expect("a record");
    let base = match p.get("cwd") {
        Some(Value::String(c)) if is_absolute(c) => c.as_str(),
        _ => cwd,
    };
    let deny = || Decision::Deny(DENY_REASON.to_string());
    for target in targets(kind, tool, input) {
        let Value::String(path) = &target.path else {
            continue;
        };
        if path.is_empty() || path.contains('\0') {
            continue;
        }
        let abs = if is_absolute(path) {
            path.clone()
        } else {
            resolve(base, path)
        };
        if !is_bib_path(&abs) {
            continue;
        }
        if !fs.in_project(&dirname(&abs)) {
            continue;
        }
        let Ok(before) = fs.read(&abs) else {
            return deny();
        };
        let Some(after) = (target.after)(before.as_deref()) else {
            return deny();
        };
        if !only_removes_entries(before.as_deref().unwrap_or(""), &after) {
            return deny();
        }
    }
    Decision::Allow
}

/// The text to print for a decision: nothing for allow, one JSON line for deny.
fn hook_output(decision: &Decision, harness: Harness) -> String {
    match decision {
        Decision::Allow => String::new(),
        Decision::Deny(reason) => format!(
            "{}\n",
            serde_json::to_string(&harness.deny(reason)).expect("a JSON value")
        ),
    }
}

/// Parses stdin text; `None` when it is too large or not JSON.
fn parse_payload(text: &str) -> Option<Value> {
    if text.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    serde_json::from_str(text).ok()
}

#[derive(Debug)]
pub struct HookRun {
    pub output: String,
    pub harness: Option<Harness>,
    pub decision: Decision,
}

/// The whole `--hook` step: stdin text in, text to print out (empty means allow).
pub fn run_hook(stdin_text: &str, harness: Option<Harness>, cwd: &str, fs: &dyn HookFs) -> HookRun {
    let payload = parse_payload(stdin_text).unwrap_or(Value::Null);
    let kind = harness.or_else(|| detect_harness(&payload));
    let decision = decide(&payload, kind, cwd, fs);
    HookRun {
        output: kind.map_or_else(String::new, |k| hook_output(&decision, k)),
        harness: kind,
        decision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct MemFs(HashMap<String, String>);

    impl HookFs for MemFs {
        fn read(&self, path: &str) -> Result<Option<String>, ()> {
            Ok(self.0.get(path).cloned())
        }
        fn in_project(&self, _dir: &str) -> bool {
            true
        }
    }

    const BIB: &str = "@article{a,\n  title = {A},\n}\n\n@book{b,\n  title = {B},\n}\n";

    fn fs() -> MemFs {
        MemFs(HashMap::from([(
            "/w/refs.bib".to_string(),
            BIB.to_string(),
        )]))
    }

    #[test]
    fn claude_write_and_edit() {
        let write = json!({"hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"/w/refs.bib","content":"@article{x,title={N}}"}});
        let r = run_hook(&write.to_string(), None, "/w", &fs());
        assert!(matches!(r.decision, Decision::Deny(_)));
        assert!(
            r.output
                .starts_with("{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\"")
        );
        let remove = json!({"tool_name":"Edit","tool_input":{"file_path":"refs.bib","old_string":"@book{b,\n  title = {B},\n}\n","new_string":""}});
        let r = run_hook(&remove.to_string(), Some(Harness::Claude), "/w", &fs());
        assert_eq!(r.decision, Decision::Allow);
        assert_eq!(r.output, "");
    }

    #[test]
    fn unknown_things_are_allowed() {
        for text in ["", "not json", "[]", "{\"tool_name\":\"Bash\"}"] {
            assert_eq!(run_hook(text, None, "/w", &fs()).output, "");
        }
    }

    #[test]
    fn codex_patch() {
        let patch = "*** Begin Patch\n*** Update File: refs.bib\n@@\n-  title = {B},\n+  title = {C},\n*** End Patch";
        let p = json!({"tool_name":"apply_patch","turn_id":"1","tool_input":{"command":patch}});
        let r = run_hook(&p.to_string(), None, "/w", &fs());
        assert!(matches!(r.decision, Decision::Deny(_)));
    }
}
