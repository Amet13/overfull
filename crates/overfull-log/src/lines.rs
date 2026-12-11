//! Reading log lines, undoing TeX's hard line wrapping (ported from `log/lines.ts`).
//!
//! TeX breaks every log line after `max_print_line` (79 in TeX Live) characters, even in
//! the middle of a file name. pdfTeX and `LuaTeX` count bytes (`LuaTeX` never splits a UTF-8
//! sequence, so a line can end a few bytes early), `XeTeX` counts characters, and output
//! written from Lua (luaotfload) wraps at 80.

use crate::paths::spaced_path_ends;
use crate::text::utf16_len;
use regex::Regex;
use std::sync::LazyLock;

const MAX_PRINT_LINE: usize = 79;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineFamily {
    Pdftex,
    Luatex,
    Xetex,
    Unknown,
}

/// Lines that always start on a fresh line in TeX output, so they never continue a wrapped line.
static STARTS_FRESH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:! |(?:[A-Za-z]:[\\/])?[^\s:()]+\.[A-Za-z0-9]+:[0-9]+: ",
        r"|(?:LaTeX|LaTeX3|Package|Class|Module) .*?(?:Warning|Error|Info)",
        r"|LaTeX Font |Package: |File: |Document Class: |Overfull \\|Underfull \\",
        r"|Missing character: |Runaway |\([A-Za-z0-9_@.-]+\) {2,}|l\.[0-9]+ |No file ",
        r"|Output written on |No pages of output|\\[A-Za-z@]+=\\)"
    ))
    .unwrap()
});
/// A full-width line that is only the front of a `-file-line-error` message: a path with no
/// `:line:` yet. Its continuation looks like a fresh message but is the rest of the path.
static PATH_FRAGMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\.{1,2}/|/|~/|[A-Za-z]:[\\/])[^:]*$").unwrap());
static LUATEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^This is (?:Lua(?:HB|HBJIT|JIT)?TeX)").unwrap());
static PDFTEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^This is (?:pdf|e-|)TeX").unwrap());
static DIGITS_COLON_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^:[0-9]+: ").unwrap());

/// A `-file-line-error` line whose path contains spaces (`./sub dir/a.tex:4: …`).
fn is_spaced_file_line(text: &str) -> bool {
    spaced_path_ends(text)
        .into_iter()
        .any(|end| DIGITS_COLON_SPACE.is_match(&text[end..]))
}

fn engine_family(first_line: &str) -> EngineFamily {
    if LUATEX.is_match(first_line) {
        EngineFamily::Luatex
    } else if first_line.starts_with("This is XeTeX") {
        EngineFamily::Xetex
    } else if PDFTEX.is_match(first_line) {
        EngineFamily::Pdftex
    } else {
        EngineFamily::Unknown
    }
}

/// True when a physical line filled the whole print width, so TeX continued it on the next line.
fn is_full_width(line: &str, engine: EngineFamily) -> bool {
    let units = utf16_len(line);
    if units < MAX_PRINT_LINE - 4 * 4 {
        return false;
    }
    if line.is_ascii() {
        if units == MAX_PRINT_LINE {
            return true;
        }
        return units == MAX_PRINT_LINE + 1
            && matches!(engine, EngineFamily::Luatex | EngineFamily::Unknown);
    }
    let chars = line.chars().count();
    if engine == EngineFamily::Xetex {
        return chars == MAX_PRINT_LINE;
    }
    if chars == MAX_PRINT_LINE {
        return true;
    }
    let bytes = line.len();
    // A multi-byte character that did not fit, or one split by pdfTeX (decoded as U+FFFD).
    (MAX_PRINT_LINE - 3..=MAX_PRINT_LINE + 2).contains(&bytes) || line.ends_with('\u{FFFD}')
}

#[derive(Debug, Clone)]
pub struct LogicalLine {
    pub text: String,
    /// 0-based index of the first physical line.
    pub start: usize,
}

/// Sequential reader over physical lines that can join wrapped lines on demand.
#[derive(Debug)]
pub struct LineReader {
    lines: Vec<String>,
    engine: EngineFamily,
    index: usize,
}

impl LineReader {
    pub fn new(text: &str) -> Self {
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
            .collect();
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let engine = engine_family(lines.first().map_or("", String::as_str));
        Self {
            lines,
            engine,
            index: 0,
        }
    }

    pub fn done(&self) -> bool {
        self.index >= self.lines.len()
    }

    /// The physical line `offset` lines ahead, if any.
    pub fn peek(&self, offset: usize) -> Option<&str> {
        self.lines.get(self.index + offset).map(String::as_str)
    }

    /// Next physical line, without joining.
    pub fn next_raw(&mut self) -> String {
        let line = self.lines.get(self.index).cloned().unwrap_or_default();
        self.index += 1;
        line
    }

    /// Next logical line: physical lines joined while TeX wrapped them.
    pub fn next_line(&mut self) -> LogicalLine {
        let start = self.index;
        let mut segment = self.next_raw();
        let mut text = segment.clone();
        while is_full_width(&segment, self.engine) && self.index < self.lines.len() {
            let following = self.lines[self.index].clone();
            if following.is_empty() {
                // A line of exactly max_print_line characters is followed by an empty line:
                // the wrap and the line's own newline. The empty line is an artifact; drop it.
                self.index += 1;
                break;
            }
            if !PATH_FRAGMENT.is_match(&text)
                && (STARTS_FRESH.is_match(&following) || is_spaced_file_line(&following))
            {
                break;
            }
            text.push_str(&following);
            segment = following;
            self.index += 1;
        }
        LogicalLine { text, start }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_a_file_line_error_path_wrapped_mid_name() {
        let text = [
            "This is LuaHBTeX, Version 1.17.0 (TeX Live 2023/Debian)",
            "./a long directory name with spaces/another quite long subdirectory name here/fi",
            "nal/chapter-with-very-long-name.tex:1: Undefined control sequence.",
        ]
        .join("\n");
        let mut reader = LineReader::new(&text);
        reader.next_line();
        assert_eq!(
            reader.next_line().text,
            "./a long directory name with spaces/another quite long subdirectory name here/final/chapter-with-very-long-name.tex:1: Undefined control sequence."
        );
    }
}
