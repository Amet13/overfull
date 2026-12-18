//! `mcp/tools.ts`: the MCP tools (seven, and `build` with `--allow-build`). Each one builds the
//! argument list of the matching CLI command from validated input and runs it in-process through
//! `main_with` with an in-memory `Io`, so behaviour and safety are those of the CLI: `cite` and
//! `pages` write only inside the project, and nothing from the client chooses the working
//! directory or an output path.

use super::paging::{Cursor, decode_cursor, page_of, report_output_schema, with_cursors};
use super::{base64, slice_units};
use crate::commands::pages::parse_range;
use crate::config::CHECK_IDS;
use crate::io::{CliError, Io};
use crate::jspath::{basename, resolve};
use crate::safety::{inside_root, safe_rel_path};
use crate::text::js_trim;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;
use std::sync::LazyLock;

type Json = Map<String, Value>;

/// A tool's result: `content`, optional `structuredContent`, optional `isError`.
pub type ToolOutput = Json;

pub struct ToolDef<'a> {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Option<Value>,
    pub annotations: Value,
    pub run: Box<dyn Fn(&Json) -> ToolOutput + 'a>,
}

impl std::fmt::Debug for ToolDef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolDef")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// What `tools/list` shows: the definition without the function.
#[must_use]
pub fn tool_list(tools: &[ToolDef<'_>]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            let mut m = Map::new();
            m.insert("name".into(), t.name.clone().into());
            m.insert("title".into(), t.title.clone().into());
            m.insert("description".into(), t.description.clone().into());
            m.insert("inputSchema".into(), t.input_schema.clone());
            if let Some(o) = &t.output_schema {
                m.insert("outputSchema".into(), o.clone());
            }
            m.insert("annotations".into(), t.annotations.clone());
            Value::Object(m)
        })
        .collect()
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn is_integer(v: &Value) -> Option<f64> {
    let f = v.as_f64()?;
    (f.fract() == 0.0 && f.is_finite()).then_some(f)
}

