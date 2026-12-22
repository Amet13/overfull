//! `overfull lsp`: a language server that shows `overfull check --offline` in the editor.
//!
//! The checks read the files on disk (and the last build), so diagnostics are refreshed when a
//! document is opened or saved, not on every keystroke.

use crate::check::{CheckOptions, run_check};
use crate::config::locate_project;
use crate::jspath::{dirname, join};
use crate::tools::Env;
use overfull_model::{Problem, Report, Severity};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{BufRead, Read};

/// Largest message read from the editor.
const MAX_MESSAGE: u64 = 16 * 1024 * 1024;

/// One `Content-Length` framed message, or `None` at the end of the stream.
fn read_message(input: &mut dyn BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.take(1024).read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<u64>().ok();
        }
    }
    let length = length.filter(|n| *n <= MAX_MESSAGE)?;
    let mut body = Vec::new();
    input.take(length).read_to_end(&mut body).ok()?;
    Some(serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn send(out: &dyn Fn(&str), mut message: Value) {
    message["jsonrpc"] = "2.0".into();
    let body = message.to_string();
    out(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
}

/// The path of a `file://` URI.
fn path_of(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| rest.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(b) = escaped {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `file:///c:/x` is `c:/x`.
    Some(match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => path[1..].to_string(),
        _ => path,
    })
}

fn uri_of(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut uri = String::from("file://");
    if !path.starts_with('/') {
        uri.push('/');
    }
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~:".contains(&b) {
            uri.push(char::from(b));
        } else {
            let _ = write!(uri, "%{b:02X}");
        }
    }
    uri
}

/// UTF-16 units before the 1-based code point `column` of `line`.
fn utf16(line: &str, column: u32) -> usize {
    line.chars()
        .take(column.saturating_sub(1) as usize)
        .map(char::len_utf16)
        .sum()
}

fn diagnostic(p: &Problem, text: Option<&str>) -> Value {
    let loc = p.location.as_ref();
    let line = loc.and_then(|l| l.line).unwrap_or(1).saturating_sub(1);
    let source = text
        .and_then(|t| t.lines().nth(line as usize))
        .unwrap_or("");
    let end_line = loc
        .and_then(|l| l.end_line)
        .map_or(line, |n| n.saturating_sub(1));
    let start = loc.and_then(|l| l.column).map_or(0, |c| utf16(source, c));
    let end = match loc.and_then(|l| l.end_column) {
        Some(c) => utf16(
            text.and_then(|t| t.lines().nth(end_line as usize))
                .unwrap_or(""),
            c,
        ),
        None => source.encode_utf16().count().max(start + 1),
    };
    let page = loc
        .filter(|l| l.file.is_none())
        .and_then(|l| l.page)
        .map_or_else(String::new, |n| format!("page {n}: "));
    let fix = p
        .fix
        .as_ref()
        .map_or_else(String::new, |f| format!("\n{f}"));
    json!({
        "range": {
            "start": {"line": line, "character": start},
            "end": {"line": end_line, "character": end},
        },
        "severity": match p.severity {
            Severity::Error => 1,
            Severity::Warning => 2,
            Severity::Info => 3,
        },
        "code": p.rule,
        "source": "overfull",
        "message": format!("{page}{}{fix}", p.message),
    })
}

/// Diagnostics by document URI. A problem in no file is put on the first line of `main`.
fn diagnostics(report: &Report, root: &str, main: &str) -> BTreeMap<String, Vec<Value>> {
    let mut texts: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for p in report.checks.iter().flat_map(|c| &c.problems) {
        let file = p
            .location
            .as_ref()
            .and_then(|l| l.file.as_deref())
            .filter(|f| !f.is_empty())
            .unwrap_or(main);
        let path = join(root, file);
        let text = texts
            .entry(path.clone())
            .or_insert_with(|| std::fs::read_to_string(&path).ok());
        out.entry(uri_of(&path))
            .or_default()
            .push(diagnostic(p, text.as_deref()));
    }
    out
}

struct Server<'a> {
    out: &'a dyn Fn(&str),
    env: Env,
    /// Documents with diagnostics, by project root, so fixed ones can be cleared.
    shown: BTreeMap<String, BTreeSet<String>>,
}

impl Server<'_> {
    fn publish(&self, uri: &str, diagnostics: &[Value]) {
        send(
            self.out,
            json!({
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "diagnostics": diagnostics},
            }),
        );
    }

    fn check(&mut self, uri: &str) {
        let Some(path) = path_of(uri) else { return };
        let location = locate_project(&dirname(&path), None);
        let root = location.root;
        let opts = CheckOptions {
            cwd: root.clone(),
            env: self.env.clone(),
            offline: true,
            no_verapdf: true,
            ..CheckOptions::default()
        };
        let report = match run_check(&opts) {
            Ok(r) => r,
            Err(e) => {
                let (crate::io::CliError::Usage(message) | crate::io::CliError::Internal(message)) =
                    e;
                send(
                    self.out,
                    json!({
                        "method": "window/logMessage",
                        "params": {"type": 2, "message": format!("overfull: {message}")},
                    }),
                );
                return;
            }
        };
        let main = report
            .assumed
            .as_ref()
            .map(|a| a.main.clone())
            .or_else(|| {
                crate::config::load_config(&root, None, &self.env, None)
                    .ok()
                    .map(|c| c.main)
            })
            .unwrap_or_else(|| "main.tex".into());
        let found = diagnostics(&report, &root, &main);
        let before = self.shown.remove(&root).unwrap_or_default();
        for gone in before.iter().filter(|u| !found.contains_key(*u)) {
            self.publish(gone, &[]);
        }
        for (uri, list) in &found {
            self.publish(uri, list);
        }
        self.shown.insert(root, found.into_keys().collect());
    }
}

/// Serves one editor until it sends `exit` or closes the stream. Returns the exit code.
pub fn serve(input: &mut dyn BufRead, out: &dyn Fn(&str), env: &Env, version: &str) -> i32 {
    let mut server = Server {
        out,
        env: env.clone(),
        shown: BTreeMap::new(),
    };
    let mut shut_down = false;
    while let Some(message) = read_message(input) {
        let method = message["method"].as_str().unwrap_or("");
        let id = message.get("id").cloned();
        match (method, id) {
            ("exit", _) => return i32::from(!shut_down),
            ("initialize", Some(id)) => send(
                out,
                json!({"id": id, "result": {
                    "capabilities": {"textDocumentSync": {"openClose": true, "save": true}},
                    "serverInfo": {"name": "overfull", "version": version},
                }}),
            ),
            ("shutdown", Some(id)) => {
                shut_down = true;
                send(out, json!({"id": id, "result": null}));
            }
            ("textDocument/didOpen" | "textDocument/didSave", None) => {
                if let Some(uri) = message["params"]["textDocument"]["uri"].as_str() {
                    server.check(uri);
                }
            }
            // Notifications we do not use need no answer; a response has no method.
            ("", _) | (_, None) => {}
            (_, Some(id)) => send(
                out,
                json!({"id": id, "error": {"code": -32601, "message": "method not found"}}),
            ),
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_and_columns() {
        assert_eq!(path_of("file:///a%20b/main.tex").unwrap(), "/a b/main.tex");
        assert_eq!(path_of("file:///c%3A/p/main.tex").unwrap(), "c:/p/main.tex");
        assert_eq!(uri_of("/a b/é.tex"), "file:///a%20b/%C3%A9.tex");
        assert_eq!(utf16("𝛼x", 2), 2);
    }
}
