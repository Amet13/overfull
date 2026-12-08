//! Build-log parser: turns a TeX log into errors, warnings and facts about the run
//! (ported from `log/parse.ts`).
//!
//! Single pass, linear time. The parser tracks the stack of open files from the
//! `(./file.tex … )` notation TeX prints, skipping text that is known not to contain file
//! notation (messages, box dumps, error context), so stray parentheses in user text cannot
//! corrupt it.

use crate::lines::{LineReader, LogicalLine};
use crate::paths::{
    has_tex_extension, is_distribution_path, is_file_token, normalize_path, spaced_path_ends,
    spaced_path_length,
};
use crate::text::{
    WS, is_js_space, js_number, js_u32, skip_units, trim, truncate_units, utf16_len,
};
use crate::types::{
    ErrorSource, LogError, LogOutputFile, LogWarning, LogWarningKind, ParsedLog, RerunNeeded,
};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

const MAX_ERROR_LINES: usize = 60;
/// Longest warning/error message text kept from continuation lines.
const MAX_MESSAGE_LENGTH: usize = 4096;

fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{WS}", WS)).unwrap()
}

static ERROR_START: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^! (.*)$"));
static FILE_LINE_ERROR_PLAIN: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?s)^((?:[A-Za-z]:)?[^{WS}:()]*\.[A-Za-z0-9]+):([0-9]+): (.*)$"));
static SPACED_TAIL: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^:([0-9]+): (.*)$"));
static RUNAWAY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Runaway (?:argument|definition|preamble|text)\?$"));
static CONTEXT_BEFORE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:<[^>]*>|\\[^{WS}]|[{WS}]?\.\.\.)"));
static SOURCE_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^l\.([0-9]+)(?: (.*))?$"));
static TERMINAL_CONTEXT: LazyLock<Regex> = LazyLock::new(|| re(r"^<(?:\*|read [^>]*|insert)>"));
static ERROR_BOILERPLATE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:See the .* for explanation\.|Type {1,2}H <return> {1,2}for immediate help\.)$")
});
static BANNER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^This is ([^{WS}]+), Version ([^{WS}]+)[{WS}]*\(([^)]*)\)(?:[{WS}]+\((?:preloaded )?format=([^{WS})]+)[^)]*\))?",
    )
});
static OUTPUT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?s)^Output written on (.+?) \(([0-9]+) pages?(?:, ([0-9]+) bytes)?\)\.?$")
});
static BOX: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?s)^(Overfull|Underfull) \\([hv]box) \((?:(-?[0-9.]+)pt too (?:wide|high)|badness ([0-9]+))\)(.*)$",
    )
});
static MISSING_CHAR: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?s)^Missing character: There is no ([^{WS}]+) (?:\((U\+[0-9A-Fa-f]+)\) )?in font (.*?)!?$",
    )
});
static NO_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^No file (.+?)\.$"));
static LATEX_HEADER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?s)^LaTeX(?:3)? (Font )?(Warning|Info): ?(.*)$"));
static PACKAGE_HEADER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?s)^(?:Package|Class|Module) ([^{WS}]+) (Warning|Info): ?(.*)$"));
static FONT_CONTINUATION: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^\(Font\)[{WS}]+(.*)$"));
static LATEX_CONTINUATION: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^ {8,}([^{WS}].*)$"));
static ERROR_CONTINUATION_LATEX: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^ {4,}([^{WS}].*)$"));
static PACKAGE_ERROR: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:Package|Class|Module) ([^{WS}]+) Error:"));
static FATAL: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:Emergency stop|==> Fatal error occurred|TeX capacity exceeded|Interruption)")
});
/// Lines written with `\write`/`\wlog` that never carry file-stack notation.
static PLAIN_MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:Package: |File: |Document Class: |Language: |Dictionary: |\\[A-Za-z@]+=\\|\\openout[0-9]+ = |\([A-Za-z0-9_@.-]+\) {2,})",
    )
});
static WS_RUN: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]+"));
static ON_INPUT_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"on input line ([0-9]+)"));
static ON_PAGE: LazyLock<Regex> = LazyLock::new(|| re(r"on page ([0-9]+)"));
static BOX_LINES: LazyLock<Regex> = LazyLock::new(|| re(r"lines? ([0-9]+)(?:--([0-9]+))?"));

