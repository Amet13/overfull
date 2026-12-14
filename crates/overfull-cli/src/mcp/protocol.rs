//! `mcp/protocol.ts`: a small Model Context Protocol server core: JSON-RPC 2.0 message
//! handling, no I/O. The stdio loop is in `stdio.rs`, the tools in `tools.rs`.
//!
//! Two eras are spoken, as the specification's "dual-era" server: the modern (2026-07-28) one
//! without a handshake, where every request carries its protocol version in `_meta`, and the
//! legacy one (2025-11-25 and earlier) with `initialize` and `notifications/initialized`.

use super::slice_units;
use super::tools::{ToolDef, tool_list, validate_args};
use crate::guard::settings::js_normalize;
use serde_json::{Map, Value, json};

const MODERN_VERSIONS: [&str; 1] = ["2026-07-28"];
const LEGACY_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The newest legacy revision: what `initialize` falls back to for a version we do not know.
const LEGACY_LATEST: &str = LEGACY_VERSIONS[0];

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

#[derive(Debug)]
pub struct Errors {
    pub parse: i64,
    pub invalid_request: i64,
    pub method_not_found: i64,
    pub invalid_params: i64,
    pub internal: i64,
    pub unsupported_version: i64,
}

pub const ERR: Errors = Errors {
    parse: -32700,
    invalid_request: -32600,
    method_not_found: -32601,
    invalid_params: -32602,
    internal: -32603,
    unsupported_version: -32022,
};

type Json = Map<String, Value>;

/// What the server tells the client about itself; it differs with `--allow-build`.
#[must_use]
pub fn mcp_instructions(allow_build: bool) -> String {
    let build = if allow_build {
        "Call `build` after changing the sources, then `check` and fix what it reports"
    } else {
        "This server cannot build the document: a person must build it first (for example with overfull build or their editor), or start the server with --allow-build. Then run `check` and fix what it reports; if check says the log or PDF is missing, ask the person to build"
    };
    format!(
        "Overfull checks a LaTeX project before it is submitted. {build}. Add references only with `cite` (never write BibTeX by hand), look at pages with `pages`, and use `explain` for what a rule id means. Tools work on the project folder the server was started in."
    )
}

#[derive(Debug)]
pub struct Server<'a> {
    version: String,
    tools: Vec<ToolDef<'a>>,
    instructions: String,
    legacy_ready: bool,
}

