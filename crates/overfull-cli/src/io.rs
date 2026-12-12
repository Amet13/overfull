//! `io.ts`: where a command writes, what it knows about its environment, color rules and the
//! `--json` envelope.

use crate::data;
use overfull_model::JSON_SCHEMA_VERSION;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;

/// A shared text sink (stdout or stderr, or a capture buffer in tests).
pub type Sink = Rc<RefCell<dyn FnMut(&str)>>;

/// Exit code for an internal error (EX\_SOFTWARE).
pub const EXIT_INTERNAL: i32 = 70;

/// What a command reports instead of an exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// Bad usage or configuration: printed without a stack, exit 2.
    Usage(String),
    /// A bug: exit 70.
    Internal(String),
}

pub struct Io {
    pub cwd: String,
    pub env: HashMap<String, String>,
    pub stdout: Sink,
    pub stderr: Sink,
    /// True when stdout is an interactive terminal.
    pub is_tty: bool,
    pub stdin_is_tty: bool,
    pub stderr_is_tty: bool,
}

impl std::fmt::Debug for Io {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Io")
            .field("cwd", &self.cwd)
            .field("is_tty", &self.is_tty)
            .finish_non_exhaustive()
    }
}

fn writer(mut w: impl Write + 'static) -> Sink {
    Rc::new(RefCell::new(move |s: &str| {
        // A closed pipe (`| head`) is not an error worth reporting.
        let _ = w.write_all(s.as_bytes());
        let _ = w.flush();
    }))
}

impl Io {
    /// The real process: its working folder, environment and standard streams.
    #[must_use]
    pub fn process() -> Io {
        use std::io::IsTerminal;
        Io {
            cwd: std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            env: std::env::vars_os()
                .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
                .collect(),
            stdout: writer(std::io::stdout()),
            stderr: writer(std::io::stderr()),
            is_tty: std::io::stdout().is_terminal(),
            stdin_is_tty: std::io::stdin().is_terminal(),
            stderr_is_tty: std::io::stderr().is_terminal(),
        }
    }

    /// An Io that appends to two strings (tests).
    #[must_use]
    pub fn capture(env: &[(&str, &str)]) -> (Io, Rc<RefCell<String>>, Rc<RefCell<String>>) {
        let out = Rc::new(RefCell::new(String::new()));
        let err = Rc::new(RefCell::new(String::new()));
        let (o, e) = (out.clone(), err.clone());
        let io = Io {
            cwd: ".".into(),
            env: env
                .iter()
                .map(|&(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            stdout: Rc::new(RefCell::new(move |s: &str| o.borrow_mut().push_str(s))),
            stderr: Rc::new(RefCell::new(move |s: &str| e.borrow_mut().push_str(s))),
            is_tty: false,
            stdin_is_tty: false,
            stderr_is_tty: false,
        };
        (io, out, err)
    }

    pub fn out(&self, s: &str) {
        (self.stdout.borrow_mut())(s);
    }

    pub fn err(&self, s: &str) {
        (self.stderr.borrow_mut())(s);
    }

    #[must_use]
    pub fn env_var(&self, name: &str) -> Option<&str> {
        self.env.get(name).map(String::as_str)
    }
}

/// `NO_COLOR` wins, then `FORCE_COLOR`, else whether stdout is a terminal.
#[must_use]
pub fn use_color(io: &Io) -> bool {
    if io.env_var("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    if io
        .env_var("FORCE_COLOR")
        .is_some_and(|v| !v.is_empty() && v != "0")
    {
        return true;
    }
    io.is_tty
}

/// Pretty JSON for a `--json` object, `tool`, `version` and `schema_version` first.
#[must_use]
pub fn json_out(obj: Map<String, Value>) -> String {
    let mut m = Map::new();
    m.insert("tool".into(), "overfull".into());
    m.insert("version".into(), data::cli().version.clone().into());
    m.insert("schema_version".into(), JSON_SCHEMA_VERSION.into());
    for (k, v) in obj {
        m.insert(k, v);
    }
    format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(m)).expect("a JSON value")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_rules() {
        let (mut io, _, _) = Io::capture(&[]);
        assert!(!use_color(&io));
        io.is_tty = true;
        assert!(use_color(&io));
        io.env.insert("NO_COLOR".into(), "1".into());
        assert!(!use_color(&io));
        io.env.remove("NO_COLOR");
        io.is_tty = false;
        io.env.insert("FORCE_COLOR".into(), "1".into());
        assert!(use_color(&io));
    }

    #[test]
    fn json_envelope_starts_with_the_tool_fields() {
        let mut m = Map::new();
        m.insert("x".into(), 1.into());
        let s = json_out(m);
        assert!(s.starts_with("{\n  \"tool\": \"overfull\",\n  \"version\": "));
        assert!(s.contains("\"schema_version\": 1,\n  \"x\": 1"));
    }
}