/// The first line of a LaTeX/package warning or info message.
struct Header {
    source: String,
    body: String,
    info: bool,
    continuation: Regex,
}

fn message_header(text: &str) -> Option<Header> {
    if let Some(m) = LATEX_HEADER.captures(text) {
        let font = m.get(1).is_some();
        return Some(Header {
            source: if font { "Font" } else { "LaTeX" }.to_string(),
            body: m[3].to_string(),
            info: &m[2] == "Info",
            continuation: if font {
                FONT_CONTINUATION.clone()
            } else {
                LATEX_CONTINUATION.clone()
            },
        });
    }
    let m = PACKAGE_HEADER.captures(text)?;
    let name = m[1].to_string();
    Some(Header {
        continuation: package_continuation(&name),
        source: name,
        body: m[3].to_string(),
        info: &m[2] == "Info",
    })
}

fn package_continuation(name: &str) -> Regex {
    re(&format!(r"(?s)^\({}\)[{{WS}}]*(.*)$", regex::escape(name)))
}

fn join_parts(parts: &[String]) -> String {
    let joined = parts.join(" ");
    let collapsed = WS_RUN.replace_all(&joined, " ");
    truncate_units(trim(&collapsed), MAX_MESSAGE_LENGTH).to_string()
}

/// A `-file-line-error` match: file, line and message.
struct FileLineError {
    file: String,
    line: u32,
    message: String,
}

/// `-file-line-error` messages: `./file.tex:12: message`. A path that starts like a path
/// (`./`, `/`, `C:\`) and ends in a known TeX extension may contain spaces.
fn match_file_line_error(text: &str) -> Option<FileLineError> {
    for end in spaced_path_ends(text) {
        if let Some(m) = SPACED_TAIL.captures(&text[end..]) {
            return Some(FileLineError {
                file: text[..end].to_string(),
                line: js_u32(&m[1]),
                message: m[2].to_string(),
            });
        }
    }
    let m = FILE_LINE_ERROR_PLAIN.captures(text)?;
    Some(FileLineError {
        file: m[1].to_string(),
        line: js_u32(&m[2]),
        message: m[3].to_string(),
    })
}

static PATHLIKE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_./-]+$").unwrap());

fn file_line_error(text: &str) -> Option<FileLineError> {
    let m = match_file_line_error(text)?;
    // Avoid lines such as `Package: foo.sty 2024:1: …`; a real prefix is a path TeX opened.
    (is_file_token(&m.file) || PATHLIKE.is_match(&m.file)).then_some(m)
}

struct StackEntry {
    /// `None` for a parenthesis that did not open a file.
    path: Option<String>,
    /// The innermost file open at this depth.
    innermost: Option<String>,
    /// Innermost file at this depth that is not part of the TeX distribution.
    project: Option<String>,
}

/// The stack of files TeX has open, as printed with `(` and `)`.
struct FileStack {
    entries: Vec<StackEntry>,
    last_closed: Option<String>,
    opened: Vec<String>,
    /// Last page number shipped out (`[12]`).
    page: u32,
    root: Option<String>,
}

impl FileStack {
    fn new(root: Option<&str>) -> Self {
        Self {
            entries: Vec::new(),
            last_closed: None,
            opened: Vec::new(),
            page: 0,
            root: root.map(str::to_string),
        }
    }

    fn current(&self) -> Option<String> {
        self.entries
            .last()
            .and_then(|e| e.innermost.clone())
            .or_else(|| self.last_closed.clone())
    }

