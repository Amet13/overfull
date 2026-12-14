use overfull_cli::cache::{
    FileCache, MemoryCache, RefCache, refs_cache_mode, refs_cache_path, symlink_on_path,
    user_cache_dir,
};
use serde_json::json;
use std::collections::HashMap;

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

#[test]
fn user_cache_dir_follows_xdg_then_home() {
    assert_eq!(
        user_cache_dir(&env(&[("HOME", "/h")]), false),
        "/h/.cache/overfull"
    );
    assert_eq!(
        user_cache_dir(&env(&[("HOME", "/h"), ("XDG_CACHE_HOME", "/x")]), false),
        "/x/overfull"
    );
    assert_eq!(
        user_cache_dir(&env(&[("HOME", "/h"), ("XDG_CACHE_HOME", "")]), false),
        "/h/.cache/overfull"
    );
    assert_eq!(
        user_cache_dir(&env(&[("HOME", "/h"), ("LOCALAPPDATA", "/l")]), true),
        "/l/overfull"
    );
}

#[test]
fn cache_mode_only_from_flag_or_env() {
    assert_eq!(refs_cache_mode(true, &env(&[])), "project");
    assert_eq!(
        refs_cache_mode(false, &env(&[("OVERFULL_REFS_CACHE", " Project ")])),
        "project"
    );
    assert_eq!(
        refs_cache_mode(false, &env(&[("OVERFULL_REFS_CACHE", "user")])),
        "user"
    );
    assert_eq!(refs_cache_mode(false, &env(&[])), "user");
}

#[test]
fn cache_path_is_keyed_by_the_root_hash() {
    let e = env(&[("HOME", "/h")]);
    assert_eq!(
        refs_cache_path("/no/such/root", "project", &e, false),
        "/no/such/root/.overfull/cache/refs.json"
    );
    // sha256("/no/such/root") starts with the key (computed by the TypeScript: see gcc-fuzz).
    let p = refs_cache_path("/no/such/root", "user", &e, false);
    assert!(
        p.starts_with("/h/.cache/overfull/") && p.ends_with("/refs.json"),
        "{p}"
    );
    assert_eq!(
        p.len(),
        "/h/.cache/overfull/".len() + 16 + "/refs.json".len()
    );
}

#[test]
fn file_cache_prunes_old_entries_and_round_trips() {
    let dir = std::env::temp_dir().join(format!("overfull-cache-{}", std::process::id()));
    let path = dir.join("sub").join("refs.json");
    let p = path.to_string_lossy().into_owned();
    let day = 24.0 * 60.0 * 60.0 * 1000.0;
    let mut c = FileCache::with_clock(&p, Box::new(move || 100.0 * day));
    c.set("old", json!({"cachedAt": 10.0 * day, "v": 1}));
    c.set("new", json!({"cachedAt": 90.0 * day}));
    c.set("map", json!({"cachedAt": {"a": 1.0, "b": 95.0 * day}}));
    c.save();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.ends_with("}\n") && text.contains("\n \"new\""),
        "{text}"
    );
    let d = FileCache::with_clock(&p, Box::new(|| 0.0));
    assert!(d.get("old").is_none());
    assert!(d.get("new").is_some() && d.get("map").is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unreadable_cache_starts_empty_and_memory_cache_holds() {
    let c = FileCache::new("/definitely/not/here.json");
    assert!(c.get("x").is_none());
    let mut m = MemoryCache::new();
    m.set("k", json!(1));
    assert_eq!(m.get("k"), Some(&json!(1)));
}

#[cfg(unix)]
#[test]
fn finds_the_first_symlink_on_the_path() {
    let dir = std::env::temp_dir().join(format!("overfull-sym-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("real")).unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join(".overfull")).unwrap();
    let root = dir.to_string_lossy().into_owned();
    let file = dir
        .join(".overfull/cache/refs.json")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        symlink_on_path(&root, &file),
        Some(dir.join(".overfull").to_string_lossy().into_owned())
    );
    assert_eq!(
        symlink_on_path(&root, &dir.join("real/x").to_string_lossy()),
        None
    );
    std::fs::remove_dir_all(dir).unwrap();
}
