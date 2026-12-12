//! The parts of Node's `path` (POSIX flavor) the ported commands use.

/// `path.isAbsolute`.
#[must_use]
pub fn is_absolute(p: &str) -> bool {
    p.starts_with('/')
}

/// Resolves `.` and `..` segments and repeated slashes of an absolute or relative path
/// (`path.normalize` without the trailing slash handling; the result has none).
fn segments(p: &str, out: &mut Vec<String>) {
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s.to_string()),
        }
    }
}

/// `path.resolve(base, p)` for an absolute `base`.
#[must_use]
pub fn resolve(base: &str, p: &str) -> String {
    let mut out = Vec::new();
    if !is_absolute(p) {
        segments(base, &mut out);
    }
    segments(p, &mut out);
    format!("/{}", out.join("/"))
}

/// `path.dirname`.
#[must_use]
pub fn dirname(p: &str) -> String {
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() {
        return if p.starts_with('/') { "/" } else { "." }.to_string();
    }
    match trimmed.rfind('/') {
        None => ".".to_string(),
        Some(i) => {
            let head = trimmed[..i].trim_end_matches('/');
            if head.is_empty() {
                "/".to_string()
            } else {
                head.to_string()
            }
        }
    }
}

/// `path.basename`.
#[must_use]
pub fn basename(p: &str) -> String {
    let trimmed = p.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or_default().to_string()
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

/// `path.relative(from, to)` for absolute paths.
#[must_use]
pub fn relative(from: &str, to: &str) -> String {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    segments(from, &mut a);
    segments(to, &mut b);
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".to_string(); a.len() - common];
    parts.extend(b[common..].iter().cloned());
    parts.join("/")
}

/// `path.join` of already clean parts (no `..` beyond the start is resolved away).
#[must_use]
pub fn join(a: &str, b: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut up = 0usize;
    for s in a.split('/').chain(b.split('/')) {
        match s {
            "" | "." => {}
            ".." => {
                if out.pop().is_none() && !a.starts_with('/') {
                    up += 1;
                }
            }
            s => out.push(s.to_string()),
        }
    }
    let body = std::iter::repeat_n("..".to_string(), up)
        .chain(out)
        .collect::<Vec<_>>()
        .join("/");
    if a.starts_with('/') {
        format!("/{body}")
    } else if body.is_empty() {
        ".".to_string()
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_node() {
        assert_eq!(resolve("/a/b", "../c/./d"), "/a/c/d");
        assert_eq!(resolve("/a/b", "/x//y/"), "/x/y");
        assert_eq!(dirname("/a/b.bib"), "/a");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(dirname("a"), ".");
        assert_eq!(extname("/x/refs.BIB"), ".BIB");
        assert_eq!(extname("/x/.bib"), "");
        assert_eq!(extname("/x/a."), ".");
        assert_eq!(relative("/a/b", "/a/c/d"), "../c/d");
        assert_eq!(relative("/a/b", "/a/b"), "");
        assert_eq!(join("a", "b/../c"), "a/c");
        assert_eq!(join("..", "x"), "../x");
    }
}
