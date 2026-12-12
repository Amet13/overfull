//! A small LaTeX scanner: which UTF-16 units of a source file are running text
//! (`packages/core/src/fix/scan.ts`).

use regex::Regex;
use std::sync::LazyLock;

use crate::is_js_space;

/// A character of a verbatim block, a comment, a file name, a key or a definition.
pub const RAW: u8 = 1;
/// A character in math mode.
pub const MATH: u8 = 2;
/// A character in a table or another alignment environment (where `&` is meant).
pub const ALIGN: u8 = 4;

const VERBATIM_ENVS: &[&str] = &[
    "verbatim",
    "Verbatim",
    "lstlisting",
    "minted",
    "comment",
    "filecontents",
    "tikzpicture",
    "pgfpicture",
];
const MATH_ENVS: &[&str] = &[
    "math",
    "displaymath",
    "equation",
    "align",
    "alignat",
    "flalign",
    "gather",
    "multline",
    "eqnarray",
    "split",
    "subequations",
];
const ALIGN_ENVS: &[&str] = &[
    "tabular",
    "tabularx",
    "tabulary",
    "tabu",
    "longtable",
    "supertabular",
    "array",
    "matrix",
    "pmatrix",
    "bmatrix",
    "Bmatrix",
    "vmatrix",
    "Vmatrix",
    "smallmatrix",
    "cases",
    "align",
    "alignat",
    "flalign",
    "eqnarray",
    "split",
    "aligned",
    "alignedat",
    "IEEEeqnarray",
];

static RAW_COMMAND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:(?:no)?[a-z]*cite[a-z]*|[a-z]*ref|label|input|include|subfile|includegraphics|includepdf|url|href|nolinkurl|path|bibliography|bibliographystyle|addbibresource|usepackage|RequirePackage|documentclass|LoadClass|usetikzlibrary|graphicspath|hypersetup|lstinputlisting|verbatiminput|lstset|setmainfont|setsansfont|setmonofont|newcommand|renewcommand|providecommand|DeclareRobustCommand|newenvironment|renewenvironment|def|edef|gdef|xdef|let|newif|setlength|addtolength|counterwithin|newcounter|setcounter|addtocounter|DeclareMathOperator|DeclareMathAlphabet|hyperlink|hypertarget|pdfbookmark|index|glossary|newglossaryentry|newacronym|bibitem|begin|end|pagestyle|thispagestyle|geometry|color|textcolor|definecolor|colorlet)$",
    )
    .expect("valid pattern")
});

type Units = [u16];

fn at(src: &Units, i: usize) -> Option<u16> {
    src.get(i).copied()
}

fn is_letter(c: Option<u16>) -> bool {
    c.is_some_and(|c| u8::try_from(c).is_ok_and(|b| b.is_ascii_alphabetic()))
}

fn is(c: Option<u16>, ch: char) -> bool {
    c == Some(ch as u16)
}

