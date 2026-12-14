//! The POSIX flavour of Node's `path` module (`resolve`, `join`, `relative`, `dirname`,
//! `basename`, `isAbsolute`), on strings, so path messages match the TypeScript.

use std::cmp::Ordering;

/// `path.isAbsolute`.
#[must_use]
pub fn is_absolute(p: &str) -> bool {
    p.starts_with('/')
}

fn normalize_segments(path: &str, allow_above_root: bool) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|l| *l != "..") {
                    out.pop();
                } else if allow_above_root {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

/// `path.normalize`.
#[must_use]
pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let abs = is_absolute(path);
    let trailing = path.ends_with('/');
    let mut p = normalize_segments(path, !abs);
    if p.is_empty() {
        if abs {
            return "/".into();
        }
        return if trailing { "./".into() } else { ".".into() };
    }
    if trailing {
        p.push('/');
    }
    if abs { format!("/{p}") } else { p }
}

/// `path.join(a, b)`.
#[must_use]
pub fn join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => ".".into(),
        (true, false) => normalize(b),
        (false, true) => normalize(a),
        _ => normalize(&format!("{a}/{b}")),
    }
}

/// `path.resolve(base, path)`; a relative `base` is taken from the process's working folder.
#[must_use]
pub fn resolve(base: &str, path: &str) -> String {
    let mut parts: Vec<String> = vec![path.to_string(), base.to_string()];
    if !parts.iter().any(|p| is_absolute(p)) {
        parts.push(
            std::env::current_dir()
                .map_or_else(|_| "/".into(), |p| p.to_string_lossy().into_owned()),
        );
    }
    let mut joined = String::new();
    for p in &parts {
        if p.is_empty() {
            continue;
        }
        joined = if joined.is_empty() {
            p.clone()
        } else {
            format!("{p}/{joined}")
        };
        if is_absolute(p) {
            break;
        }
    }
    let n = normalize_segments(&joined, false);
    format!("/{n}")
}

/// `path.relative(from, to)`.
#[must_use]
pub fn relative(from: &str, to: &str) -> String {
    let (f, t) = (resolve(from, ""), resolve(to, ""));
    if f == t {
        return String::new();
    }
    let fs: Vec<&str> = f.split('/').filter(|s| !s.is_empty()).collect();
    let ts: Vec<&str> = t.split('/').filter(|s| !s.is_empty()).collect();
    let common = fs.iter().zip(&ts).take_while(|(a, b)| a == b).count();
    let mut out: Vec<&str> = vec![".."; fs.len() - common];
    out.extend(&ts[common..]);
    out.join("/")
}

/// `path.extname`.
#[must_use]
pub fn extname(p: &str) -> String {
    let base = basename(p);
    match base.rfind('.') {
        Some(i) if i > 0 && base != ".." => base[i..].to_string(),
        _ => String::new(),
    }
}

/// `path.dirname`.
#[must_use]
pub fn dirname(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".into();
    }
    match trimmed.rfind('/') {
        None => ".".into(),
        Some(i) => {
            let d = trimmed[..i].trim_end_matches('/');
            if d.is_empty() { "/".into() } else { d.into() }
        }
    }
}

/// `path.basename` (no extension handling).
#[must_use]
pub fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or("").to_string()
}

/// Compares strings the way JavaScript's `<` and default `sort` do: by UTF-16 code unit.
#[must_use]
pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_semantics() {
        assert_eq!(join("/a/b", "../c"), "/a/c");
        assert_eq!(join("a", "."), "a");
        assert_eq!(join(".", "x/"), "x/");
        assert_eq!(resolve("/a/b", "../c"), "/a/c");
        assert_eq!(resolve("/a/b", "/x/./y/"), "/x/y");
        assert_eq!(relative("/a/b", "/a/c/d"), "../c/d");
        assert_eq!(relative("/a", "/a"), "");
        assert_eq!(dirname("/a/b/"), "/a");
        assert_eq!(dirname("a"), ".");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(basename("/a/b.tex"), "b.tex");
        assert_eq!(normalize("../.."), "../..");
        assert_eq!(normalize("/.."), "/");
    }
}