fn reply(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn fail(id: &Value, code: i64, message: &str, data: Option<Value>) -> String {
    let mut e = Map::new();
    e.insert("code".into(), code.into());
    e.insert("message".into(), message.into());
    if let Some(d) = data {
        e.insert("data".into(), d);
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": Value::Object(e) }).to_string()
}

/// An integer id the way `JSON.parse` reads it: as a double.
#[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
fn rounded_id(id: &Value) -> Value {
    match id {
        Value::Number(n) if !n.is_f64() => match n.as_f64() {
            Some(f) if f < 0.0 && f > -9.0e18 => Value::from(f as i64),
            Some(f) if (0.0..1.8e19).contains(&f) => Value::from(f as u64),
            _ => id.clone(),
        },
        other => other.clone(),
    }
}

impl<'a> Server<'a> {
    #[must_use]
    pub fn new(version: &str, tools: Vec<ToolDef<'a>>, instructions: Option<String>) -> Self {
        Server {
            version: version.to_string(),
            tools,
            instructions: instructions.unwrap_or_else(|| mcp_instructions(false)),
            legacy_ready: false,
        }
    }

    fn server_info(&self) -> Value {
        json!({ "name": "overfull", "title": "Overfull", "version": self.version })
    }

    fn meta(&self) -> Value {
        let mut m = Map::new();
        m.insert(META_SERVER_INFO.into(), self.server_info());
        Value::Object(m)
    }

    /// Dispatches a request that is allowed to run (era already decided).
    fn dispatch(&self, id: &Value, method: &str, params: &Json, modern: bool) -> String {
        let done = |result: Json| -> String {
            if modern {
                let mut m = Map::new();
                m.insert("resultType".into(), "complete".into());
                for (k, v) in result {
                    m.insert(k, v);
                }
                m.insert("_meta".into(), self.meta());
                reply(id, Value::Object(m))
            } else {
                reply(id, Value::Object(result))
            }
        };
        match method {
            "ping" => done(Map::new()),
            "tools/list" => {
                let mut m = Map::new();
                m.insert("tools".into(), Value::Array(tool_list(&self.tools)));
                done(m)
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return fail(id, ERR.invalid_params, "tools/call needs a tool name", None);
                };
                let Some(tool) = self.tools.iter().find(|t| t.name == name) else {
                    return fail(
                        id,
                        ERR.invalid_params,
                        &format!("Unknown tool: {}", slice_units(name, 100)),
                        None,
                    );
                };
                let empty = Value::Object(Map::new());
                let args = match params.get("arguments") {
                    None | Some(Value::Null) => &empty,
                    Some(a) => a,
                };
                let Some(args) = args.as_object() else {
                    return fail(
                        id,
                        ERR.invalid_params,
                        "Tool arguments must be an object",
                        None,
                    );
                };
                if let Some(problem) = validate_args(&tool.input_schema, args) {
                    let mut m = Map::new();
                    m.insert(
                        "content".into(),
                        json!([{ "type": "text", "text": format!("Invalid arguments: {problem}") }]),
                    );
                    m.insert("isError".into(), true.into());
                    return done(m);
                }
                let out = (tool.run)(args);
                done(out)
            }
            _ => fail(
                id,
                ERR.method_not_found,
                &format!("Method not found: {}", slice_units(method, 100)),
                None,
            ),
        }
    }

    /// Handles one line. Returns the response line (no newline), or `None` for notifications.
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let null = Value::Null;
        let Ok(parsed) = serde_json::from_str::<Value>(line) else {
            return Some(fail(
                &null,
                ERR.parse,
                "Parse error: the message is not valid JSON",
                None,
            ));
        };
        let msg = js_normalize(parsed);
        let Some(msg) = msg
            .as_object()
            .filter(|m| m.get("jsonrpc") == Some(&json!("2.0")))
        else {
            return Some(fail(
                &null,
                ERR.invalid_request,
                "Invalid request: expected a JSON-RPC 2.0 object",
                None,
            ));
        };
        let has_id = msg.contains_key("id");
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            // A response from the client (we send no requests) is ignored; anything else is invalid.
            if has_id && (msg.contains_key("result") || msg.contains_key("error")) {
                return None;
            }
            return Some(fail(
                &null,
                ERR.invalid_request,
                "Invalid request: \"method\" must be a string",
                None,
            ));
        };
        if !has_id {
            // Notifications never get a reply; unknown ones are ignored.
            if method == "notifications/initialized" {
                self.legacy_ready = true;
            }
            return None;
        }
        // JSON.parse reads every number as a double.
        let id_value = rounded_id(&msg["id"]);
        let id = &id_value;
        if !id.is_string() && !id.is_number() {
            return Some(fail(
                &null,
                ERR.invalid_request,
                "Invalid request: \"id\" must be a string or a number",
                None,
            ));
        }
        let empty = Map::new();
        let params: &Json = match msg.get("params") {
            None => &empty,
            Some(Value::Object(o)) => o,
            Some(_) => {
                return Some(fail(
                    id,
                    ERR.invalid_params,
                    "Invalid params: expected an object",
                    None,
                ));
            }
        };
        let meta = params.get("_meta").and_then(Value::as_object);
        let requested = meta.and_then(|m| m.get(META_VERSION));
        if method == "initialize" {
            let Some(v) = params.get("protocolVersion").and_then(Value::as_str) else {
                return Some(fail(
                    id,
                    ERR.invalid_params,
                    "initialize needs params.protocolVersion (a string)",
                    None,
                ));
            };
            self.legacy_ready = true;
            let version = if LEGACY_VERSIONS.contains(&v) {
                v
            } else {
                LEGACY_LATEST
            };
            return Some(reply(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": self.server_info(),
                    "instructions": self.instructions,
                }),
            ));
        }
        if requested.is_some() || method == "server/discover" {
            // Modern era (or a discovery probe from a client that has not said which).
            if let Some(req) = requested {
                if !req.as_str().is_some_and(|r| MODERN_VERSIONS.contains(&r)) {
                    return Some(fail(
                        id,
                        ERR.unsupported_version,
                        "Unsupported protocol version",
                        Some(json!({ "supported": MODERN_VERSIONS, "requested": req })),
                    ));
                }
                if !meta
                    .and_then(|m| m.get(META_CAPABILITIES))
                    .is_some_and(Value::is_object)
                {
                    return Some(fail(
                        id,
                        ERR.invalid_params,
                        &format!("_meta[\"{META_CAPABILITIES}\"] is required"),
                        None,
                    ));
                }
            }
            if method == "server/discover" {
                return Some(reply(
                    id,
                    json!({
                        "resultType": "complete",
                        "supportedVersions": MODERN_VERSIONS,
                        "capabilities": { "tools": {} },
                        "instructions": self.instructions,
                        "_meta": self.meta(),
                    }),
                ));
            }
            return Some(self.dispatch(id, method, params, true));
        }
        if method == "ping" {
            return Some(reply(id, json!({})));
        }
        if !self.legacy_ready {
            return Some(fail(
                id,
                ERR.invalid_params,
                &format!(
                    "Not initialized: send \"initialize\" first, or put _meta[\"{META_VERSION}\"] (and \"{META_CAPABILITIES}\") on the request."
                ),
                None,
            ));
        }
        Some(self.dispatch(id, method, params, false))
    }
}
