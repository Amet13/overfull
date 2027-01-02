//! The LaTeX scanning layer, ported from `packages/core/src/venue/tex.ts`: comment
//! stripping, balanced groups, command uses and cite locations. Offsets are byte offsets
//! into the Rust string; where the TypeScript counts UTF-16 units (the `[...]` and
//! `{...}` look-ahead windows) the window is measured in UTF-16 units too.

use fancy_regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A project file: project-relative path with forward slashes, and its text.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct TexFile {
    pub path: String,
    pub content: String,
}

/// One use of `\name[opt]{arg}`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CommandUse {
    pub file: String,
    pub line: usize,
    /// The command name without the backslash.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optional: Option<String>,
    /// First mandatory argument.
    pub arg: String,
}

/// A located regex match.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Match {
    pub file: String,
    pub line: usize,
    #[serde(rename = "match")]
    pub text: String,
}

/// A key cited in the sources, with its first location.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CiteLocation {
    pub key: String,
    pub file: String,
    pub line: usize,
}

/// Longest optional `[...]` argument looked at, in UTF-16 units.
const MAX_OPTIONAL: usize = 4096;

pub use pipeline_core::tex::strip_comments;

/// Reads a balanced `{...}` group starting at `open` (the index of `{`); returns the inside
/// and the index after the closing brace.
#[must_use]
pub fn read_group(s: &str, open: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    if b.get(open) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[open + 1..i], i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Line numbers for increasing offsets in one string, counted incrementally.
pub(crate) struct LineCounter<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> LineCounter<'a> {
    pub(crate) fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
            line: 1,
        }
    }

    pub(crate) fn at(&mut self, index: usize) -> usize {
        if index < self.pos {
            self.pos = 0;
            self.line = 1;
        }
        while self.pos < index {
            if self.bytes[self.pos] == b'\n' {
                self.line += 1;
            }
            self.pos += 1;
        }
        self.line
    }
}

/// Closing-brace index for every `{` (or none), in one pass with the rules of `read_group`.
fn brace_matches(s: &str) -> Vec<Option<usize>> {
    let b = s.as_bytes();
    let mut close = vec![None; b.len()];
    let mut stack = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'{' => stack.push(i),
            b'}' => {
                if let Some(open) = stack.pop() {
                    close[open] = Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    close
}

/// End of the window of `MAX_OPTIONAL` UTF-16 units starting at `start`.
fn window_end(s: &str, start: usize) -> usize {
    let mut units = 0;
    for (offset, c) in s[start..].char_indices() {
        units += c.len_utf16();
        if units > MAX_OPTIONAL {
            return start + offset;
        }
    }
    s.len()
}

/// Position of `needle` (an ASCII byte) within the window at `start`, as an absolute index.
pub(crate) fn find_in_window(s: &str, start: usize, needle: u8) -> Option<usize> {
    let end = window_end(s, start);
    s.as_bytes()[start..end]
        .iter()
        .position(|&c| c == needle)
        .map(|p| start + p)
}

pub(crate) fn skip_blanks(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i] == b' ' || b[i] == b'\n') {
        i += 1;
    }
    i
}

/// Finds uses of `\name[opt]{arg}` (optionally starred) in comment-stripped source.
/// `names` are regex alternatives, as in the TypeScript.
///
/// # Panics
/// When `names` do not form a valid pattern.
#[must_use]
pub fn find_commands(files: &[TexFile], names: &[&str]) -> Vec<CommandUse> {
    let re =
        crate::fancy::new(&format!("\\\\({})\\*?(?![A-Za-z@])", names.join("|"))).expect("names");
    let mut out = Vec::new();
    for f in files {
        let src = strip_comments(&f.content);
        let b = src.as_bytes();
        let mut lines = LineCounter::new(&src);
        let mut braces: Option<Vec<Option<usize>>> = None;
        for caps in re.captures_iter(&src).map_while(Result::ok) {
            let whole = caps.get(0).expect("match");
            let mut i = skip_blanks(b, whole.end());
            let mut optional = None;
            if b.get(i) == Some(&b'[') {
                let Some(close) = find_in_window(&src, i, b']') else {
                    continue;
                };
                optional = Some(src[i + 1..close].to_string());
                i = skip_blanks(b, close + 1);
            }
            if b.get(i) != Some(&b'{') {
                continue;
            }
            let table = braces.get_or_insert_with(|| brace_matches(&src));
            let Some(end) = table[i] else { continue };
            out.push(CommandUse {
                file: f.path.clone(),
                line: lines.at(whole.start()),
                name: caps.get(1).expect("name").as_str().to_string(),
                optional,
                arg: src[i + 1..end].to_string(),
            });
        }
    }
    out
}

