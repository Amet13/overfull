//! `commands/doctor.ts`: which tools Overfull can use here, and whether `overfull.yml` is valid.
//!
//! One difference from the TypeScript: there is no `node` line, since the binary does not run
//! on Node.js.

use crate::args::{Opt, parse};
use crate::config::{DEFAULT_IMAGE, load_config, locate_project};
use crate::data;
use crate::io::{CliError, Io, json_out};
use crate::jspath::relative;
use crate::tools::{
    Env, ImageStatus, RunOptions, WhichOptions, docker_available, docker_disabled,
    docker_image_status, image_unavailable_message, run, which,
};
use regex::Regex;
use serde_json::{Map, Value};
use std::time::Duration;

/// One line of the report.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// HTTP status of a network probe; only shown in the JSON output.
    pub status: Option<u16>,
    /// What the missing tool is needed for.
    pub need_for: Option<String>,
    /// A problem to fix, not a missing tool (shown as ✕, exit 1).
    pub error: bool,
}

impl Item {
    fn new(name: &str, ok: bool, detail: impl Into<String>) -> Item {
        Item {
            name: name.into(),
            ok,
            detail: detail.into(),
            status: None,
            need_for: None,
            error: false,
        }
    }

    fn need(mut self, need_for: &str) -> Item {
        self.need_for = Some(need_for.into());
        self
    }

    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), self.name.clone().into());
        m.insert("ok".into(), self.ok.into());
        if self.error {
            m.insert("error".into(), true.into());
        }
        m.insert("detail".into(), self.detail.clone().into());
        if let Some(s) = self.status {
            m.insert("status".into(), s.into());
        }
        if let Some(n) = &self.need_for {
            m.insert("needFor".into(), n.clone().into());
        }
        Value::Object(m)
    }
}

/// What a network probe found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// The host answered with this HTTP status.
    Status(u16),
    TimedOut,
    Unreachable,
}

/// A GET with a 2 s limit; any HTTP answer means the host is reachable.
#[must_use]
pub fn http_probe(url: &str) -> Probe {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .http_status_as_error(false)
        .build()
        .into();
    match agent.get(url).call() {
        Ok(res) => Probe::Status(res.status().as_u16()),
        Err(ureq::Error::Timeout(_)) => Probe::TimedOut,
        Err(_) => Probe::Unreachable,
    }
}

/// JavaScript's `\s` and its complement `\S`, as character classes.
const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

fn version_of(cmd: &str, flags: &[&str], pattern: &str) -> String {
    let argv: Vec<String> = flags.iter().map(|a| (*a).to_string()).collect();
    let r = run(
        cmd,
        &argv,
        RunOptions {
            timeout_ms: Some(15_000),
            ..RunOptions::default()
        },
    );
    let text = format!("{}\n{}", r.stdout, r.stderr);
    let pattern = pattern
        .replace("\\s", &format!("[{WS}]"))
        .replace("\\S", &format!("[^{WS}]"));
    // `$` and `.` stop at any JavaScript line terminator.
    let normalized = text.replace(['\r', '\u{2028}', '\u{2029}'], "\n");
    let re = Regex::new(&pattern).expect("static pattern");
    if let Some(c) = re.captures(&normalized).and_then(|c| c.get(1)) {
        return c.as_str().to_string();
    }
    let first = crate::text::js_trim(&text).split('\n').next().unwrap_or("");
    let units: Vec<u16> = first.encode_utf16().take(60).collect();
    String::from_utf16_lossy(&units)
}

fn tool(name: &str, cmd: &str, args: &[&str], pattern: &str, need_for: &str, env: &Env) -> Item {
    if which(cmd, env, WhichOptions::default()).is_none() {
        return Item::new(name, false, "not found").need(need_for);
    }
    Item::new(name, true, version_of(cmd, args, pattern))
}

