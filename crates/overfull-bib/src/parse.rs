//! BibTeX / biblatex parser (ported from `bib/parse.ts`).
//!
//! Follows BibTeX's own reading rules: anything outside an `@entry` is a comment, `@string`
//! macros expand (with `#` concatenation), `@preamble` and `@comment` are skipped. A
//! malformed entry is skipped and reported, and parsing resumes at the next `@` that starts
//! a line.

use crate::text::{is_js_space, trim};
use serde::{Serialize, Serializer, ser::SerializeMap};
use std::collections::HashMap;

/// Field names (lowercased) with their values, in file order.
pub type Fields = Vec<(String, String)>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BibEntry {
    /// Citation key, as written.
    pub key: String,
    /// Entry type, lowercased (`article`, `inproceedings`, …).
    #[serde(rename = "type")]
    pub kind: String,
    /// Field names lowercased; values without outer braces/quotes, inner TeX kept.
    #[serde(serialize_with = "serialize_fields")]
    pub fields: Fields,
    /// 1-based line of the `@`.
    pub line: u32,
    /// The entry exactly as written.
    pub raw: String,
    /// Source file, when the caller knows it (relative to the project root).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

fn serialize_fields<S: Serializer>(fields: &Fields, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(fields.len()))?;
    for (name, value) in fields {
        map.serialize_entry(name, value)?;
    }
    map.end()
}

