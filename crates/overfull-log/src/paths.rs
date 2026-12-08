//! Path helpers for file names as TeX prints them, ported from `log/paths.ts`.

use crate::text::{WS, is_js_space};
use regex::Regex;
use std::sync::LazyLock;

/// Extensions TeX commonly opens, in the order the TypeScript alternation lists them.
const TEX_EXTENSIONS: [&str; 28] = [
    "tex", "ltx", "sty", "cls", "clo", "cfg", "def", "fd", "aux", "toc", "lof", "lot", "bbl",
    "out", "nav", "snm", "vrb", "ldf", "dfu", "lua", "bst", "tikz", "pgf", "mkii", "trsl", "dict",
    "xmpi", "ins",
];
// `dtx` and `tikzstyles` complete the list; kept apart to keep the array literal short.
const MORE_EXTENSIONS: [&str; 2] = ["dtx", "tikzstyles"];

fn all_extensions() -> impl Iterator<Item = &'static str> {
    TEX_EXTENSIONS.iter().chain(MORE_EXTENSIONS.iter()).copied()
}

static DISTRIBUTION_DIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|/)(?:texmf[A-Za-z0-9_-]*|\.texlive[0-9]*|texlive/[0-9]{4}|miktex[^/]*)/")
        .unwrap()
});
static MANY_SLASHES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/{2,}").unwrap());
static DOT_SLASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/(?:\./)+").unwrap());
static BARE_FILE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-][A-Za-z0-9_./-]*$").unwrap());
static PATH_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\.{1,2}/|/|~/|[A-Za-z]:[\\/])").unwrap());
static DRIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z]:/").unwrap());
static NOT_WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("[^{WS}]")).unwrap());

/// True when `name` ends in `.` and a known TeX extension (case-insensitive).
pub fn has_tex_extension(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    all_extensions().any(|ext| {
        lower
            .strip_suffix(ext)
            .is_some_and(|rest| rest.ends_with('.'))
    })
}

fn is_spaced_body_char(c: char) -> bool {
    !matches!(
        c,
        ':' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '\n' | '"'
    )
}

fn is_boundary(c: char) -> bool {
    is_js_space(c) || matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"')
}

/// The byte length of the path prefix (`./`, `../`, `/`, `~/`, `C:\`) at the start of `text`.
fn spaced_prefix(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    if text.starts_with("../") {
        Some(3)
    } else if text.starts_with("./") {
        Some(2)
    } else if text.starts_with('/') || text.starts_with("~/") {
        Some(if b[0] == b'/' { 1 } else { 2 })
    } else if b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'\\' | b'/')
    {
        Some(3)
    } else {
        None
    }
}

/// Every end (byte offset) at which the TypeScript `SPACED_PATH_SOURCE` can match at the
/// start of `text`, in the order its backtracking tries them: the shortest first.
///
/// A spaced path starts like a path and ends in a known TeX extension; it may contain spaces.
pub fn spaced_path_ends(text: &str) -> Vec<usize> {
    let mut ends = Vec::new();
    let Some(prefix) = spaced_prefix(text) else {
        return ends;
    };
    let mut pos = prefix;
    let mut taken = 0;
    loop {
        let rest = &text[pos..];
        if let Some(after_dot) = rest.strip_prefix('.') {
            let lower: String = after_dot
                .chars()
                .take(10)
                .collect::<String>()
                .to_ascii_lowercase();
            for ext in all_extensions() {
                if lower.starts_with(ext) {
                    ends.push(pos + 1 + ext.len());
                }
            }
        }
        let Some(c) = rest.chars().next() else { break };
        if taken >= 1024 || !is_spaced_body_char(c) {
            break;
        }
        pos += c.len_utf8();
        taken += 1;
    }
    ends
}

/// Length of a spaced path starting at `text[start]` followed by a delimiter, or 0.
pub fn spaced_path_length(text: &str, start: usize) -> usize {
    let tail = &text[start..];
    for end in spaced_path_ends(tail) {
        match tail[end..].chars().next() {
            None => return end,
            Some(c) if is_boundary(c) => return end,
            Some(_) => {}
        }
    }
    0
}

