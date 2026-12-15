//! The POSIX flavour of Node's `path` module (`resolve`, `join`, `relative`, `dirname`,
//! `basename`, `isAbsolute`), on strings, so path messages match the TypeScript.

use std::cmp::Ordering;

/// Windows: `\` is a separator, and `D:/...` is an absolute path (a drive root). Everywhere else
/// paths are plain POSIX strings.
const WIN: bool = cfg!(windows);

fn prep(p: &str, win: bool) -> String {
    if win {
        p.replace('\\', "/")
    } else {
        p.to_string()
    }
}

/// `D:` at the start of an already slash-normalized path.
fn drive_of(p: &str, win: bool) -> Option<&str> {
    let b = p.as_bytes();
    (win && b.len() >= 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b.len() == 2 || b[2] == b'/'))
        .then(|| &p[..2])
}

fn is_absolute_w(p: &str, win: bool) -> bool {
    let p = prep(p, win);
    p.starts_with('/') || drive_of(&p, win).is_some_and(|_| p.len() > 2)
}

/// `path.isAbsolute`.
#[must_use]
pub fn is_absolute(p: &str) -> bool {
    is_absolute_w(p, WIN)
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

fn normalize_w(path: &str, win: bool) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let path = prep(path, win);
    let trailing = path.ends_with('/');
    if let Some(d) = drive_of(&path, win).filter(|_| path.len() > 2) {
        let mut p = normalize_segments(&path[2..], false);
        if trailing && !p.is_empty() {
            p.push('/');
        }
        return format!("{d}/{p}");
    }
    let abs = path.starts_with('/');
    let mut p = normalize_segments(&path, !abs);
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

/// `path.normalize`.
#[must_use]
pub fn normalize(path: &str) -> String {
    normalize_w(path, WIN)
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

fn resolve_w(base: &str, path: &str, win: bool) -> String {
    let mut parts: Vec<String> = vec![prep(path, win), prep(base, win)];
    if !parts.iter().any(|p| is_absolute_w(p, win)) {
        parts.push(prep(
            &std::env::current_dir()
                .map_or_else(|_| "/".into(), |p| p.to_string_lossy().into_owned()),
            win,
        ));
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
        if is_absolute_w(p, win) {
            break;
        }
    }
    if let Some(d) = drive_of(&joined, win) {
        let n = normalize_segments(&joined[2..], false);
        return format!("{d}/{n}");
    }
    let n = normalize_segments(&joined, false);
    format!("/{n}")
}

/// `path.resolve(base, path)`; a relative `base` is taken from the process's working folder.
#[must_use]
pub fn resolve(base: &str, path: &str) -> String {
    resolve_w(base, path, WIN)
}

fn relative_w(from: &str, to: &str, win: bool) -> String {
    let (f, t) = (resolve_w(from, "", win), resolve_w(to, "", win));
    if f == t {
        return String::new();
    }
    if let (Some(a), Some(b)) = (drive_of(&f, win), drive_of(&t, win))
        && !a.eq_ignore_ascii_case(b)
    {
        return t;
    }
    let fs: Vec<&str> = f.split('/').filter(|s| !s.is_empty()).collect();
    let ts: Vec<&str> = t.split('/').filter(|s| !s.is_empty()).collect();
    let same =
        |a: &&str, b: &&str| a == b || (win && a.eq_ignore_ascii_case(b) && a.ends_with(':'));
    let common = fs.iter().zip(&ts).take_while(|(a, b)| same(a, b)).count();
    let mut out: Vec<&str> = vec![".."; fs.len() - common];
    out.extend(&ts[common..]);
    out.join("/")
}

/// `path.relative(from, to)`.
#[must_use]
pub fn relative(from: &str, to: &str) -> String {
    relative_w(from, to, WIN)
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

fn dirname_w(path: &str, win: bool) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let path = prep(path, win);
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".into();
    }
    if drive_of(trimmed, win).is_some() && trimmed.len() == 2 {
        return format!("{trimmed}/");
    }
    match trimmed.rfind('/') {
        None => ".".into(),
        Some(i) => {
            let d = trimmed[..i].trim_end_matches('/');
            if d.is_empty() {
                "/".into()
            } else if drive_of(d, win).is_some() && d.len() == 2 {
                format!("{d}/")
            } else {
                d.into()
            }
        }
    }
}

/// `path.dirname`.
#[must_use]
pub fn dirname(path: &str) -> String {
    dirname_w(path, WIN)
}

fn basename_w(path: &str, win: bool) -> String {
    let path = prep(path, win);
    let trimmed = path.trim_end_matches('/');
    if drive_of(trimmed, win).is_some() && trimmed.len() == 2 {
        return String::new();
    }
    trimmed.rsplit('/').next().unwrap_or("").to_string()
}

/// `path.basename` (no extension handling).
#[must_use]
pub fn basename(path: &str) -> String {
    basename_w(path, WIN)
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

    #[test]
    fn windows_drive_paths() {
        let w = true;
        assert!(is_absolute_w(r"D:\a\_temp/x", w));
        assert!(is_absolute_w("c:/x", w));
        assert!(!is_absolute_w("D:", w));
        assert!(!is_absolute_w("a/b", w));
        assert!(!is_absolute_w("D:/x", false));
        assert_eq!(
            resolve_w(r"D:\a\proj", r"D:\a\_temp/sea-paper", w),
            "D:/a/_temp/sea-paper"
        );
        assert_eq!(
            resolve_w(r"D:\a\proj", r"sections\m.tex", w),
            "D:/a/proj/sections/m.tex"
        );
        assert_eq!(resolve_w("D:/a/proj", "../../..", w), "D:/");
        assert_eq!(normalize_w(r"D:\a\b\..\c/", w), "D:/a/c/");
        assert_eq!(relative_w(r"D:\a\proj", r"D:\a\proj\x\y.tex", w), "x/y.tex");
        assert_eq!(relative_w("D:/a/proj", "D:/a/_temp/s", w), "../_temp/s");
        assert_eq!(relative_w("D:/a", "E:/a/b", w), "E:/a/b");
        assert_eq!(dirname_w(r"D:\a\b.tex", w), "D:/a");
        assert_eq!(dirname_w("D:/a", w), "D:/");
        assert_eq!(basename_w(r"D:\a\b.tex", w), "b.tex");
        assert_eq!(basename_w("D:/", w), "");
    }
}