static LITERAL_ENV: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    crate::fancy::new(
        r"\\begin\{(verbatim\*?|Verbatim\*?|lstlisting|minted|comment)\}(?:\[[^\]\n]*\])?(?:\{[^}\n]*\})?[\s\S]*?\\end\{\1\}",
    )
    .expect("literal environment pattern")
});

/// Blanks the bodies of `verbatim`, `lstlisting`, `minted` and `comment` environments,
/// keeping the line breaks (`blankLiteralEnvs` of `tex.ts`).
pub(crate) fn blank_literal_envs(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    for m in LITERAL_ENV.find_iter(src).map_while(Result::ok) {
        out.push_str(&src[last..m.start()]);
        out.extend(
            m.as_str()
                .chars()
                .map(|c| if c == '\n' { '\n' } else { ' ' }),
        );
        last = m.end();
    }
    out.push_str(&src[last..]);
    out
}

/// Finds a regex in comment-stripped sources, returning file, line and text of each match.
#[must_use]
pub fn grep_tex(files: &[TexFile], re: &Regex) -> Vec<Match> {
    grep_tex_in(files, re, false)
}

/// Like [`grep_tex`], leaving out code listings and `comment` environments
/// (`skipLiteral` of `tex.ts`).
#[must_use]
pub fn grep_tex_code(files: &[TexFile], re: &Regex) -> Vec<Match> {
    grep_tex_in(files, re, true)
}

fn grep_tex_in(files: &[TexFile], re: &Regex, skip_literal: bool) -> Vec<Match> {
    let mut out = Vec::new();
    for f in files {
        let stripped = strip_comments(&f.content);
        let src = if skip_literal {
            blank_literal_envs(&stripped)
        } else {
            stripped
        };
        let mut lines = LineCounter::new(&src);
        for m in re.find_iter(&src).map_while(Result::ok) {
            out.push(Match {
                file: f.path.clone(),
                line: lines.at(m.start()),
                text: m.as_str().to_string(),
            });
        }
    }
    out
}

/// The files without the `.sty` files that nothing loads: a style left over in the folder (the
/// one of last year's venue) is not part of the paper. All files are kept when a load names a
/// macro, because then what is loaded is unknown.
#[must_use]
pub fn loaded_files(files: &[TexFile]) -> Vec<TexFile> {
    let re = crate::fancy::new(
        r"\\(?:usepackage|RequirePackage|RequirePackageWithOptions|input|include|InputIfFileExists)(?![A-Za-z@])\s*(?:\[[^\]]*\])?\s*(?:\{([^{}]*)\}|([^\s{}\[\]\\%]+))",
    )
    .expect("load");
    let stem = |name: &str| {
        let name = name.trim().rsplit('/').next().unwrap_or_default();
        name.strip_suffix(".sty").unwrap_or(name).to_string()
    };
    let is_style = |f: &TexFile| {
        std::path::Path::new(&f.path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sty"))
    };
    let mut queue: Vec<&TexFile> = files.iter().filter(|f| !is_style(f)).collect();
    // A `.sty` checked on its own: there is nothing that could load it.
    if queue.is_empty() {
        return files.to_vec();
    }
    let mut loaded = HashSet::new();
    while let Some(f) = queue.pop() {
        let code = strip_comments(&f.content);
        for caps in re.captures_iter(&code).map_while(Result::ok) {
            let names = caps
                .get(1)
                .or_else(|| caps.get(2))
                .map_or("", |m| m.as_str());
            if names.contains(['\\', '#']) {
                return files.to_vec();
            }
            for name in names.split(',').map(stem) {
                for style in files.iter().filter(|f| is_style(f)) {
                    if stem(&style.path) == name && loaded.insert(style.path.as_str()) {
                        queue.push(style);
                    }
                }
            }
        }
    }
    files
        .iter()
        .filter(|f| !is_style(f) || loaded.contains(f.path.as_str()))
        .cloned()
        .collect()
}

/// JavaScript `String.prototype.trim` whitespace (not the same set as Rust's).
pub(crate) fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    ) || ('\u{2000}'..='\u{200a}').contains(&c)
}