impl BibEntry {
    /// The value of a field (names are lowercase).
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BibParseIssue {
    pub line: u32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BibParseResult {
    pub entries: Vec<BibEntry>,
    pub issues: Vec<BibParseIssue>,
}

const MONTHS: [(&str, &str); 12] = [
    ("jan", "January"),
    ("feb", "February"),
    ("mar", "March"),
    ("apr", "April"),
    ("may", "May"),
    ("jun", "June"),
    ("jul", "July"),
    ("aug", "August"),
    ("sep", "September"),
    ("oct", "October"),
    ("nov", "November"),
    ("dec", "December"),
];

struct ParseError {
    message: String,
    pos: usize,
}

type Parsed<T> = Result<T, ParseError>;

fn fail<T>(message: String, pos: usize) -> Parsed<T> {
    Err(ParseError { message, pos })
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    entry_start: usize,
    line_starts: Vec<usize>,
    macros: HashMap<String, String>,
    entries: Vec<BibEntry>,
    issues: Vec<BibParseIssue>,
    seen_keys: HashMap<String, u32>,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Self {
            text,
            pos: 0,
            entry_start: 0,
            line_starts,
            macros: MONTHS
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            entries: Vec::new(),
            issues: Vec::new(),
            seen_keys: HashMap::new(),
        }
    }

    fn line_of(&self, pos: usize) -> u32 {
        let n = self.line_starts.partition_point(|&s| s <= pos);
        u32::try_from(n.max(1)).unwrap_or(u32::MAX)
    }

    /// The character at the cursor.
    fn cur(&self) -> Option<char> {
        self.text.get(self.pos..).and_then(|t| t.chars().next())
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    fn advance(&mut self) {
        if let Some(c) = self.cur() {
            self.pos += c.len_utf8();
        } else {
            self.pos += 1;
        }
    }

    fn run(&mut self) {
        while self.skip_to_at() {
            let start = self.pos;
            if let Err(err) = self.parse_item(start) {
                let key = self.key_hint(start);
                self.issues.push(BibParseIssue {
                    line: self.line_of(err.pos),
                    message: err.message,
                    key,
                });
                self.pos = self.resync_from(start + 1);
            }
        }
    }

    /// Outside entries everything is a comment; `%` lines are skipped so `% @article{…` stays
    /// inert.
    fn skip_to_at(&mut self) -> bool {
        while !self.at_end() {
            match self.cur() {
                Some('@') => return true,
                Some('%') => {
                    self.pos = self.text[self.pos..]
                        .find('\n')
                        .map_or(self.text.len(), |nl| self.pos + nl + 1);
                }
                _ => self.advance(),
            }
        }
        false
    }

    /// Next `@` at the start of a line (after optional indentation).
    fn resync_from(&self, from: usize) -> usize {
        let bytes = self.text.as_bytes();
        let mut i = from;
        while i < bytes.len() {
            let Some(nl) = self.text[i..].find('\n') else {
                break;
            };
            let mut j = i + nl + 1;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'@' {
                return j;
            }
            i += nl + 1;
        }
        self.text.len()
    }

    /// `^@\s*[A-Za-z]+\s*[{(]\s*([^\s,{}()=]+)\s*,` on the next 300 UTF-16 units.
    fn key_hint(&self, start: usize) -> Option<String> {
        let mut units = 0;
        let mut end = start;
        for c in self.text[start..].chars() {
            if units + c.len_utf16() > 300 {
                break;
            }
            units += c.len_utf16();
            end += c.len_utf8();
        }
        let window = &self.text[start..end];
        let mut chars = window.chars().peekable();
        let skip_ws = |chars: &mut std::iter::Peekable<std::str::Chars>| {
            while chars.peek().is_some_and(|c| is_js_space(*c)) {
                chars.next();
            }
        };
        if chars.next() != Some('@') {
            return None;
        }
        skip_ws(&mut chars);
        let mut letters = 0;
        while chars.peek().is_some_and(char::is_ascii_alphabetic) {
            chars.next();
            letters += 1;
        }
        if letters == 0 {
            return None;
        }
        skip_ws(&mut chars);
        if !matches!(chars.next(), Some('{' | '(')) {
            return None;
        }
        skip_ws(&mut chars);
        let mut key = String::new();
        while let Some(&c) = chars.peek() {
            if is_js_space(c) || matches!(c, ',' | '{' | '}' | '(' | ')' | '=') {
                break;
            }
            key.push(c);
            chars.next();
        }
        if key.is_empty() {
            return None;
        }
        skip_ws(&mut chars);
        (chars.next() == Some(',')).then_some(key)
    }

    fn parse_item(&mut self, start: usize) -> Parsed<()> {
        self.entry_start = start;
        self.pos += 1; // '@'
        self.skip_ws();
        let kind = self
            .read_while(|c| c.is_ascii_alphabetic() || c == '_' || c == '-')
            .to_lowercase();
        if kind.is_empty() {
            return fail("expected an entry type after `@`".to_string(), self.pos);
        }
        self.skip_ws();
        if kind == "comment" {
            self.skip_comment();
            return Ok(());
        }
        let open = self.cur();
        if open != Some('{') && open != Some('(') {
            return fail(format!("expected `{{` after `@{kind}`"), self.pos);
        }
        let close = if open == Some('{') { '}' } else { ')' };
        self.pos += 1;
        match kind.as_str() {
            "preamble" => {
                self.parse_value(close)?;
                self.expect_close(close, start, None)
            }
            "string" => self.parse_string(close, start),
            _ => self.parse_entry(&kind, close, start),
        }
    }

    fn skip_comment(&mut self) {
        let open = self.cur();
        if open == Some('{') || open == Some('(') {
            let close = if open == Some('{') { '}' } else { ')' };
            let mut depth = 0;
            while let Some(c) = self.cur() {
                if Some(c) == open {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                    if depth == 0 {
                        self.pos += 1;
                        return;
                    }
                }
                self.advance();
            }
            return;
        }
        self.pos = self.text[self.pos.min(self.text.len())..]
            .find('\n')
            .map_or(self.text.len(), |nl| self.pos + nl + 1);
    }

    fn parse_string(&mut self, close: char, start: usize) -> Parsed<()> {
        self.skip_ws_and_comments();
        let name = self
            .read_while(|c| {
                !is_js_space(c) && !matches!(c, '=' | '#' | '{' | '}' | '(' | ')' | ',' | '"')
            })
            .to_lowercase();
        if name.is_empty() {
            return fail("expected a macro name in `@string`".to_string(), self.pos);
        }
        self.skip_ws_and_comments();
        if self.cur() != Some('=') {
            return fail("expected `=` in `@string`".to_string(), self.pos);
        }
        self.pos += 1;
        let value = self.parse_value(close)?;
        self.macros.insert(name, value);
        self.expect_close(close, start, None)
    }

    fn parse_entry(&mut self, kind: &str, close: char, start: usize) -> Parsed<()> {
        self.skip_ws();
        let key = if close == '}' {
            self.read_while(|c| !is_js_space(c) && !matches!(c, ',' | '{' | '}'))
        } else {
            self.read_while(|c| !is_js_space(c) && !matches!(c, ',' | '(' | ')'))
        };
        if key.is_empty() {
            return fail(format!("`@{kind}` entry has no citation key"), self.pos);
        }
        let mut fields: Fields = Vec::new();
        self.skip_ws_and_comments();
        while self.cur() == Some(',') {
            self.pos += 1;
            self.skip_ws_and_comments();
            if self.cur() == Some(close) {
                break;
            }
            self.parse_field(&key, &mut fields, close)?;
            self.skip_ws_and_comments();
        }
        self.expect_close(close, start, Some(&key))?;
        let line = self.line_of(start);
        self.add_entry(BibEntry {
            key,
            kind: kind.to_string(),
            fields,
            line,
            raw: self.text[start..self.pos].to_string(),
            file: None,
        });
        Ok(())
    }

    fn parse_field(&mut self, key: &str, fields: &mut Fields, close: char) -> Parsed<()> {
        let at = self.pos;
        let name = self
            .read_while(|c| {
                !is_js_space(c)
                    && !matches!(c, '=' | ',' | '{' | '}' | '(' | ')' | '"' | '#' | '%' | '@')
            })
            .to_lowercase();
        if name.is_empty() && self.cur() == Some('@') {
            return fail(
                format!("`{key}` is not closed (missing `{close}` before the next entry)"),
                self.entry_start,
            );
        }
        if name.is_empty() {
            let shown = self.cur().map_or("end of file".to_string(), String::from);
            return fail(format!("unexpected `{shown}` in `{key}`"), at);
        }
        self.skip_ws_and_comments();
        if self.cur() != Some('=') {
            return fail(
                format!("field `{name}` in `{key}` has no `=` (missing comma?)"),
                at,
            );
        }
        self.pos += 1;
        let value = trim(&self.parse_value(close)?).to_string();
        if fields.iter().any(|(n, _)| *n == name) {
            self.issues.push(BibParseIssue {
                line: self.line_of(at),
                key: Some(key.to_string()),
                message: format!("duplicate field `{name}` in `{key}`; the first one is used"),
            });
            return Ok(());
        }
        fields.push((name, value));
        Ok(())
    }

    fn add_entry(&mut self, entry: BibEntry) {
        let folded = entry.key.to_lowercase();
        if let Some(previous) = self.seen_keys.get(&folded) {
            self.issues.push(BibParseIssue {
                line: entry.line,
                key: Some(entry.key.clone()),
                message: format!(
                    "duplicate key `{}` (first defined on line {previous}); this entry is ignored",
                    entry.key
                ),
            });
            return;
        }
        self.seen_keys.insert(folded, entry.line);
        self.entries.push(entry);
    }

    /// value := part ('#' part)*, part := {…} | "…" | digits | macro
    fn parse_value(&mut self, close: char) -> Parsed<String> {
        let mut out = String::new();
        loop {
            self.skip_ws_and_comments();
            out.push_str(&self.parse_part(close)?);
            self.skip_ws_and_comments();
            if self.cur() != Some('#') {
                break;
            }
            self.pos += 1;
        }
        // Whitespace collapses; only field values are trimmed, so `@string` pieces keep their
        // spaces.
        Ok(collapse_whitespace(&out))
    }

    fn parse_part(&mut self, close: char) -> Parsed<String> {
        let c = self.cur();
        if c == Some('{') {
            return self.read_braced();
        }
        if c == Some('"') {
            return self.read_quoted();
        }
        let word = if close == '}' {
            self.read_while(|c| {
                !is_js_space(c) && !matches!(c, ',' | '#' | '{' | '}' | '"' | '%' | '=')
            })
        } else {
            self.read_while(|c| {
                !is_js_space(c) && !matches!(c, ',' | '#' | '{' | '}' | '(' | ')' | '"' | '%' | '=')
            })
        };
        if word.is_empty() {
            let shown = c.map_or("end of file".to_string(), String::from);
            return fail(format!("expected a value, found `{shown}`"), self.pos);
        }
        if word.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(word);
        }
        if let Some(value) = self.macros.get(&word.to_lowercase()) {
            return Ok(value.clone());
        }
        self.issues.push(BibParseIssue {
            line: self.line_of(self.pos),
            message: format!("undefined macro `{word}` (kept as text)"),
            key: None,
        });
        Ok(word)
    }

    fn read_braced(&mut self) -> Parsed<String> {
        let start = self.pos + 1;
        let mut depth = 0;
        while let Some(c) = self.cur() {
            if c == '\\' {
                self.advance();
                self.advance();
                continue;
            }
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
                if depth == 0 {
                    self.pos += 1;
                    return Ok(self.text[start..self.pos - 1].to_string());
                }
            }
            self.advance();
        }
        self.pos = self.pos.max(self.text.len());
        fail("unbalanced braces in field value".to_string(), start - 1)
    }

