//! `cache.ts`: where reference lookups are cached, and the cache itself.

use overfull_model::sha256_hex;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

type Env = HashMap<String, String>;

/// `env.X || fallback`: an empty value counts as unset, as in JavaScript.
fn env_or<'a>(env: &'a Env, key: &str) -> Option<&'a str> {
    env.get(key).map(String::as_str).filter(|v| !v.is_empty())
}

fn join(base: &str, rest: &[&str]) -> String {
    let mut p = PathBuf::from(base);
    for r in rest {
        p.push(r);
    }
    p.to_string_lossy().into_owned()
}

/// The per-user cache directory: %LOCALAPPDATA%, $XDG_CACHE_HOME or ~/.cache, plus /overfull.
#[must_use]
pub fn user_cache_dir(env: &Env, windows: bool) -> String {
    let home = env_or(env, "HOME")
        .or_else(|| env_or(env, "USERPROFILE"))
        .unwrap_or("")
        .to_string();
    if windows {
        let base = env_or(env, "LOCALAPPDATA")
            .map_or_else(|| join(&home, &["AppData", "Local"]), str::to_string);
        return join(&base, &["overfull"]);
    }
    let base =
        env_or(env, "XDG_CACHE_HOME").map_or_else(|| join(&home, &[".cache"]), str::to_string);
    join(&base, &["overfull"])
}

/// Where the person running Overfull wants the reference cache: `project` only when they asked
/// for it (`--project-cache`, or `OVERFULL_REFS_CACHE=project`).
#[must_use]
pub fn refs_cache_mode(flag: bool, env: &Env) -> &'static str {
    if flag {
        return "project";
    }
    match env.get("OVERFULL_REFS_CACHE") {
        Some(v) if v.trim().eq_ignore_ascii_case("project") => "project",
        _ => "user",
    }
}

/// Where reference lookups for a project are cached: outside the project by default (keyed by
/// a hash of its root), in `.overfull/cache/refs.json` for mode `project`.
#[must_use]
pub fn refs_cache_path(root: &str, mode: &str, env: &Env, windows: bool) -> String {
    if mode == "project" {
        return join(root, &[".overfull", "cache", "refs.json"]);
    }
    let real = std::fs::canonicalize(root)
        .map_or_else(|_| root.to_string(), |p| p.to_string_lossy().into_owned());
    let key = &sha256_hex(&real)[..16];
    join(&user_cache_dir(env, windows), &[key, "refs.json"])
}

/// The first path component from `root` down to `file` (both included) that is a symlink.
#[must_use]
pub fn symlink_on_path(root: &str, file: &str) -> Option<String> {
    let rel = pathdiff(Path::new(root), Path::new(file));
    let mut p = PathBuf::from(root);
    for part in rel.components() {
        match part {
            Component::Normal(s) => p.push(s),
            Component::ParentDir => p.push(".."),
            _ => continue,
        }
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.file_type().is_symlink() => return Some(p.to_string_lossy().into_owned()),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    None
}

/// `path.relative(root, file)` for the two paths this module sees.
fn pathdiff(root: &Path, file: &Path) -> PathBuf {
    let r: Vec<_> = root.components().collect();
    let f: Vec<_> = file.components().collect();
    let common = r.iter().zip(&f).take_while(|(a, b)| a == b).count();
    let mut out = PathBuf::new();
    for _ in common..r.len() {
        out.push("..");
    }
    for c in &f[common..] {
        out.push(c.as_os_str());
    }
    out
}

/// What the reference checks need from a cache.
pub trait RefCache {
    fn get(&self, key: &str) -> Option<&Value>;
    fn set(&mut self, key: &str, value: Value);
    fn save(&mut self);
}

/// A cache that lives only for this run (fresh in CI).
#[derive(Debug, Default)]
pub struct MemoryCache {
    data: HashMap<String, Value>,
}

impl MemoryCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl RefCache for MemoryCache {
    fn get(&self, key: &str) -> Option<&Value> {
        self.data.get(key)
    }
    fn set(&mut self, key: &str, value: Value) {
        self.data.insert(key.to_string(), value);
    }
    fn save(&mut self) {}
}

/// Entries older than the longest lifetime (30 days for a record) are dropped on save.
const PRUNE_AFTER_MS: f64 = 30.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// Newest `cachedAt` of a stored value (a number, or a per-source map for title searches).
fn stored_at(value: &Value) -> Option<f64> {
    let at = value.as_object()?.get("cachedAt")?;
    match at {
        Value::Number(n) => n.as_f64(),
        Value::Object(m) => m
            .values()
            .filter_map(Value::as_f64)
            .fold(None, |acc, t| Some(acc.map_or(t, |a: f64| a.max(t)))),
        _ => None,
    }
}

/// A JSON-file-backed cache. Call `save()` once at the end; failures to save are ignored.
pub struct FileCache {
    path: String,
    data: Map<String, Value>,
    dirty: bool,
    now_ms: Box<dyn Fn() -> f64>,
}

impl std::fmt::Debug for FileCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileCache")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl FileCache {
    #[must_use]
    pub fn new(path: &str) -> Self {
        Self::with_clock(path, Box::new(now_ms))
    }

    #[must_use]
    pub fn with_clock(path: &str, now_ms: Box<dyn Fn() -> f64>) -> Self {
        let data = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
        Self {
            path: path.to_string(),
            data,
            dirty: false,
            now_ms,
        }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

impl RefCache for FileCache {
    fn get(&self, key: &str) -> Option<&Value> {
        self.data.get(key)
    }

    fn set(&mut self, key: &str, value: Value) {
        self.data.insert(key.to_string(), value);
        self.dirty = true;
    }

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let now = (self.now_ms)();
        let stale: Vec<String> = self
            .data
            .iter()
            .filter(|(_, v)| stored_at(v).is_some_and(|at| now - at > PRUNE_AFTER_MS))
            .map(|(k, _)| k.clone())
            .collect();
        for k in stale {
            self.data.shift_remove(&k);
        }
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        if self.data.serialize(&mut ser).is_err() {
            return;
        }
        buf.push(b'\n');
        if let Some(dir) = Path::new(&self.path).parent()
            && std::fs::create_dir_all(dir).is_err()
        {
            return;
        }
        // A read-only checkout must not fail the check.
        if std::fs::write(&self.path, buf).is_ok() {
            self.dirty = false;
        }
    }
}
