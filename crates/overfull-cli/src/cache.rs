//! `cache.ts`: where reference lookups are cached, and the cache stores.

use crate::jspath::join;
use crate::tools::{Env, Platform};
use overfull_model::sha256_hex;
use serde_json::{Map, Value};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// `path.join` of the host (POSIX here), whatever platform's directories are being named.
fn join_for(parts: &[&str]) -> String {
    parts.iter().fold(String::new(), |acc, p| {
        if acc.is_empty() {
            join(p, "")
        } else {
            join(&acc, p)
        }
    })
}

fn non_empty<'a>(env: &'a Env, key: &str) -> Option<&'a str> {
    env.get(key).map(String::as_str).filter(|v| !v.is_empty())
}

/// The per-user cache directory: %LOCALAPPDATA%, `$XDG_CACHE_HOME` or ~/.cache, plus /overfull.
#[must_use]
pub fn user_cache_dir(env: &Env, platform: Platform) -> String {
    let home = non_empty(env, "HOME")
        .or_else(|| non_empty(env, "USERPROFILE"))
        .map_or_else(
            || {
                std::env::home_dir()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            },
            str::to_string,
        );
    if platform == Platform::Win32 {
        let base = non_empty(env, "LOCALAPPDATA")
            .map_or_else(|| join_for(&[&home, "AppData", "Local"]), str::to_string);
        return join_for(&[&base, "overfull"]);
    }
    let base = non_empty(env, "XDG_CACHE_HOME")
        .map_or_else(|| join_for(&[&home, ".cache"]), str::to_string);
    join_for(&[&base, "overfull"])
}

/// Where the person running Overfull wants the reference cache: `project` only when they asked
/// for it (`--project-cache`, or `OVERFULL_REFS_CACHE=project`). The project's own overfull.yml
/// cannot choose it.
#[must_use]
pub fn refs_cache_mode(flag: bool, env: &Env) -> &'static str {
    if flag {
        return "project";
    }
    let v = env
        .get("OVERFULL_REFS_CACHE")
        .map(|v| crate::text::js_trim(v).to_lowercase());
    if v.as_deref() == Some("project") {
        "project"
    } else {
        "user"
    }
}

/// Where reference lookups for a project are cached. By default outside the project (keyed by a
/// hash of its root), so a cache committed to a repository cannot mark references as verified.
#[must_use]
pub fn refs_cache_path(root: &str, mode: &str, env: &Env) -> String {
    if mode == "project" {
        return join(&join(&join(root, ".overfull"), "cache"), "refs.json");
    }
    let real = fs::canonicalize(root)
        .map_or_else(|_| root.to_string(), |p| p.to_string_lossy().into_owned());
    let key = &sha256_hex(&real)[..16];
    join(
        &join(&user_cache_dir(env, Platform::current()), key),
        "refs.json",
    )
}

/// The first path component from `root` down to `file` (both included) that is a symlink, or
/// `None`. A cache reached through a symlink may be a file the repository controls.
#[must_use]
pub fn symlink_on_path(root: &str, file: &str) -> Option<String> {
    let rel = crate::jspath::relative(root, file);
    let mut p = root.to_string();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p = join(&p, part);
        match fs::symlink_metadata(&p) {
            Ok(m) if m.file_type().is_symlink() => return Some(p),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    None
}

/// Any key/value store for reference lookups; values are JSON.
pub trait RefCache {
    fn get(&self, key: &str) -> Option<Value>;
    fn set(&mut self, key: &str, value: Value);
    fn save(&mut self);
}

/// A cache that lives only for this run (fresh in CI).
#[derive(Debug, Default)]
pub struct MemoryCache {
    data: Map<String, Value>,
}

impl RefCache for MemoryCache {
    fn get(&self, key: &str) -> Option<Value> {
        self.data.get(key).cloned()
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
        Value::Object(o) => o
            .values()
            .filter_map(Value::as_f64)
            .fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.max(t)))),
        _ => None,
    }
}

/// A JSON-file-backed cache. Call `save()` once at the end; failures to save are ignored.
#[derive(Debug)]
pub struct FileCache {
    path: String,
    data: Map<String, Value>,
    dirty: bool,
}

impl FileCache {
    #[must_use]
    pub fn new(path: &str) -> FileCache {
        let data = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| match v {
                Value::Object(o) => Some(o),
                _ => None,
            })
            .unwrap_or_default();
        FileCache {
            path: path.to_string(),
            data,
            dirty: false,
        }
    }
}

impl RefCache for FileCache {
    fn get(&self, key: &str) -> Option<Value> {
        self.data.get(key).cloned()
    }

    fn set(&mut self, key: &str, value: Value) {
        self.data.insert(key.to_string(), value);
        self.dirty = true;
    }

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_millis() as f64);
        self.data
            .retain(|_, v| stored_at(v).is_none_or(|at| now - at <= PRUNE_AFTER_MS));
        if let Some(dir) = Path::new(&self.path).parent()
            && fs::create_dir_all(dir).is_err()
        {
            return;
        }
        let text = format!("{}\n", json_indent1(&Value::Object(self.data.clone())));
        if fs::write(&self.path, text).is_ok() {
            self.dirty = false;
        }
    }
}

/// `JSON.stringify(value, null, 1)`.
fn json_indent1(v: &Value) -> String {
    use serde::Serialize;
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    v.serialize(&mut ser).expect("a JSON value");
    String::from_utf8(buf).expect("JSON is UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_dirs() {
        let env: Env = [("HOME".to_string(), "/home/u".to_string())].into();
        assert_eq!(
            user_cache_dir(&env, Platform::Posix),
            "/home/u/.cache/overfull"
        );
        let env: Env = [
            ("HOME".to_string(), "/home/u".to_string()),
            ("XDG_CACHE_HOME".to_string(), "/x".to_string()),
        ]
        .into();
        assert_eq!(user_cache_dir(&env, Platform::Posix), "/x/overfull");
        assert_eq!(refs_cache_mode(false, &env), "user");
        assert_eq!(
            refs_cache_path("/p", "project", &env),
            "/p/.overfull/cache/refs.json"
        );
    }

    #[test]
    fn file_cache_round_trips_and_prunes() {
        let dir = std::env::temp_dir().join(format!("overfull-cache-{}", std::process::id()));
        let path = dir.join("sub/refs.json").to_string_lossy().into_owned();
        let mut c = FileCache::new(&path);
        c.set("a", serde_json::json!({ "x": 1, "cachedAt": 1 }));
        c.set("b", serde_json::json!({ "x": 2 }));
        c.save();
        let c = FileCache::new(&path);
        assert!(c.get("a").is_none(), "an old entry is dropped");
        assert_eq!(c.get("b"), Some(serde_json::json!({ "x": 2 })));
        let _ = fs::remove_dir_all(dir);
    }
}