    /// When the innermost open file belongs to the TeX distribution (a package raised the
    /// error while loading), the innermost project file that loaded it; else `None`.
    fn loader(&self) -> Option<String> {
        let top = self.entries.last()?;
        if top.innermost == top.project {
            None
        } else {
            top.project.clone()
        }
    }

    fn scan(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'(' => i = self.open(text, i + 1),
                b')' => {
                    self.close();
                    i += 1;
                }
                b'[' => {
                    self.maybe_page(text, i);
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }

    /// Opens an entry for the `(` just before `start`; returns where scanning resumes.
    fn open(&mut self, text: &str, start: usize) -> usize {
        let is_delimiter = |c: char| {
            is_js_space(c) || matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"')
        };
        let mut end = start;
        if text[start..].starts_with('"') {
            end = text[start + 1..]
                .find('"')
                .map_or(text.len(), |close| start + 1 + close + 1);
        } else {
            for (offset, c) in text[start..].char_indices() {
                if is_delimiter(c) {
                    end = start + offset;
                    break;
                }
                end = start + offset + c.len_utf8();
            }
            // `(./sub dir/intro.tex`: the path continues past the space up to a known extension.
            if end < text.len()
                && text[end..].chars().next().is_some_and(is_js_space)
                && !has_tex_extension(&text[start..end])
            {
                let spaced = spaced_path_length(text, start);
                if spaced > end - start {
                    end = start + spaced;
                }
            }
        }
        let token = &text[start..end];
        let unquoted: String = if token.starts_with('"') {
            let chars: Vec<char> = token.chars().collect();
            chars[1..chars.len().saturating_sub(1).max(1)]
                .iter()
                .collect()
        } else {
            token.to_string()
        };
        let below_project = self.entries.last().and_then(|e| e.project.clone());
        if is_file_token(&unquoted) {
            let path = normalize_path(&unquoted, self.root.as_deref());
            let project = if is_distribution_path(&unquoted) {
                below_project
            } else {
                Some(path.clone())
            };
            self.opened.push(path.clone());
            self.entries.push(StackEntry {
                path: Some(path.clone()),
                innermost: Some(path),
                project,
            });
            return end;
        }
        let below_innermost = self.entries.last().and_then(|e| e.innermost.clone());
        self.entries.push(StackEntry {
            path: None,
            innermost: below_innermost,
            project: below_project,
        });
        start
    }

    fn close(&mut self) {
        if let Some(entry) = self.entries.pop()
            && let Some(path) = entry.path
        {
            self.last_closed = Some(path);
        }
    }

    fn maybe_page(&mut self, text: &str, i: usize) {
        let before = text[..i].chars().next_back().unwrap_or(' ');
        if !(is_js_space(before) || matches!(before, ']' | '}' | ')')) {
            return;
        }
        let digits: String = text[i + 1..]
            .chars()
            .take(11)
            .take_while(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() {
            self.page = js_u32(&digits);
        }
    }
}

struct Parser {
    reader: LineReader,
    stack: FileStack,
    runaway: Option<String>,
    result: ParsedLog,
    root: Option<String>,
}

impl Parser {
    fn new(text: &str, root: Option<&str>) -> Self {
        Self {
            reader: LineReader::new(text),
            stack: FileStack::new(root),
            runaway: None,
            result: ParsedLog::default(),
            root: root.map(str::to_string),
        }
    }

    fn run(mut self) -> ParsedLog {
        while !self.reader.done() {
            let line = self.reader.next_line();
            self.handle(&line);
        }
        let mut seen = std::collections::HashSet::new();
        self.result.files = self
            .stack
            .opened
            .iter()
            .filter(|f| seen.insert(f.as_str()))
            .cloned()
            .collect();
        self.result
    }

    fn handle(&mut self, line: &LogicalLine) {
        let text = line.text.as_str();
        if line.start == 0 && self.banner(text) {
            return;
        }
        if ERROR_START.is_match(text) || file_line_error(text).is_some() {
            self.error(line);
            return;
        }
        if RUNAWAY.is_match(text) {
            self.runaway = Some(if self.reader.done() {
                String::new()
            } else {
                self.reader.next_line().text
            });
            return;
        }
        if let Some(header) = message_header(text) {
            self.message(line, &header);
            return;
        }
        if BOX.is_match(text) {
            self.r#box(line);
            return;
        }
        if MISSING_CHAR.is_match(text) {
            self.missing_char(line);
            return;
        }
        if self.output(text) {
            return;
        }
        if let Some(m) = NO_FILE.captures(text) {
            let data = json!({ "file": normalize_path(&m[1], self.root.as_deref()) });
            self.warn(
                line,
                LogWarningKind::NoFile,
                "TeX",
                text,
                object(data),
                None,
            );
            return;
        }
        if PLAIN_MESSAGE.is_match(text) {
            return;
        }
        self.stack.scan(text);
    }

    fn banner(&mut self, text: &str) -> bool {
        let Some(m) = BANNER.captures(text) else {
            return false;
        };
        self.result.engine = Some(format!("{} {} ({})", &m[1], &m[2], &m[3]));
        if let Some(format) = m.get(4).filter(|f| !f.as_str().is_empty()) {
            self.result.format = Some(format.as_str().to_string());
        }
        true
    }

    fn output(&mut self, text: &str) -> bool {
        if let Some(m) = OUTPUT.captures(text) {
            self.result.output_file = Some(LogOutputFile {
                name: m[1].to_string(),
                pages: js_u32(&m[2]),
                bytes: m
                    .get(3)
                    .filter(|b| !b.as_str().is_empty())
                    .and_then(|b| b.as_str().parse().ok()),
            });
            return true;
        }
        if text.starts_with("No pages of output") {
            self.result.no_pages = true;
            return true;
        }
        false
    }

    /// Reads continuation lines matching `pattern`; returns their captured text. All
    /// continuation lines are consumed, but the text kept is capped at
    /// `MAX_MESSAGE_LENGTH` characters (and the raw evidence at `MAX_ERROR_LINES` lines) so
    /// a pathological log cannot make later matching slow.
    fn continuation(&mut self, pattern: &Regex, raw: &mut Vec<String>) -> Vec<String> {
        let mut parts = Vec::new();
        let mut length: usize = raw.iter().map(|r| utf16_len(r)).sum();
        while !self.reader.done() {
            if !pattern.is_match(self.reader.peek(0).unwrap_or("")) {
                break;
            }
            let next = self.reader.next_line().text;
            if length >= MAX_MESSAGE_LENGTH {
                continue;
            }
            length += utf16_len(&next);
            if raw.len() < MAX_ERROR_LINES {
                raw.push(next.clone());
            }
            let kept = pattern
                .captures(&next)
                .and_then(|m| m.get(1))
                .map(|g| g.as_str().to_string());
            parts.push(kept.unwrap_or(next));
        }
        parts
    }

    fn error(&mut self, first: &LogicalLine) {
        let mut raw = vec![first.text.clone()];
        let prefixed = file_line_error(&first.text);
        let mut message = match &prefixed {
            Some(f) => f.message.clone(),
            None => trim(
                ERROR_START
                    .captures(&first.text)
                    .map_or("", |m| m.get(1).map_or("", |g| g.as_str())),
            )
            .to_string(),
        };
        message = truncate_units(&message, MAX_MESSAGE_LENGTH).to_string();
        if let Some(pkg) = PACKAGE_ERROR.captures(&message) {
            let pattern = package_continuation(&pkg[1]);
            let mut parts = vec![message.clone()];
            parts.extend(self.continuation(&pattern, &mut raw));
            message = join_parts(&parts);
        } else if message.starts_with("LaTeX Error:") {
            let mut parts = vec![message.clone()];
            parts.extend(self.continuation(&ERROR_CONTINUATION_LATEX, &mut raw));
            message = join_parts(&parts);
        }

        let mut error = LogError {
            message,
            file: None,
            line: None,
            context: Vec::new(),
            source: None,
            help: Vec::new(),
            runaway: self.runaway.take(),
            raw: String::new(),
            log_line: u32::try_from(first.start + 1).unwrap_or(u32::MAX),
        };
        self.error_body(&mut error, &mut raw);
        error.raw = raw.join("\n");

        if let Some(f) = prefixed {
            error.file = Some(normalize_path(&f.file, self.root.as_deref()));
            error.line = Some(f.line);
        } else {
            let current = self.stack.current();
            if let Some(loader) = self.stack.loader() {
                // Raised inside a package of the distribution while it loads: its `l.` line
                // is in the package, which the author cannot change. Point at the file that
                // loaded it.
                error.file = Some(loader);
                error.line = None;
            } else if current.is_some() {
                error.file = current;
            }
        }
        if FATAL.is_match(&error.message) {
            self.result.fatal = true;
        }
        self.result.errors.push(error);
    }

    /// Reads the context and help text that follow an error message.
    fn error_body(&mut self, error: &mut LogError, raw: &mut Vec<String>) {
        let mut blanks = 0;
        let mut context_done = false;
        let mut saw_source_line = false;
        while !self.reader.done() && raw.len() < MAX_ERROR_LINES {
            let peek = self.reader.peek(0).unwrap_or("").to_string();
            if ERROR_START.is_match(&peek) || file_line_error(&peek).is_some() {
                return;
            }
            if peek.is_empty() {
                raw.push(self.reader.next_raw());
                if context_done {
                    return;
                }
                blanks += 1;
                if blanks >= 2 {
                    return;
                }
                continue;
            }
            let source = SOURCE_LINE.captures(&peek);
            if let (Some(source), false) = (&source, saw_source_line) {
                raw.push(self.reader.next_raw());
                let after = if self.reader.done() {
                    String::new()
                } else {
                    self.reader.next_raw()
                };
                raw.push(after.clone());
                let before = source.get(2).map_or("", |g| g.as_str()).to_string();
                let skip = utf16_len(&peek).min(utf16_len(&after));
                error.source = Some(ErrorSource {
                    before,
                    after: skip_units(&after, skip).to_string(),
                });
                error.context.push(peek.clone());
                error.context.push(after);
                error.line = Some(js_u32(&source[1]));
                saw_source_line = true;
                context_done = true;
                continue;
            }
            if !context_done && CONTEXT_BEFORE.is_match(&peek) {
                raw.push(self.reader.next_raw());
                let after = if self.reader.done() {
                    String::new()
                } else {
                    self.reader.next_raw()
                };
                raw.push(after.clone());
                error.context.push(peek.clone());
                error.context.push(after);
                if TERMINAL_CONTEXT.is_match(&peek) {
                    context_done = true;
                }
                continue;
            }
            raw.push(self.reader.next_raw());
            if !ERROR_BOILERPLATE.is_match(&peek) {
                error.help.push(peek);
            }
        }
    }

    fn message(&mut self, line: &LogicalLine, header: &Header) {
        let mut raw = vec![line.text.clone()];
        let mut parts = vec![header.body.clone()];
        parts.extend(self.continuation(&header.continuation, &mut raw));
        if header.info {
            return;
        }
        let message = join_parts(&parts);
        let (kind, data) = classify_warning(&header.source, &message);
        self.warn(line, kind, &header.source, &message, data, Some(raw));
    }

    fn warn(
        &mut self,
        line: &LogicalLine,
        kind: LogWarningKind,
        source: &str,
        message: &str,
        data: Map<String, Value>,
        raw: Option<Vec<String>>,
    ) -> usize {
        let raw = raw.unwrap_or_else(|| vec![line.text.clone()]);
        let mut warning = LogWarning {
            kind,
            message: message.to_string(),
            source: source.to_string(),
            file: self.stack.current(),
            line: None,
            page: None,
            data,
            raw: raw.join("\n"),
            log_line: u32::try_from(line.start + 1).unwrap_or(u32::MAX),
        };
        if let Some(m) = ON_INPUT_LINE.captures(message) {
            warning.line = Some(js_u32(&m[1]));
        }
        if let Some(m) = ON_PAGE.captures(message) {
            warning.page = Some(js_u32(&m[1]));
        }
        self.result.warnings.push(warning);
        self.note_rerun(kind);
        self.result.warnings.len() - 1
    }

    fn note_rerun(&mut self, kind: LogWarningKind) {
        let rerun: &mut RerunNeeded = &mut self.result.rerun_needed;
        match kind {
            LogWarningKind::LabelsChanged | LogWarningKind::RerunLatex => rerun.latex = true,
            LogWarningKind::RerunBiber => rerun.biber = true,
            LogWarningKind::RerunBibtex => rerun.bibtex = true,
            _ => {}
        }
    }

    fn r#box(&mut self, line: &LogicalLine) {
        let Some(m) = BOX.captures(&line.text) else {
            return;
        };
        let mut raw = vec![line.text.clone()];
        // The box content follows until an empty line; it is a dump of typeset material,
        // so it must not be scanned for file notation.
        while !self.reader.done() && raw.len() < 40 {
            let next = self.reader.next_raw();
            if next.is_empty() {
                break;
            }
            raw.push(next);
        }
        let where_ = m.get(5).map_or("", |g| g.as_str());
        let lines = BOX_LINES.captures(where_);
        let mut data = Map::new();
        data.insert("box".into(), json!(&m[2]));
        data.insert("where".into(), json!(trim(where_)));
        if let Some(amount) = m.get(3) {
            data.insert("amountPt".into(), js_number(amount.as_str()));
        }
        if let Some(badness) = m.get(4) {
            data.insert("badness".into(), js_number(badness.as_str()));
        }
        let span = lines.as_ref().map(|l| {
            let from = js_u32(&l[1]);
            let to = l.get(2).map_or(from, |t| js_u32(t.as_str()));
            (from, to)
        });
        if let Some((from, to)) = span {
            data.insert("lines".into(), json!([from, to]));
        }
        let kind = if &m[1] == "Overfull" {
            LogWarningKind::Overfull
        } else {
            LogWarningKind::Underfull
        };
        let index = self.warn(line, kind, "TeX", &line.text, data, Some(raw));
        let last_closed = self.stack.last_closed.clone();
        let page = self.stack.page + 1;
        let warning = &mut self.result.warnings[index];
        if let Some((from, to)) = span {
            // "lines 13--1": the paragraph began in an \input file that has closed since; the
            // end line is in the current file, so point there rather than at a wrong line.
            warning.line = Some(from.min(to));
            if from > to {
                warning.data.insert("spansFiles".into(), json!(true));
                // The file the paragraph began in: the one that closed last.
                if let Some(closed) = last_closed
                    && warning.file.as_deref() != Some(closed.as_str())
                {
                    warning.data.insert("fromFile".into(), json!(closed));
                }
            }
        }
        warning.page = Some(page);
    }

    fn missing_char(&mut self, line: &LogicalLine) {
        let Some(m) = MISSING_CHAR.captures(&line.text) else {
            return;
        };
        let mut data = Map::new();
        data.insert("char".into(), json!(&m[1]));
        data.insert(
            "font".into(),
            json!(trim(m.get(3).map_or("", |g| g.as_str()))),
        );
        if let Some(code) = m.get(2) {
            data.insert("code".into(), json!(code.as_str().to_uppercase()));
        }
        self.warn(
            line,
            LogWarningKind::MissingGlyph,
            "TeX",
            &line.text,
            data,
            None,
        );
    }
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

static CITATION: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(Citation|Reference) [`']([^']+)' on page [0-9]+ undefined"));
static UNDEFINED_SUMMARY: LazyLock<Regex> =
    LazyLock::new(|| re(r"^There were undefined (?:references|citations)"));
static MULTIPLY_DEFINED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Label [`']([^']+)' multiply defined"));
static LABELS_MAY_HAVE_CHANGED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Label\(s\) may have changed"));
static RERUN_XREF: LazyLock<Regex> = LazyLock::new(|| re(r"Rerun to get cross-references right"));
static RUN_BIBER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)Please \(re\)run Biber"));
static RUN_BIBTEX: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)Please \(re\)run BibTeX"));
static ENTRY_NOT_FOUND: LazyLock<Regex> =
    LazyLock::new(|| re(r"^The following entry could not be found in the database: ([^{WS}]+)"));