/// Checks arguments against the small JSON Schema subset the tools use: an object with typed
/// properties, `required`, no extra properties. A message for the first problem, or `None`.
#[must_use]
pub fn validate_args(schema: &Value, args: &Json) -> Option<String> {
    let props = schema.get("properties").and_then(Value::as_object)?;
    for key in args.keys() {
        if !props.contains_key(key) {
            return Some(format!("unknown argument \"{}\"", slice_units(key, 50)));
        }
    }
    if let Some(req) = schema.get("required").and_then(Value::as_array) {
        for key in req.iter().filter_map(Value::as_str) {
            if !args.contains_key(key) {
                return Some(format!("\"{key}\" is required"));
            }
        }
    }
    for (key, spec) in props {
        let Some(v) = args.get(key) else { continue };
        let bad = |why: &str| Some(format!("\"{key}\" {why}"));
        let num = |name: &str| spec.get(name).and_then(Value::as_f64);
        match spec.get("type").and_then(Value::as_str) {
            Some("string") => {
                let Some(s) = v.as_str() else {
                    return bad("must be a string");
                };
                let len = utf16_len(s) as f64;
                if len < num("minLength").unwrap_or(0.0) {
                    return bad("is too short");
                }
                if len > num("maxLength").unwrap_or(f64::INFINITY) {
                    return bad("is too long");
                }
                if let Some(p) = spec.get("pattern").and_then(Value::as_str)
                    && !Regex::new(p).is_ok_and(|r| r.is_match(s))
                {
                    return bad(&format!(
                        "has characters that are not allowed (pattern {p})"
                    ));
                }
            }
            Some("boolean") => {
                if !v.is_boolean() {
                    return bad("must be true or false");
                }
            }
            Some("integer") => {
                let Some(f) = is_integer(v) else {
                    return bad("must be an integer");
                };
                let (min, max) = (
                    num("minimum").unwrap_or(f64::MIN),
                    num("maximum").unwrap_or(f64::MAX),
                );
                if f < min || f > max {
                    return bad(&format!("must be between {min} and {max}"));
                }
            }
            Some("array") => {
                let Some(a) = v.as_array() else {
                    return bad("must be an array");
                };
                if a.len() as f64 > num("maxItems").unwrap_or(f64::INFINITY) {
                    return bad("has too many items");
                }
                let allowed: Vec<&str> = spec["items"]["enum"]
                    .as_array()
                    .map(|e| e.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                for item in a {
                    if !item.as_str().is_some_and(|i| allowed.contains(&i)) {
                        return bad(&format!("items must be one of: {}", allowed.join(", ")));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}

fn failure(message: &str) -> ToolOutput {
    let mut m = Map::new();
    m.insert("content".into(), Value::Array(vec![text(message)]));
    m.insert("isError".into(), true.into());
    m
}

fn as_object(v: &Value) -> Option<&Json> {
    v.as_object()
}

struct CliRun {
    code: i32,
    err: String,
    json: Option<Value>,
}

#[derive(Debug)]
pub struct ToolCtx {
    pub cwd: String,
    pub env: HashMap<String, String>,
    /// `overfull mcp --allow-build`: add the `build` tool (it runs the project's .latexmkrc).
    pub allow_build: bool,
}

fn cli(ctx: &ToolCtx, argv: &[String]) -> CliRun {
    let out = Rc::new(RefCell::new(String::new()));
    let err = Rc::new(RefCell::new(String::new()));
    let (o, e) = (out.clone(), err.clone());
    let mut env = ctx.env.clone();
    env.insert("NO_COLOR".into(), "1".into());
    let io = Io {
        cwd: ctx.cwd.clone(),
        env,
        stdout: Rc::new(RefCell::new(move |s: &str| o.borrow_mut().push_str(s))),
        stderr: Rc::new(RefCell::new(move |s: &str| e.borrow_mut().push_str(s))),
        is_tty: false,
        stdin_is_tty: false,
        stderr_is_tty: false,
    };
    let code = crate::dispatch::main_with(argv, io);
    let out = out.borrow().clone();
    let err = err.borrow().clone();
    let json = serde_json::from_str::<Value>(&out)
        .ok()
        .map(crate::guard::settings::js_normalize);
    CliRun { code, err, json }
}

static RUN_BUILD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"run `overfull build` first").expect("static pattern"));
static BUILD_FIRST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Build first \(`overfull build`\) or pass --pdf\.").expect("static pattern")
});
static CHECK_MAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`overfull check --main ([^`]+)`").expect("static pattern"));
static CITE_AGAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"then run `overfull cite` again").expect("static pattern"));
static RUN_HELP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\nRun `overfull [a-z]+ --help` for usage\.").expect("static pattern")
});

/// A CLI message reworded for an MCP client, which cannot run shell commands: "run `overfull
/// build` first" becomes "call the build tool first" (with --allow-build) or says that a person
/// must build; flags become tool arguments.
#[must_use]
pub fn for_client(message: &str, allow_build: bool) -> String {
    let build = if allow_build {
        "call the build tool first"
    } else {
        "a person must build the document first (this server cannot build)"
    };
    let m = RUN_BUILD.replace_all(message, regex::NoExpand(build));
    let m = BUILD_FIRST.replace_all(&m, regex::NoExpand(&format!("Not built yet: {build}.")));
    let m = CHECK_MAIN.replace_all(&m, "the `main` argument ($1)");
    let m = CITE_AGAIN.replace_all(&m, regex::NoExpand("then call cite again"));
    RUN_HELP.replace_all(&m, "").into_owned()
}

/// The message the CLI printed for a failed command (JSON `error.message`, or stderr).
fn cli_message(r: &CliRun, what: &str, allow_build: bool) -> String {
    let j = r.json.as_ref().and_then(as_object);
    let e = j.and_then(|j| j.get("error")).and_then(as_object);
    let m = if let Some(s) = e.and_then(|e| e.get("message")).and_then(Value::as_str) {
        s.to_string()
    } else if let Some(s) = j.and_then(|j| j.get("message")).and_then(Value::as_str) {
        s.to_string()
    } else {
        let t = js_trim(&r.err);
        if t.is_empty() {
            format!("overfull {what} failed (exit code {}).", r.code)
        } else {
            t.to_string()
        }
    };
    for_client(&m, allow_build)
}

/// Problems of each rule the `check` tool returns unless asked for more.
pub const MCP_MAX_PROBLEMS: u64 = 20;