/// `String.prototype.indexOf` of `needle` from `from` (UTF-16 units).
fn index_of(src: &Units, needle: &[u16], from: usize) -> Option<usize> {
    if from > src.len() {
        return None;
    }
    if needle.is_empty() {
        return Some(from);
    }
    src[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn js_space(unit: Option<u16>) -> bool {
    unit.and_then(|u| char::from_u32(u32::from(u)))
        .is_some_and(is_js_space)
}

/// Index just after the balanced `{…}` group that starts at `i`, or the end of `src`.
fn end_of_group(src: &Units, i: usize) -> usize {
    let mut depth = 0i64;
    let mut j = i;
    while j < src.len() {
        let c = src[j];
        if c == u16::from(b'\\') {
            j += 1;
        } else if c == u16::from(b'{') {
            depth += 1;
        } else if c == u16::from(b'}') {
            depth -= 1;
            if depth == 0 {
                return j + 1;
            }
        }
        j += 1;
    }
    src.len()
}

/// Index just after the `[…]` group that starts at `i` (no nesting inside), or `i`.
fn end_of_optional(src: &Units, i: usize) -> usize {
    let close = index_of(src, &units("]"), i);
    let nl = index_of(src, &units("\n\n"), i);
    match close {
        None => i,
        Some(c) if nl.is_some_and(|n| n < c) => i,
        Some(c) => c + 1,
    }
}

/// The environment name in `{name}` at `i` (within 40 units), and the index after it.
fn env_name(src: &Units, i: usize) -> Option<(String, usize)> {
    let limit = (i + 40).min(src.len());
    if !is(at(src, i), '{') {
        return None;
    }
    let mut j = i + 1;
    while j < limit && is_letter(at(src, j)) {
        j += 1;
    }
    if j == i + 1 {
        return None;
    }
    let mut name_end = j;
    if j < limit && is(at(src, j), '*') {
        j += 1;
    }
    if j < limit && is(at(src, j), '}') {
        let name = String::from_utf16_lossy(&src[i + 1..name_end]);
        name_end = j + 1;
        Some((name, name_end))
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Math {
    Dollar,
    DoubleDollar,
    Paren,
    Bracket,
}

struct Scanner<'a> {
    src: &'a Units,
    flags: Vec<u8>,
    stack: Vec<String>,
    math_until: Option<Math>,
    math_from: usize,
    align_from: Option<usize>,
}

impl<'a> Scanner<'a> {
    fn new(src: &'a Units) -> Self {
        Self {
            src,
            flags: vec![0; src.len()],
            stack: Vec::new(),
            math_until: None,
            math_from: 0,
            align_from: None,
        }
    }

    fn mark(&mut self, from: usize, to: usize, f: u8) {
        let to = to.min(self.flags.len());
        if from < to {
            for flag in &mut self.flags[from..to] {
                *flag |= f;
            }
        }
    }

    fn count(&self, set: &[&str]) -> usize {
        self.stack
            .iter()
            .filter(|n| set.contains(&n.as_str()))
            .count()
    }

    fn run(mut self) -> Vec<u8> {
        if let Some(doc) = index_of(self.src, &units("\\begin{document}"), 0) {
            self.mark(0, doc, RAW);
        }
        let mut i = 0;
        while i < self.src.len() {
            i = self.step(i);
        }
        self.finish();
        self.flags
    }

    fn step(&mut self, i: usize) -> usize {
        let c = self.src[i];
        if c == u16::from(b'%') {
            return self.comment(i);
        }
        if c == u16::from(b'$') {
            return self.dollar(i);
        }
        if c != u16::from(b'\\') {
            return i + 1;
        }
        let next = at(self.src, i + 1);
        for (ch, m) in [('(', Math::Paren), ('[', Math::Bracket)] {
            if is(next, ch) {
                return self.math_open(i, m);
            }
        }
        if is(next, ')') {
            return self.math_close(i, Math::Paren);
        }
        if is(next, ']') {
            return self.math_close(i, Math::Bracket);
        }
        if !is_letter(next) {
            self.mark(i, i + 2, RAW);
            return i + 2;
        }
        self.command(i)
    }

    fn comment(&mut self, i: usize) -> usize {
        let end = index_of(self.src, &units("\n"), i).unwrap_or(self.src.len());
        self.mark(i, end, RAW);
        end
    }

    fn dollar(&mut self, i: usize) -> usize {
        let (token, len) = if is(at(self.src, i + 1), '$') {
            (Math::DoubleDollar, 2)
        } else {
            (Math::Dollar, 1)
        };
        if self.math_until == Some(token) {
            self.mark(self.math_from, i + len, MATH);
            self.math_until = None;
        } else if self.math_until.is_none() {
            self.math_until = Some(token);
            self.math_from = i;
        }
        i + len
    }

    fn math_open(&mut self, i: usize, m: Math) -> usize {
        if self.math_until.is_none() {
            self.math_until = Some(m);
            self.math_from = i;
        }
        i + 2
    }

    fn math_close(&mut self, i: usize, m: Math) -> usize {
        if self.math_until == Some(m) {
            self.mark(self.math_from, i + 2, MATH);
            self.math_until = None;
        }
        i + 2
    }

    fn command(&mut self, i: usize) -> usize {
        let src = self.src;
        let mut j = i + 1;
        while is_letter(at(src, j)) {
            j += 1;
        }
        let name = String::from_utf16_lossy(&src[i + 1..j]);
        if name == "verb" {
            return self.verb(i, j);
        }
        if (name == "begin" || name == "end")
            && let Some(env) = env_name(src, j)
        {
            let (env_name, env_end) = env;
            let env_name = env_name.trim_end_matches('*').to_string();
            return if name == "begin" {
                self.begin(i, &env_name, env_end)
            } else {
                self.end(i, &env_name, env_end)
            };
        }
        if RAW_COMMAND.is_match(&name) {
            return self.raw_command(i, j, &name);
        }
        if name == "makeatletter" {
            let end = index_of(src, &units("\\makeatother"), j).unwrap_or(src.len());
            self.mark(i, end, RAW);
            return end;
        }
        j
    }

    fn verb(&mut self, i: usize, j: usize) -> usize {
        let src = self.src;
        let (delim, from) = if is(at(src, j), '*') {
            (at(src, j + 1), j + 2)
        } else {
            (at(src, j), j + 1)
        };
        let close = delim.and_then(|d| index_of(src, &[d], from));
        let end = close.map_or(src.len(), |c| c + 1);
        self.mark(i, end, RAW);
        end
    }

    fn begin(&mut self, i: usize, name: &str, env_end: usize) -> usize {
        let src = self.src;
        if VERBATIM_ENVS.contains(&name) {
            let close = index_of(src, &units(&format!("\\end{{{name}")), env_end);
            let end = close.unwrap_or(src.len());
            self.mark(i, end, RAW);
            return end;
        }
        if ALIGN_ENVS.contains(&name) && self.count(ALIGN_ENVS) == 0 {
            self.align_from = Some(env_end);
        }
        self.stack.push(name.to_string());
        if MATH_ENVS.contains(&name) && self.count(MATH_ENVS) == 1 {
            self.math_from = env_end;
        }
        env_end
    }

    fn end(&mut self, i: usize, name: &str, env_end: usize) -> usize {
        let Some(pos) = self.stack.iter().rposition(|n| n == name) else {
            return env_end;
        };
        self.stack.truncate(pos);
        if ALIGN_ENVS.contains(&name)
            && self.count(ALIGN_ENVS) == 0
            && let Some(from) = self.align_from
        {
            self.mark(from, i, ALIGN);
        }
        if MATH_ENVS.contains(&name) && self.count(MATH_ENVS) == 0 {
            self.mark(self.math_from, i, MATH);
        }
        env_end
    }

    #[allow(clippy::if_same_then_else)]
    fn raw_command(&mut self, i: usize, j: usize, name: &str) -> usize {
        let src = self.src;
        let mut end = j;
        if is(at(src, end), '*') {
            end += 1;
        }
        loop {
            let before = end;
            let c = at(src, end);
            if is(c, '[') {
                end = end_of_optional(src, end);
            } else if is(c, '{') {
                end = end_of_group(src, end);
            } else if is(c, '=') || (is(c, '\\') && name == "let") {
                end += 1;
            } else if (is(c, ' ') || is(c, '\t')) && {
                let mut k = end;
                let stop = (end + 8).min(src.len());
                while k < stop && js_space(at(src, k)) {
                    k += 1;
                }
                k < stop && (is(at(src, k), '[') || is(at(src, k), '{'))
            } {
                end += 1;
            }
            if end == before {
                break;
            }
        }
        self.mark(i, end, RAW);
        end.max(j)
    }

    fn finish(&mut self) {
        let len = self.src.len();
        if self.math_until.is_some() {
            self.mark(self.math_from, len, MATH);
        }
        if self.count(ALIGN_ENVS) > 0
            && let Some(from) = self.align_from
        {
            self.mark(from, len, ALIGN);
        }
        if self.count(MATH_ENVS) > 0 {
            self.mark(self.math_from, len, MATH);
        }
    }
}

/// One flag set per UTF-16 unit of `src` ([`RAW`], [`MATH`], [`ALIGN`]); 0 is running text.
/// Everything before `\begin{document}` is raw, when the file has one.
pub fn classify(src: &[u16]) -> Vec<u8> {
    Scanner::new(src).run()
}