/// First source location of each key cited in `files` (comments ignored), for keys in
/// `keys` (all keys when `None`). Handles up to two optional `[...]` arguments.
///
/// # Panics
/// Never in practice; the pattern is a constant.
#[must_use]
pub fn cite_locations(files: &[TexFile], keys: Option<&[&str]>) -> Vec<CiteLocation> {
    let re =
        crate::fancy::new(r"\\([A-Za-z]{0,12}cite[A-Za-z]{0,8})\*?(?![A-Za-z@])").expect("cite");
    let wanted: Option<HashSet<&str>> = keys.map(|k| k.iter().copied().collect());
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for f in files {
        let src = strip_comments(&f.content);
        let b = src.as_bytes();
        let mut lines = LineCounter::new(&src);
        for m in re.find_iter(&src).map_while(Result::ok) {
            let mut i = m.end();
            for _ in 0..2 {
                i = skip_blanks(b, i);
                if b.get(i) != Some(&b'[') {
                    break;
                }
                let Some(close) = find_in_window(&src, i, b']') else {
                    break;
                };
                i = close + 1;
            }
            i = skip_blanks(b, i);
            if b.get(i) != Some(&b'{') {
                continue;
            }
            let Some(close) = find_in_window(&src, i, b'}') else {
                continue;
            };
            let body = &src[i + 1..close];
            if body.contains('{') {
                continue;
            }
            for raw in body.split(',') {
                let key = raw.trim_matches(is_js_space);
                if key.is_empty()
                    || seen.contains(key)
                    || wanted.as_ref().is_some_and(|w| !w.contains(key))
                {
                    continue;
                }
                seen.insert(key.to_string());
                out.push(CiteLocation {
                    key: key.to_string(),
                    file: f.path.clone(),
                    line: lines.at(m.start()),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(content: &str) -> Vec<TexFile> {
        vec![TexFile {
            path: "main.tex".into(),
            content: content.into(),
        }]
    }

    #[test]
    fn strips_comments_but_keeps_escaped_percent() {
        assert_eq!(
            strip_comments("a % b\n50\\% c\n\\\\% d"),
            "a \n50\\% c\n\\\\"
        );
    }

    #[test]
    fn reads_balanced_groups() {
        assert_eq!(read_group("{a{b}c}d", 0), Some(("a{b}c", 7)));
        assert_eq!(read_group("{a\\}", 0), None);
        assert_eq!(read_group("x{a}", 0), None);
    }

    #[test]
    fn finds_commands_with_optional_and_lines() {
        let f =
            file("\\usepackage[a,b]{x}\n% \\usepackage{no}\n\\usepackage*\n {y}\n\\usepackagex{z}");
        let uses = find_commands(&f, &["usepackage"]);
        assert_eq!(uses.len(), 2);
        assert_eq!(uses[0].optional.as_deref(), Some("a,b"));
        assert_eq!((uses[1].line, uses[1].arg.as_str()), (3, "y"));
    }

    #[test]
    fn cite_locations_take_the_first_use() {
        let f = file("\\cite{a, b}\n\\citep[p. 1][x]{b,c}\n\\nocite{{d}}");
        let got = cite_locations(&f, None);
        let keys: Vec<_> = got.iter().map(|c| (c.key.as_str(), c.line)).collect();
        assert_eq!(keys, [("a", 1), ("b", 1), ("c", 2)]);
        assert_eq!(cite_locations(&f, Some(&["c"])).len(), 1);
    }
}