    fn read_quoted(&mut self) -> Parsed<String> {
        let start = self.pos + 1;
        let mut depth = 0;
        self.pos = start;
        while let Some(c) = self.cur() {
            if c == '\\' {
                self.advance();
                self.advance();
                continue;
            }
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
            } else if c == '"' && depth == 0 {
                self.pos += 1;
                return Ok(self.text[start..self.pos - 1].to_string());
            }
            self.advance();
        }
        self.pos = self.pos.max(self.text.len());
        fail("unterminated quoted field value".to_string(), start - 1)
    }

    fn expect_close(&mut self, close: char, start: usize, key: Option<&str>) -> Parsed<()> {
        self.skip_ws_and_comments();
        if self.cur() == Some(close) {
            self.pos += 1;
            return Ok(());
        }
        let what = key.map_or("entry".to_string(), |k| format!("`{k}`"));
        if self.at_end() || self.cur() == Some('@') {
            return fail(format!("{what} is not closed (missing `{close}`)"), start);
        }
        let shown = self.cur().map_or(String::new(), String::from);
        fail(
            format!("unexpected `{shown}` in {what} (missing comma or `{close}`?)"),
            self.pos,
        )
    }

    fn read_while(&mut self, accept: impl Fn(char) -> bool) -> String {
        let start = self.pos;
        while let Some(c) = self.cur() {
            if !accept(c) {
                break;
            }
            self.pos += c.len_utf8();
        }
        self.text[start..self.pos].to_string()
    }

    fn skip_ws(&mut self) {
        while self.cur().is_some_and(is_js_space) {
            self.advance();
        }
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            self.skip_ws();
            if self.cur() != Some('%') {
                return;
            }
            self.pos = self.text[self.pos..]
                .find('\n')
                .map_or(self.text.len(), |nl| self.pos + nl + 1);
        }
    }
}

fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if is_js_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// Parses a .bib file and reports problems (malformed entries are skipped, not fatal).
pub fn parse_bib_with_issues(text: &str) -> BibParseResult {
    let mut parser = Parser::new(text);
    parser.run();
    BibParseResult {
        entries: parser.entries,
        issues: parser.issues,
    }
}

/// Parses a .bib file. Malformed entries are skipped; use [`parse_bib_with_issues`] to see why.
pub fn parse_bib(text: &str) -> Vec<BibEntry> {
    parse_bib_with_issues(text).entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries_strings_and_issues() {
        let text = "% @article{no,}\n@string{me = \"Me\"}\n@article{k1,\n  author = me # \" and You\",\n  year = 2020,\n  month = mar,\n  title = {A {B} c},\n}\n@article{k1, title={dup}}\n@article{broken, title = {x}\n@book{k2, title = \"T\"}\n";
        let result = parse_bib_with_issues(text);
        let keys: Vec<&str> = result.entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["k1", "k2"]);
        let first = &result.entries[0];
        assert_eq!(first.get("author"), Some("Me and You"));
        assert_eq!(first.get("month"), Some("March"));
        assert_eq!(first.get("title"), Some("A {B} c"));
        assert_eq!(first.line, 3);
        assert_eq!(result.issues.len(), 2);
        assert!(result.issues[0].message.contains("duplicate key"));
        assert!(result.issues[1].message.contains("not closed"));
    }
}