/// True when a path as printed in a log lies in the TeX distribution (`…/texmf-dist/…`).
pub fn is_distribution_path(path: &str) -> bool {
    DISTRIBUTION_DIR.is_match(&crate::text::trim(path).replace('\\', "/"))
}

pub fn basename(path: &str) -> &str {
    match path.rsplit('/').next() {
        Some(last) if !last.is_empty() => last,
        _ => path,
    }
}

/// Lower-case extension without the dot, or empty (`a.TEX` gives `tex`).
pub fn extension(path: &str) -> String {
    let name = basename(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot + 1..].to_lowercase(),
        _ => String::new(),
    }
}

fn clean_root(root: &str) -> String {
    let mut r = root.replace('\\', "/");
    while r.len() > 1 && r.ends_with('/') {
        r.pop();
    }
    r
}

/// True when `p` lies under `root`; Windows drive letters compare case-insensitively.
fn under_root(p: &str, root: &str) -> bool {
    if p.len() > root.len() && p.starts_with(root) && p.as_bytes()[root.len()] == b'/' {
        return true;
    }
    DRIVE.is_match(root)
        && DRIVE.is_match(p)
        && p.len() > root.len()
        && p.as_bytes()[root.len()] == b'/'
        && p.as_bytes()[..root.len()].eq_ignore_ascii_case(root.as_bytes())
}

/// Makes a path as printed in a log project-relative with forward slashes: strips `./`,
/// strips `root` when the path lies under it, and reduces files of the TeX distribution
/// (`…/texmf-dist/…/article.cls`) to their basename.
pub fn normalize_path(path: &str, root: Option<&str>) -> String {
    let mut p = crate::text::trim(path).replace('\\', "/");
    if p.len() >= 2 && p.starts_with('"') && p.ends_with('"') {
        p = p[1..p.len() - 1].to_string();
    }
    let r = root.map(clean_root).unwrap_or_default();
    if !r.is_empty() && under_root(&p, &r) {
        p = p[r.len() + 1..].to_string();
    } else if DISTRIBUTION_DIR.is_match(&p) {
        return basename(&p).to_string();
    }
    let p = MANY_SLASHES.replace_all(&p, "/");
    let mut p = DOT_SLASH.replace_all(&p, "/").into_owned();
    while let Some(rest) = p.strip_prefix("./") {
        p = rest.to_string();
    }
    p
}

/// True when `token` (the text right after a `(` in the log) is a file TeX opened.
pub fn is_file_token(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    if PATH_START.is_match(token) {
        return token.chars().count() > 2;
    }
    BARE_FILE.is_match(token) && has_tex_extension(token)
}

/// True when `text` has a character other than JavaScript whitespace.
pub fn has_non_space(text: &str) -> bool {
    NOT_WS.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize_path("./main.tex", None), "main.tex");
        assert_eq!(normalize_path("./a//b/./c.tex", None), "a/b/c.tex");
        assert_eq!(
            normalize_path("/usr/share/texmf-dist/tex/latex/base/article.cls", None),
            "article.cls"
        );
        assert_eq!(
            normalize_path("/work/proj/ch/a.tex", Some("/work/proj")),
            "ch/a.tex"
        );
        assert_eq!(
            normalize_path("C:\\Work\\p\\a.tex", Some("c:/work/p/")),
            "a.tex"
        );
    }

    #[test]
    fn recognises_file_tokens() {
        assert!(is_file_token("./main.tex"));
        assert!(is_file_token("article.cls"));
        assert!(!is_file_token("./"));
        assert!(!is_file_token("foo"));
        assert!(!is_file_token("Overfull"));
    }

    #[test]
    fn spaced_paths_stop_at_extension() {
        assert_eq!(
            spaced_path_length("./sub dir/intro.tex rest", 0),
            "./sub dir/intro.tex".len()
        );
        assert_eq!(spaced_path_length("./sub dir/intro.texx", 0), 0);
        assert_eq!(spaced_path_length("plain/path.tex", 0), 0);
    }
}
