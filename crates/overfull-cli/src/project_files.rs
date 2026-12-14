//! The file-reading parts of `config.ts` and `project.ts` that need no YAML: the `.latexmkrc`
//! directories, main-file detection and bibliography discovery. JavaScript's `\s`, `trim()`,
//! multi-line `^`/`$` and UTF-16 sort order are spelled out.

use fancy_regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::sync::LazyLock;

/// JavaScript's `\s` (also what `trim()` removes).
const JS_WS: &str = r"\t\n\x0B\x0C\r \u{00A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";
const NL: &str = r"\n\r\u{2028}\u{2029}";

/// `str.trim()` of JavaScript.
#[must_use]
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| {
        matches!(
            c,
            '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    })
}

/// Sorts like JavaScript's default `sort()`: by UTF-16 code units.
pub fn sort_utf16(v: &mut [String]) {
    v.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}

fn read_lossy(path: &str) -> Option<String> {
    fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("regex")
}

/// `text.replace(/(^|[^\\X])Cmark.*$/gm, '$1')`: a comment from `mark` to the end of the line,
/// unless the character before is a backslash (or one of `extra`).
fn strip_line_comment(text: &str, mark: char, extra: &str) -> String {
    let p = format!(r"((?<![^{NL}])|[^\\{extra}]){mark}[^{NL}]*(?=[{NL}]|\z)");
    re(&p).replace_all(text, "${1}").into_owned()
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LatexmkrcDirs {
    pub out_dir: Option<String>,
    pub aux_dir: Option<String>,
    pub jobname: Option<String>,
}

static RC_OUT: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"\$out_dir[{JS_WS}]*=[{JS_WS}]*['"]([^'"]+)['"]"#
    ))
});
static RC_AUX: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"\$aux_dir[{JS_WS}]*=[{JS_WS}]*['"]([^'"]+)['"]"#
    ))
});
static RC_JOB: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"\$jobname[{JS_WS}]*=[{JS_WS}]*['"]([^'"]+)['"]"#
    ))
});

fn first_group(r: &Regex, text: &str) -> Option<String> {
    r.captures(text)
        .ok()
        .flatten()
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// `$out_dir` / `$aux_dir` / `$jobname` of the project's `.latexmkrc` (a simple assignment only).
#[must_use]
pub fn latexmkrc_dirs(root: &str) -> LatexmkrcDirs {
    let mut out = LatexmkrcDirs::default();
    for name in [".latexmkrc", "latexmkrc"] {
        let p = format!("{root}/{name}");
        if !std::path::Path::new(&p).exists() {
            continue;
        }
        let Some(raw) = read_lossy(&p) else { break };
        let text = strip_line_comment(&raw, '#', "$");
        let plain = |d: &Option<String>| {
            d.as_deref().is_some_and(|d| {
                !d.is_empty()
                    && d.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
                    && !d.starts_with('/')
                    && !d.starts_with('-')
                    && !d.split('/').any(|s| s == "..")
            })
        };
        let o = first_group(&RC_OUT, &text);
        let a = first_group(&RC_AUX, &text);
        if plain(&o) {
            out.out_dir = o;
        }
        if plain(&a) {
            out.aux_dir = a;
        }
        if let Some(j) = first_group(&RC_JOB, &text)
            && !j.is_empty()
            && j.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            && !j.starts_with('-')
        {
            out.jobname = Some(j);
        }
        break;
    }
    out
}

/// Largest `.tex` file read for main-file detection.
pub const MAX_TEX_BYTES: u64 = 20 * 1024 * 1024;

/// latexdiff output (`main-diff1a2b3c4.tex`) and Overfull's own diff files are not the paper.
#[must_use]
pub fn is_diff_artifact(path: &str) -> bool {
    static DIFF: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)-diff[0-9a-f]{4,40}\.tex\z"));
    let name = path.rsplit('/').next().unwrap_or(path);
    name.starts_with("overfull-diff") || DIFF.is_match(name).unwrap_or(false)
}

fn has_tex_ext(name: &str) -> bool {
    name.len() >= 4
        && name.is_char_boundary(name.len() - 4)
        && name[name.len() - 4..].eq_ignore_ascii_case(".tex")
}

fn is_regular(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file())
}

fn read_dir_names(dir: &str) -> Option<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    sort_utf16(&mut names);
    Some(names)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MainDetection {
    pub main: Option<String>,
    /// `main.tex`, `only document` or `matching build output`.
    pub how: Option<&'static str>,
    pub candidates: Vec<String>,
}

fn has_documentclass(text: &str) -> bool {
    static DC: LazyLock<Regex> = LazyLock::new(|| re(r"\\documentclass(?![A-Za-z0-9_])"));
    DC.is_match(&strip_line_comment(text, '%', ""))
        .unwrap_or(false)
}