fn reachable(url: &str, probe: &dyn Fn(&str) -> Probe) -> Item {
    let name = "api.crossref.org";
    match probe(url) {
        Probe::Status(s) => {
            let ok = s < 500;
            let mut item = Item::new(
                name,
                ok,
                if ok {
                    "reachable".to_string()
                } else {
                    format!("reachable, but it answered HTTP {s}")
                },
            );
            item.status = Some(s);
            item
        }
        p => Item::new(
            name,
            false,
            if p == Probe::TimedOut {
                "timed out after 2s"
            } else {
                "unreachable"
            },
        )
        .need("reference checks (use --offline without network)"),
    }
}

/// `overfull doctor`, probing the network with [`http_probe`].
pub fn doctor_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    doctor_with(args, io, &http_probe)
}

fn config_item(io: &Io, config_flag: Option<&str>) -> (Item, String) {
    // Run from a subfolder, the project is the folder of the nearest overfull.yml above.
    let location = locate_project(&io.cwd, config_flag);
    match load_config(&location.root, config_flag, &io.env, None) {
        Ok(config) => {
            let shown = config
                .file
                .as_ref()
                .map(|f| relative(&io.cwd, f).replace('\\', "/"));
            let detail = match &shown {
                Some(s) => format!(
                    "valid{} (main {}, profile {})",
                    if s == "overfull.yml" {
                        String::new()
                    } else {
                        format!(" ({s})")
                    },
                    config.main,
                    config.profile.id
                ),
                None => format!("none, using defaults (main {})", config.main),
            };
            (Item::new("overfull.yml", true, detail), config.build.image)
        }
        Err(e) => {
            let (CliError::Usage(m) | CliError::Internal(m)) = e;
            let mut item = Item::new("overfull.yml", false, m);
            item.error = true;
            (item, DEFAULT_IMAGE.to_string())
        }
    }
}

