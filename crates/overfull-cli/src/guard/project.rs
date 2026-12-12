//! The small part of `config.ts` the guard needs: where the project is and which .bib files it
//! names. The full config layer (YAML, validation, main detection) is ported separately; until
//! it lands, `bib` is read from the top level of overfull.yml with a minimal reader, and the
//! main file is only used when `main:` is set there.

use crate::jspath::{dirname, is_absolute, join};
use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

const CONFIG_NAMES: [&str; 2] = ["overfull.yml", "overfull.yaml"];

/// The overfull.yml (or overfull.yaml) in `dir` or the nearest folder above it. The search
/// stops at the git root (a folder with `.git`) or the filesystem root.
#[must_use]
pub fn find_config_file(dir: &str) -> Option<String> {
    let mut d = crate::jspath::resolve(if is_absolute(dir) { "/" } else { "." }, dir);
    loop {
        for name in CONFIG_NAMES {
            let candidate = format!("{}/{name}", d.trim_end_matches('/'));
            if Path::new(&candidate).exists() {
                return Some(candidate);
            }
        }
        if Path::new(&format!("{}/.git", d.trim_end_matches('/'))).exists() {
            return None;
        }
        let parent = dirname(&d);
        if parent == d {
            return None;
        }
        d = parent;
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        return s[1..s.len() - 1].to_string();
    }
    s.to_string()
}

/// The value of a top-level `key:` in a YAML mapping: a scalar, a flow list or a block list.
fn top_level(text: &str, key: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix(key).and_then(|r| r.strip_prefix(':')) else {
            continue;
        };
        let rest = rest.split(" #").next().unwrap_or("").trim();
        if let Some(inner) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            return Some(
                inner
                    .split(',')
                    .map(unquote)
                    .filter(|s| !s.is_empty())
                    .collect(),
            );
        }
        if !rest.is_empty() {
            return Some(vec![unquote(rest)]);
        }
        let mut items = Vec::new();
        for l in &lines[i + 1..] {
            let t = l.trim_start();
            if let Some(item) = t.strip_prefix("- ") {
                items.push(unquote(item.split(" #").next().unwrap_or("")));
            } else if !t.is_empty() && !t.starts_with('#') {
                break;
            }
        }
        return Some(items);
    }
    None
}

fn strip_comments(src: &str) -> String {
    let is_break = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut out = String::new();
    let mut line = String::new();
    let flush = |line: &mut String, out: &mut String| {
        let chars: Vec<char> = line.chars().collect();
        let cut = chars
            .iter()
            .enumerate()
            .find(|(i, c)| **c == '%' && (*i == 0 || chars[*i - 1] != '\\'))
            .map(|(i, _)| i);
        match cut {
            Some(i) => out.extend(&chars[..i]),
            None => out.push_str(line),
        }
        line.clear();
    };
    for c in src.chars() {
        if is_break(c) {
            flush(&mut line, &mut out);
            out.push(c);
        } else {
            line.push(c);
        }
    }
    flush(&mut line, &mut out);
    out
}

/// Bibliography files named in the main file, or every *.bib in the root.
fn discover_bib(root: &str, main: &str) -> Vec<String> {
    static ADD: OnceLock<Regex> = OnceLock::new();
    static BIB: OnceLock<Regex> = OnceLock::new();
    let add = ADD.get_or_init(|| {
        Regex::new(r"\\addbibresource(?:\[[^\]]*\])?\{([^}]+)\}").expect("static pattern")
    });
    let bib = BIB.get_or_init(|| Regex::new(r"\\bibliography\{([^}]+)\}").expect("static pattern"));
    let main_path = format!("{root}/{main}");
    if Path::new(&main_path).exists()
        && let Ok(bytes) = std::fs::read(&main_path)
    {
        let src = strip_comments(&String::from_utf8_lossy(&bytes));
        let mut found: Vec<String> = Vec::new();
        for m in add.captures_iter(&src) {
            found.push(crate::text::js_trim(&m[1]).to_string());
        }
        for m in bib.captures_iter(&src) {
            for b in m[1].split(',') {
                let name = crate::text::js_trim(b);
                if !name.is_empty() {
                    found.push(if name.ends_with(".bib") {
                        name.to_string()
                    } else {
                        format!("{name}.bib")
                    });
                }
            }
        }
        let rel = dirname(main);
        let mut resolved: Vec<String> = Vec::new();
        for f in found {
            let r = if rel == "." || is_absolute(&f) {
                f
            } else {
                join(&rel, &f)
            };
            if !resolved.contains(&r) {
                resolved.push(r);
            }
        }
        if !resolved.is_empty() {
            return resolved;
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| f.ends_with(".bib"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// The bibliography files of the project in `root`, as `loadConfig(root).bib` lists them.
/// `None` when overfull.yml cannot be read.
#[must_use]
pub fn config_bibs(root: &str) -> Option<Vec<String>> {
    let file = CONFIG_NAMES
        .iter()
        .map(|n| format!("{root}/{n}"))
        .find(|p| Path::new(p).exists())?;
    let text = String::from_utf8_lossy(&std::fs::read(file).ok()?).into_owned();
    if let Some(bib) = top_level(&text, "bib") {
        return Some(bib);
    }
    let main = top_level(&text, "main")
        .and_then(|m| m.into_iter().next())
        .unwrap_or_default();
    Some(discover_bib(root, &main))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists() {
        assert_eq!(top_level("bib: a.bib\n", "bib"), Some(vec!["a.bib".into()]));
        assert_eq!(
            top_level("main: m.tex\nbib: [a.bib, 'b.bib']\n", "bib"),
            Some(vec!["a.bib".into(), "b.bib".into()])
        );
        assert_eq!(
            top_level("bib:\n  - x/a.bib\n  - b.bib\nother: 1\n", "bib"),
            Some(vec!["x/a.bib".into(), "b.bib".into()])
        );
        assert_eq!(top_level("main: m.tex\n", "bib"), None);
    }

    #[test]
    fn comments_are_stripped() {
        assert_eq!(strip_comments("a % x\nb \\% c\n"), "a \nb \\% c\n");
    }
}