/// Finds the main file when nothing names it: `main.tex`, else the root-level `.tex` files with
/// an uncommented `\documentclass`; several are told apart by a matching `.log` or `.pdf`.
#[must_use]
pub fn detect_main(root: &str, output_dirs: &[String]) -> MainDetection {
    if is_regular(&format!("{root}/main.tex")) {
        return MainDetection {
            main: Some("main.tex".into()),
            how: Some("main.tex"),
            candidates: vec![],
        };
    }
    let Some(names) = read_dir_names(root) else {
        return MainDetection::default();
    };
    let mut candidates = Vec::new();
    for name in names {
        if !has_tex_ext(&name) || is_diff_artifact(&name) {
            continue;
        }
        let abs = format!("{root}/{name}");
        let Ok(meta) = fs::metadata(&abs) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_TEX_BYTES {
            continue;
        }
        if read_lossy(&abs).is_some_and(|t| has_documentclass(&t)) {
            candidates.push(name);
        }
    }
    if candidates.len() == 1 {
        return MainDetection {
            main: Some(candidates[0].clone()),
            how: Some("only document"),
            candidates,
        };
    }
    if candidates.len() > 1 {
        let built: Vec<&String> = candidates
            .iter()
            .filter(|c| {
                let stem = &c[..c.len() - 4];
                output_dirs.iter().any(|d| {
                    ["log", "pdf"]
                        .iter()
                        .any(|ext| is_regular(&format!("{root}/{d}/{stem}.{ext}")))
                })
            })
            .collect();
        if built.len() == 1 {
            return MainDetection {
                main: Some(built[0].clone()),
                how: Some("matching build output"),
                candidates,
            };
        }
    }
    MainDetection {
        main: None,
        how: None,
        candidates,
    }
}

/// The usage error text for several possible main files.
#[must_use]
pub fn ambiguous_main_message(candidates: &[String]) -> String {
    let first = candidates.first().map_or("paper.tex", String::as_str);
    format!(
        "More than one .tex file here has a \\documentclass: {}.\nSay which is the main file: `overfull check --main {first}`, or set `main: {first}` in overfull.yml.",
        candidates.join(", ")
    )
}

/// Node's `path.posix.join(a, b)` for two non-empty parts.
#[must_use]
pub fn posix_join(a: &str, b: &str) -> String {
    let joined = format!("{a}/{b}");
    let abs = joined.starts_with('/');
    let trailing = joined.ends_with('/');
    let mut out: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|l| *l != "..") {
                    out.pop();
                } else if !abs {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    let mut p = out.join("/");
    if p.is_empty() && !abs {
        p = ".".into();
    }
    if !p.is_empty() && trailing && p != "/" {
        p.push('/');
    }
    if abs { format!("/{p}") } else { p }
}

fn posix_dirname(p: &str) -> String {
    match p.rfind('/') {
        None => ".".into(),
        Some(i) => {
            let d = p[..i].trim_end_matches('/');
            if d.is_empty() {
                "/".into()
            } else {
                d.to_string()
            }
        }
    }
}

/// Bibliography files named in the main file, or every `*.bib` in the root.
#[must_use]
pub fn discover_bib(root: &str, main: &str) -> Vec<String> {
    static ADD: LazyLock<Regex> =
        LazyLock::new(|| re(r"\\addbibresource(?:\[[^\]]*\])?\{([^}]+)\}"));
    static BIB: LazyLock<Regex> = LazyLock::new(|| re(r"\\bibliography\{([^}]+)\}"));
    let main_path = format!("{root}/{main}");
    if std::path::Path::new(&main_path).exists()
        && let Some(raw) = read_lossy(&main_path)
    {
        let src = strip_line_comment(&raw, '%', "");
        let mut found: Vec<String> = Vec::new();
        for m in ADD.captures_iter(&src).flatten() {
            found.push(js_trim(&m[1]).to_string());
        }
        for m in BIB.captures_iter(&src).flatten() {
            for b in m[1].split(',') {
                let name = js_trim(b);
                if !name.is_empty() {
                    found.push(if name.ends_with(".bib") {
                        name.to_string()
                    } else {
                        format!("{name}.bib")
                    });
                }
            }
        }
        let rel = posix_dirname(main);
        let mut seen = HashSet::new();
        let resolved: Vec<String> = found
            .into_iter()
            .map(|f| {
                if rel == "." || f.starts_with('/') {
                    f
                } else {
                    posix_join(&rel, &f)
                }
            })
            .filter(|f| seen.insert(f.clone()))
            .collect();
        if !resolved.is_empty() {
            return resolved;
        }
    }
    let mut v: Vec<String> = read_dir_names(root)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.ends_with(".bib"))
        .collect();
    sort_utf16(&mut v);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_and_trim() {
        assert_eq!(posix_join("a", "../b"), "b");
        assert_eq!(posix_join("a", "./x//y/"), "a/x/y/");
        assert_eq!(posix_join("a", "../../b"), "../b");
        assert_eq!(js_trim("\u{feff} x\u{a0}"), "x");
        assert!(is_diff_artifact("sub/main-diff1a2b3c4.tex"));
        assert!(!is_diff_artifact("main-diff12.tex"));
    }

    #[test]
    fn comments() {
        assert_eq!(strip_line_comment("a % b\nc \\% d", '%', ""), "a \nc \\% d");
    }
}