fn tool_items(env: &Env) -> Vec<Item> {
    type Spec = (
        &'static str,
        &'static str,
        &'static [&'static str],
        &'static str,
        &'static str,
    );
    let specs: [Spec; 8] = [
        (
            "latexmk",
            "latexmk",
            &["-v"],
            r"Version\s+(\S+)",
            "local builds (otherwise Docker is used)",
        ),
        (
            "lualatex",
            "lualatex",
            &["--version"],
            r"(?m)(LuaH?B?TeX[^\n]*?)(?:\s*\(|$)",
            "local builds",
        ),
        (
            "biber",
            "biber",
            &["--version"],
            r"(?i)version:?\s*(\S+)",
            "biblatex bibliographies in local builds",
        ),
        (
            "pdftoppm",
            "pdftoppm",
            &["-v"],
            r"(?i)version\s+(\S+)",
            "`overfull pages` without Docker",
        ),
        (
            "pdffonts",
            "pdffonts",
            &["-v"],
            r"(?i)version\s+(\S+)",
            "font-embedding checks",
        ),
        (
            "verapdf",
            "verapdf",
            &["--version"],
            r"veraPDF\s+(\S+)",
            "full PDF/UA validation",
        ),
        (
            "latexdiff",
            "latexdiff-vc",
            &["--version"],
            r"([0-9]+\.[0-9]+(?:\.[0-9]+)?)",
            "`overfull diff` without Docker",
        ),
        (
            "git",
            "git",
            &["--version"],
            r"version\s+(\S+)",
            "`overfull diff`",
        ),
    ];
    std::thread::scope(|s| {
        let handles: Vec<_> = specs
            .iter()
            .map(|&(name, cmd, args, pat, need)| {
                s.spawn(move || tool(name, cmd, args, pat, need, env))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a tool probe does not panic"))
            .collect()
    })
}

fn indent(t: &str, n: usize) -> String {
    t.split('\n')
        .enumerate()
        .map(|(k, l)| {
            if k == 0 || l.is_empty() {
                l.to_string()
            } else {
                format!("{}{l}", " ".repeat(n))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `overfull doctor` with the network probe given (tests pass a fixed answer).
pub fn doctor_with(
    args: &[String],
    io: &Io,
    probe: &dyn Fn(&str) -> Probe,
) -> Result<i32, CliError> {
    let p = parse(args, &[Opt::flag("json"), Opt::string("config")], "doctor")?;
    if p.flag("help") {
        io.out(data::cli().help("doctor").unwrap_or_default());
        return Ok(0);
    }
    let env = &io.env;
    let mut items: Vec<Item> = vec![Item::new("overfull", true, data::cli().version.clone())];
    let (config_item, image) = config_item(io, p.str("config"));
    items.extend(tool_items(env));
    let docker = docker_available(env);
    let need = "builds without TeX Live";
    items.push(if docker_disabled(env) {
        Item::new("docker", false, "not used (OVERFULL_NO_DOCKER=1)").need(need)
    } else if which("docker", env, WhichOptions::default()).is_some() {
        Item::new(
            "docker",
            docker,
            if docker {
                "running"
            } else {
                "installed but not running"
            },
        )
        .need(need)
    } else {
        Item::new("docker", false, "not found").need(need)
    });
    let mut image_ok = false;
    if docker {
        let status = docker_image_status(&image);
        image_ok = matches!(status, ImageStatus::Local | ImageStatus::Remote);
        let detail = match status {
            ImageStatus::Local => image.clone(),
            ImageStatus::Remote => format!("{image} not pulled yet (first build pulls it)"),
            ImageStatus::Unavailable => image_unavailable_message(&image),
            ImageStatus::Unknown => {
                format!("{image} not present locally, and the registry did not answer")
            }
        };
        items.push(Item::new("image", image_ok, detail).need("Docker builds"));
    }
    items.push(reachable("https://api.crossref.org/works?rows=0", probe));
    let config_ok = config_item.ok;
    items.push(config_item);

    let local_build = items.iter().any(|i| i.name == "latexmk" && i.ok);
    let can_build = local_build || (docker && image_ok);
    let config_verdict = if config_ok {
        ""
    } else {
        " The config file has an error (see overfull.yml below); commands that read it stop until it is fixed."
    };
    let base = if can_build {
        "Ready to build.".to_string()
    } else if docker {
        format!(
            "Cannot build: no local TeX Live, and the Docker image is not available. {}",
            image_unavailable_message(&image)
        )
    } else {
        "Cannot build: neither TeX Live (latexmk) nor Docker is available. Install Docker (recommended) or TeX Live.".to_string()
    };
    let verdict = format!("{base}{config_verdict}");
    let code = i32::from(!(can_build && config_ok));
    if p.flag("json") {
        let mut m = Map::new();
        m.insert("canBuild".into(), can_build.into());
        m.insert("configValid".into(), config_ok.into());
        m.insert("message".into(), verdict.into());
        m.insert(
            "items".into(),
            Value::Array(items.iter().map(Item::to_json).collect()),
        );
        io.out(&json_out(m));
        return Ok(code);
    }
    let w = items
        .iter()
        .map(|i| i.name.encode_utf16().count())
        .max()
        .unwrap_or(0)
        + 2;
    let lines: Vec<String> = items
        .iter()
        .map(|i| {
            let mark = if i.ok {
                "✓"
            } else if i.error {
                "✕"
            } else {
                "–"
            };
            let need = match (&i.need_for, i.ok) {
                (Some(n), false) => format!(" (needed for {n})"),
                _ => String::new(),
            };
            format!(
                "  {mark} {:<w$}{}{need}",
                i.name,
                indent(&i.detail, w + 4),
                w = w
            )
        })
        .collect();
    // A machine that cannot build at all, or a broken config, is named first, and exits 1.
    io.out(&if code == 0 {
        format!("{}\n\n{verdict}\n", lines.join("\n"))
    } else {
        format!("{verdict}\n\n{}\n", lines.join("\n"))
    });
    Ok(code)
}