static EMPTY_BIBLIOGRAPHY: LazyLock<Regex> = LazyLock::new(|| re(r"^Empty bibliography"));
static RERUN_LATEX: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)Rerun to get|Please rerun LaTeX|Rerun LaTeX|Temporary extra page added")
});
static FONT_SHAPE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Font shape [`']([^']+)' undefined using [`']([^']+)' instead"));
static PDF_TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"removing [`']([^']+)'"));
static FONT_FEATURE: LazyLock<Regex> =
    LazyLock::new(|| re(r"does not contain requested|not available|cannot be found"));
static FLOAT_TOO_LARGE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Float too large for page by ([0-9.]+)pt"));

fn one(key: &str, value: Value) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(key.to_string(), value);
    map
}

/// Assigns a kind and extracts facts from a warning message.
fn classify_warning(source: &str, message: &str) -> (LogWarningKind, Map<String, Value>) {
    use LogWarningKind as K;
    if let Some(m) = CITATION.captures(message) {
        return if &m[1] == "Citation" {
            (K::UndefinedCitation, one("key", json!(&m[2])))
        } else {
            (K::UndefinedReference, one("label", json!(&m[2])))
        };
    }
    if UNDEFINED_SUMMARY.is_match(message) {
        return (K::UndefinedReferencesSummary, Map::new());
    }
    if let Some(m) = MULTIPLY_DEFINED.captures(message) {
        return (K::DuplicateLabel, one("label", json!(&m[1])));
    }
    // Only these mean labels moved, so undefined references may resolve on the next run.
    // Other reruns (rerunfilecheck's outlines, longtable widths) do not touch labels.
    if LABELS_MAY_HAVE_CHANGED.is_match(message) || RERUN_XREF.is_match(message) {
        return (K::LabelsChanged, Map::new());
    }
    if RUN_BIBER.is_match(message) {
        return (K::RerunBiber, Map::new());
    }
    if RUN_BIBTEX.is_match(message) {
        return (K::RerunBibtex, Map::new());
    }
    if let Some(m) = ENTRY_NOT_FOUND.captures(message) {
        return (K::BibEntryNotFound, one("key", json!(&m[1])));
    }
    if EMPTY_BIBLIOGRAPHY.is_match(message) {
        return (K::EmptyBibliography, Map::new());
    }
    if RERUN_LATEX.is_match(message) {
        return (K::RerunLatex, Map::new());
    }
    if let Some(m) = FONT_SHAPE.captures(message) {
        let mut data = Map::new();
        data.insert("from".into(), json!(&m[1]));
        data.insert("to".into(), json!(&m[2]));
        return (K::FontSubstitution, data);
    }
    if message.starts_with("Token not allowed in a PDF string")
        && let Some(m) = PDF_TOKEN.captures(message)
    {
        return (K::PdfStringToken, one("token", json!(&m[1])));
    }
    if source == "fontspec" && FONT_FEATURE.is_match(message) {
        return (K::FontFeature, Map::new());
    }
    if let Some(m) = FLOAT_TOO_LARGE.captures(message) {
        return (K::FloatTooLarge, one("amountPt", js_number(&m[1])));
    }
    (K::Other, Map::new())
}

/// Parses a TeX log. `root` is the absolute project directory; paths below it become
/// project-relative.
pub fn parse_log(text: &str, root: Option<&str>) -> ParsedLog {
    Parser::new(text, root).run()
}