/// The report as the client sees it: skip reasons that fit this server (it may not build), and
/// no `evidence`.
fn report_for_client(report: &Json, allow_build: bool) -> Json {
    let Some(Value::Array(checks)) = report.get("checks") else {
        return report.clone();
    };
    let mapped: Vec<Value> = checks
        .iter()
        .map(|c| {
            let Some(o) = as_object(c) else {
                return c.clone();
            };
            let mut o2 = o.clone();
            if let Some(Value::Array(problems)) = o.get("problems") {
                o2.insert(
                    "problems".into(),
                    Value::Array(
                        problems
                            .iter()
                            .map(|p| {
                                let mut q = as_object(p).cloned().unwrap_or_default();
                                q.shift_remove("evidence");
                                Value::Object(q)
                            })
                            .collect(),
                    ),
                );
            }
            if let Some(s) = o.get("skippedReason").and_then(Value::as_str) {
                o2.insert("skippedReason".into(), for_client(s, allow_build).into());
            }
            Value::Object(o2)
        })
        .collect();
    let mut out = report.clone();
    out.insert("checks".into(), Value::Array(mapped));
    out
}

/// JavaScript's `${value}` of a JSON value (`undefined` for a missing one).
fn js_str(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "null".into(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| js_str(Some(x)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
        Some(other) => other.to_string(),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(_) => true,
    }
}

fn candidates_text(j: &Json) -> String {
    let list: &[Value] = j
        .get("candidates")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    list.iter()
        .take(10)
        .map(|c| {
            let empty = Map::new();
            let o = as_object(c).unwrap_or(&empty);
            let id = if truthy(o.get("doi")) {
                format!("doi {}", js_str(o.get("doi")))
            } else if truthy(o.get("arxivId")) {
                format!("arXiv:{}", js_str(o.get("arxivId")))
            } else {
                format!("{}, no DOI", js_str(o.get("source")))
            };
            let author = match o.get("authors") {
                Some(Value::Array(a)) => js_str(a.first()),
                _ => "unknown author".into(),
            };
            let year = if truthy(o.get("year")) {
                format!(", {}", js_str(o.get("year")))
            } else {
                String::new()
            };
            format!(
                "  - {} ({author}{year}) \u{2014} {id}",
                js_str(o.get("title"))
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A JSON result as text (for every client) and as structuredContent (for those that read it).
fn json_result(value: &Value, wrap: Option<&str>) -> ToolOutput {
    let mut m = Map::new();
    m.insert(
        "content".into(),
        Value::Array(vec![text(&value.to_string())]),
    );
    let structured = match wrap {
        Some(w) => {
            let mut s = Map::new();
            s.insert(w.into(), value.clone());
            Some(s)
        }
        None => as_object(value).cloned(),
    };
    if let Some(s) = structured {
        m.insert("structuredContent".into(), Value::Object(s));
    }
    m
}

fn str_arg<'v>(args: &'v Json, name: &str) -> Option<&'v str> {
    args.get(name).and_then(Value::as_str)
}

fn non_empty<'v>(args: &'v Json, name: &str) -> Option<&'v str> {
    str_arg(args, name).filter(|s| !s.is_empty())
}

const IMAGE_MAX_COUNT: usize = 5;
const IMAGE_MAX_BYTES: usize = 600_000;
const IMAGE_TOTAL_BYTES: usize = 1_800_000;
const PAGES_MAX: usize = 20;

static PAGE_PNG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^page-[0-9]+\.png$").expect("static pattern"));

/// Reads a rendered page PNG, at most `limit` bytes; `None` when it is missing, odd or too big.
fn read_png(cwd: &str, file: &str, limit: usize) -> Option<Vec<u8>> {
    if !PAGE_PNG.is_match(&basename(file)) {
        return None;
    }
    let abs = inside_root(cwd, &resolve(cwd, file), "page image").ok()?;
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW);
    }
    let f = o.open(abs).ok()?;
    let mut buf = Vec::new();
    f.take(limit as u64 + 1).read_to_end(&mut buf).ok()?;
    (buf.len() <= limit).then_some(buf)
}

fn no_args() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn annotations(title: &str, read_only: bool, open_world: bool) -> Value {
    json!({
        "title": title,
        "readOnlyHint": read_only,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": open_world,
    })
}

fn usage_message(r: Result<String, CliError>) -> Result<String, String> {
    r.map_err(|e| match e {
        CliError::Usage(m) => m,
        CliError::Internal(m) => format!("internal error: {m}"),
    })
}

/// `--main` for a tool: the argument, checked to be a safe path inside the project.
fn main_arg(ctx: &ToolCtx, args: &Json) -> Result<Option<String>, ToolOutput> {
    let Some(main) = str_arg(args, "main") else {
        return Ok(None);
    };
    let checked =
        safe_rel_path(main, "main file").and_then(|m| inside_root(&ctx.cwd, &m, "Main file"));
    usage_message(checked.map(|_| String::new()))
        .map(|_| Some(main.to_string()))
        .map_err(|m| failure(&m))
}

#[allow(clippy::too_many_lines, clippy::cast_sign_loss)]
pub fn create_tools(ctx: &ToolCtx) -> Vec<ToolDef<'_>> {
    let allow_build = ctx.allow_build;
    let message = move |r: &CliRun, what: &str| cli_message(r, what, allow_build);
    let main_desc =
        "Main .tex file, relative to the project. Default: from overfull.yml or detected.";
    let ids: Vec<Value> = CHECK_IDS.iter().map(|c| (*c).into()).collect();

    let check = ToolDef {
        name: "check".into(),
        title: "Check the document".into(),
        description: format!(
            "Checks the built LaTeX document (log, PDF, references, accessibility, venue rules) and returns the same report as `overfull check --json`, with at most maxProblems problems of each rule: the `cursor` of an `omitted` entry pages through the rest. {}",
            if allow_build {
                "It does not build: call build first after changing the sources."
            } else {
                "It does not build, and this server cannot: a person must build the document first, or start the server with --allow-build. Without a build, only references are checked."
            }
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "checks": {
                    "type": "array",
                    "items": { "type": "string", "enum": ids },
                    "maxItems": CHECK_IDS.len(),
                    "description": "Only run these checks. Default: all of them."
                },
                "profile": {
                    "type": "string",
                    "maxLength": 64,
                    "pattern": "^[A-Za-z0-9._-]+$",
                    "description": "Venue profile, for example generic, thesis, paper, arxiv or double-blind."
                },
                "offline": {
                    "type": "boolean",
                    "description": "Do not look references up online (default false)."
                },
                "main": { "type": "string", "maxLength": 260, "description": main_desc },
                "maxProblems": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 100_000,
                    "description": format!("At most this many problems of each rule (the first ones); each check's `omitted` counts the rest, and the status still counts all. Default {MCP_MAX_PROBLEMS}; 0 returns every problem.")
                },
                "cursor": {
                    "type": "string",
                    "maxLength": 200,
                    "pattern": "^[A-Za-z0-9_-]+$",
                    "description": "The `cursor` of an `omitted` entry, or `page.next`: returns the next problems of that rule (maxProblems of them) and counts the others. Pass the same other arguments."
                }
            },
            "additionalProperties": false
        }),
        output_schema: Some(report_output_schema()),
        annotations: annotations("Check the document", true, true),
        run: Box::new(move |args| {
            let mut argv: Vec<String> = vec!["check".into(), "--json".into()];
            if let Some(checks) = args.get("checks").and_then(Value::as_array)
                && !checks.is_empty()
            {
                let names: Vec<&str> = checks.iter().filter_map(Value::as_str).collect();
                argv.push(format!("--checks={}", names.join(",")));
            }
            if let Some(p) = non_empty(args, "profile") {
                argv.push(format!("--profile={p}"));
            }
            if args.get("offline") == Some(&Value::Bool(true)) {
                argv.push("--offline".into());
            }
            match main_arg(ctx, args) {
                Err(f) => return f,
                Ok(Some(m)) => argv.push(format!("--main={m}")),
                Ok(None) => {}
            }
            let max = args
                .get("maxProblems")
                .and_then(Value::as_f64)
                .map_or(MCP_MAX_PROBLEMS, |f| f.max(0.0) as u64);
            let cursor: Option<Cursor> = str_arg(args, "cursor").and_then(decode_cursor);
            if str_arg(args, "cursor").is_some() && cursor.is_none() {
                return failure(
                    "\"cursor\" is not one this server gave: pass an `omitted` entry's `cursor` or `page.next` unchanged.",
                );
            }
            // A page of one rule: all of its problems, cut to the page here.
            if let Some(c) = &cursor {
                argv.push(format!("--rule={}", c.rule));
            } else if max > 0 {
                argv.push(format!("--max-problems={max}"));
            }
            let r = cli(ctx, &argv);
            // Exit 1 is a report with failures: a result, not a tool error.
            if (r.code == 0 || r.code == 1)
                && let Some(report) = r.json.as_ref().and_then(as_object)
            {
                let client = report_for_client(report, allow_build);
                let page = match &cursor {
                    Some(c) => page_of(&client, c, max),
                    None => with_cursors(&client),
                };
                return json_result(&Value::Object(page), None);
            }
            failure(&message(&r, "check"))
        }),
    };

    let cite = ToolDef {
        name: "cite".into(),
        title: "Add a verified reference".into(),
        description: "Looks a DOI, arXiv id or title up in the reference indexes and appends a verified BibTeX entry to the project bibliography, or writes nothing with dryRun.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": 500,
                    "description": "A DOI, an arXiv id (arXiv:1706.03762) or a title."
                },
                "key": {
                    "type": "string",
                    "maxLength": 100,
                    "pattern": "^[A-Za-z0-9_:.+/-]+$",
                    "description": "Citation key to use instead of the generated one."
                },
                "author": {
                    "type": "string",
                    "maxLength": 100,
                    "description": "Disambiguates a title: an author surname."
                },
                "year": {
                    "type": "integer",
                    "minimum": 1000,
                    "maximum": 2999,
                    "description": "Disambiguates a title: the publication year."
                },
                "dryRun": {
                    "type": "boolean",
                    "description": "Show the entry without writing it (default false)."
                }
            },
            "required": ["query"],
            "additionalProperties": false
        }),
        output_schema: None,
        annotations: annotations("Add a verified reference", false, true),
        run: Box::new(move |args| {
            let mut argv: Vec<String> = vec!["cite".into(), "--json".into()];
            if let Some(k) = non_empty(args, "key") {
                argv.push(format!("--key={k}"));
            }
            if let Some(a) = non_empty(args, "author") {
                argv.push(format!("--author={a}"));
            }
            if let Some(y) = args.get("year").and_then(Value::as_f64) {
                argv.push(format!("--year={}", y as i64));
            }
            if args.get("dryRun") == Some(&Value::Bool(true)) {
                argv.push("--dry-run".into());
            }
            argv.push("--".into());
            argv.push(str_arg(args, "query").unwrap_or_default().to_string());
            let r = cli(ctx, &argv);
            let j = r.json.as_ref().and_then(as_object);
            if r.code == 0
                && let Some(j) = j
            {
                return json_result(&Value::Object(j.clone()), None);
            }
            if let Some(j) = j
                && j.get("ambiguous") == Some(&Value::Bool(true))
            {
                return failure(&format!(
                    "{} Nothing was added.\n{}\nCite the right one by DOI, or call cite again with author/year. If none is right, ask the author.",
                    message(&r, "cite"),
                    candidates_text(j)
                ));
            }
            failure(&message(&r, "cite"))
        }),
    };

    let fix_preview = ToolDef {
        name: "fix_preview".into(),
        title: "Preview mechanical fixes".into(),
        description: "Shows, as unified diffs, the mechanical fixes that `overfull fix` would make for the errors in the build log (today an unescaped & or _ in running text), and what has no mechanical fix. It writes nothing and this server cannot apply them: a person runs `overfull fix --apply`. It reads the last build log, so build first.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "main": { "type": "string", "maxLength": 260, "description": main_desc },
                "rule": {
                    "type": "string",
                    "maxLength": 100,
                    "pattern": "^[a-z0-9-]+$",
                    "description": "Only the problems of this rule id."
                }
            },
            "additionalProperties": false
        }),
        output_schema: None,
        annotations: annotations("Preview mechanical fixes", true, false),
        run: Box::new(move |args| {
            let mut argv: Vec<String> = vec!["fix".into(), "--json".into()];
            match main_arg(ctx, args) {
                Err(f) => return f,
                Ok(Some(m)) => argv.push(format!("--main={m}")),
                Ok(None) => {}
            }
            if let Some(r) = non_empty(args, "rule") {
                argv.push(format!("--rule={r}"));
            }
            let r = cli(ctx, &argv);
            // Exit 1 means errors remain: still a result.
            if (r.code == 0 || r.code == 1)
                && let Some(out) = r.json.as_ref().and_then(as_object)
                && !truthy(out.get("error"))
            {
                return json_result(&Value::Object(out.clone()), None);
            }
            failure(&message(&r, "fix_preview"))
        }),
    };

    let pack = ToolDef {
        name: "pack".into(),
        title: "Plan or write the source archive".into(),
        description: "Plans, or writes, the source archive for an arXiv or camera-ready upload: only the files the last build read, plus the generated .bbl, none of the build products, .git or files over 10 MB. Returns the result of `overfull pack --json`: the files, what was left out and why, and warnings. It writes only overfull-pack.tar.gz in the project (nothing with listOnly) and never changes the sources. It needs a build first, and does not compile the archive: a person runs `overfull pack --verify`.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "main": { "type": "string", "maxLength": 260, "description": main_desc },
                "stripComments": {
                    "type": "boolean",
                    "description": "Remove LaTeX comments from the archived .tex files (default false)."
                },
                "listOnly": {
                    "type": "boolean",
                    "description": "Only show the plan and write no archive (default false)."
                }
            },
            "additionalProperties": false
        }),
        output_schema: None,
        annotations: annotations("Plan or write the source archive", false, false),
        run: Box::new(move |args| {
            let mut argv: Vec<String> = vec!["pack".into(), "--json".into()];
            if args.get("stripComments") == Some(&Value::Bool(true)) {
                argv.push("--strip-comments".into());
            }
            if args.get("listOnly") == Some(&Value::Bool(true)) {
                argv.push("--list".into());
            }
            match main_arg(ctx, args) {
                Err(f) => return f,
                Ok(Some(m)) => argv.push(format!("--main={m}")),
                Ok(None) => {}
            }
            let r = cli(ctx, &argv);
            if r.code == 0
                && let Some(out) = r.json.as_ref().and_then(as_object)
                && !truthy(out.get("error"))
            {
                return json_result(&Value::Object(out.clone()), None);
            }
            failure(&message(&r, "pack"))
        }),
    };

    let explain = ToolDef {
        name: "explain".into(),
        title: "Explain a rule".into(),
        description: "Explains what a rule id means and how to fix it, or lists every rule id when no rule is given.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "rule": {
                    "type": "string",
                    "maxLength": 100,
                    "description": "A rule id from a check report. Omit it to list all rules."
                }
            },
            "additionalProperties": false
        }),
        output_schema: None,
        annotations: annotations("Explain a rule", true, false),
        run: Box::new(move |args| {
            let rule = str_arg(args, "rule").map(js_trim).filter(|r| !r.is_empty());
            let argv: Vec<String> = match rule {
                Some(r) => vec!["explain".into(), "--json".into(), "--".into(), r.to_string()],
                None => vec!["explain".into(), "--list".into(), "--json".into()],
            };
            let r = cli(ctx, &argv);
            let Some(j) = r.json.as_ref().filter(|_| r.code == 0) else {
                return failure(&message(&r, "explain"));
            };
            json_result(j, if rule.is_some() { None } else { Some("rules") })
        }),
    };

    let pages = ToolDef {
        name: "pages".into(),
        title: "Render PDF pages".into(),
        description: "Renders pages of the built PDF to PNG files inside the project and returns their paths, with the images themselves for up to five small pages.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "range": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": 100,
                    "description": format!("Pages to render: \"3\", \"2-5\", \"1,4,7\" or \"8-\" (at most {PAGES_MAX} pages).")
                }
            },
            "required": ["range"],
            "additionalProperties": false
        }),
        output_schema: None,
        annotations: annotations("Render PDF pages", false, false),
        run: Box::new(move |args| {
            let range = js_trim(str_arg(args, "range").unwrap_or_default()).to_string();
            match parse_range(&range, None) {
                Ok(wanted) if wanted.len() > PAGES_MAX => {
                    return failure(&format!(
                        "Too many pages: ask for at most {PAGES_MAX} at a time."
                    ));
                }
                Ok(_) => {}
                Err(CliError::Usage(m)) => return failure(&m),
                Err(CliError::Internal(m)) => return failure(&format!("internal error: {m}")),
            }
            let argv: Vec<String> = vec!["pages".into(), "--json".into(), "--".into(), range];
            let r = cli(ctx, &argv);
            let list = r
                .json
                .as_ref()
                .and_then(as_object)
                .and_then(|j| j.get("pages"))
                .and_then(Value::as_array);
            let Some(list) = list.filter(|_| r.code == 0) else {
                return failure(&message(&r, "pages"));
            };
            let mut images: Vec<Value> = Vec::new();
            let mut total = 0usize;
            let files: Vec<Value> = list
                .iter()
                .map(|p| {
                    let file = js_str(p.get("file"));
                    let mut entry = Map::new();
                    entry.insert("page".into(), p.get("page").cloned().unwrap_or(Value::Null));
                    entry.insert("file".into(), file.clone().into());
                    entry.insert("absolutePath".into(), resolve(&ctx.cwd, &file).into());
                    if images.len() >= IMAGE_MAX_COUNT {
                        entry.insert(
                            "image".into(),
                            "not included (at most 5 images per call)".into(),
                        );
                        return Value::Object(entry);
                    }
                    let limit = IMAGE_MAX_BYTES.min(IMAGE_TOTAL_BYTES - total);
                    let Some(png) = read_png(&ctx.cwd, &file, limit) else {
                        entry.insert(
                            "image".into(),
                            "not included (too large to send); open the file instead".into(),
                        );
                        return Value::Object(entry);
                    };
                    total += png.len();
                    images.push(json!({ "type": "image", "data": base64(&png), "mimeType": "image/png" }));
                    entry.insert("image".into(), "included".into());
                    Value::Object(entry)
                })
                .collect();
            let mut body = Map::new();
            body.insert("pages".into(), Value::Array(files));
            let mut content = vec![text(&Value::Object(body.clone()).to_string())];
            content.extend(images);
            let mut m = Map::new();
            m.insert("content".into(), Value::Array(content));
            m.insert("structuredContent".into(), Value::Object(body));
            m
        }),
    };

    let doctor = ToolDef {
        name: "doctor".into(),
        title: "Check the tools".into(),
        description: "Shows which tools Overfull can use on this machine (TeX, Docker, poppler, network) and whether overfull.yml is valid.".into(),
        input_schema: no_args(),
        output_schema: None,
        annotations: annotations("Check the tools", true, true),
        run: Box::new(move |_| {
            let r = cli(ctx, &["doctor".to_string(), "--json".to_string()]);
            // Exit 1 means "cannot build": still a report.
            if (r.code == 0 || r.code == 1)
                && let Some(j) = r.json.as_ref().filter(|j| j.is_object())
            {
                return json_result(j, None);
            }
            failure(&message(&r, "doctor"))
        }),
    };

    let build = ToolDef {
        name: "build".into(),
        title: "Build the document".into(),
        description: "Compiles the document with latexmk (local TeX Live, or the TeX Live Docker image) and returns the build report, the same as `overfull build --json`. Unchanged sources are not rebuilt unless force is true.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "main": { "type": "string", "maxLength": 260, "description": main_desc },
                "force": {
                    "type": "boolean",
                    "description": "Build even when no source changed (default false)."
                }
            },
            "additionalProperties": false
        }),
        output_schema: None,
        annotations: annotations("Build the document", false, true),
        run: Box::new(move |args| {
            let mut argv: Vec<String> = vec!["build".into(), "--json".into()];
            if args.get("force") == Some(&Value::Bool(true)) {
                argv.push("--force".into());
            }
            match main_arg(ctx, args) {
                Err(f) => return f,
                Ok(Some(m)) => {
                    argv.push("--".into());
                    argv.push(m);
                }
                Ok(None) => {}
            }
            let r = cli(ctx, &argv);
            // Exit 1 with a report is a build with errors: a result, not a tool error.
            if (r.code == 0 || r.code == 1)
                && let Some(report) = r.json.as_ref().and_then(as_object)
                && !truthy(report.get("error"))
            {
                return json_result(&Value::Object(report.clone()), None);
            }
            failure(&message(&r, "build"))
        }),
    };

    if allow_build {
        vec![
            build,
            check,
            cite,
            fix_preview,
            pack,
            explain,
            pages,
            doctor,
        ]
    } else {
        vec![check, cite, fix_preview, pack, explain, pages, doctor]
    }
}
