//! TeX to plain text, for matching and display (ported from `bib/tex.ts`). Not a TeX
//! interpreter: it knows the markup that appears in bibliography fields (accents, escapes,
//! font commands, inline math, dashes) and drops everything else.

use crate::tex_data::{
    GREEK_MAP, LETTER_ACCENTS, LOGOS, MATH_OPERATORS, NAMED_SYMBOLS, SPECIAL_LETTERS,
    SYMBOL_ACCENTS,
};
use crate::text::{re, trim};
use regex::{Captures, Regex};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

fn table(pairs: &'static [(&str, &str)], key: &str) -> Option<&'static str> {
    pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn accent(base: &str, mark: &str) -> String {
    let letter = match base {
        "\\i" => "i",
        "\\j" => "j",
        other => other,
    };
    format!("{letter}{mark}").nfc().collect()
}

static ESCAPED: LazyLock<Regex> = LazyLock::new(|| re(r"\\([{}$&%#_])"));
static SYMBOL_ACCENT: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"\\([`'^"~=.])[{WS}]*(?:\{[{WS}]*(\\[ij]|[A-Za-z])[{WS}]*\}|(\\[ij])|([A-Za-z]))"#)
});
static LETTER_ACCENT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\\([uvHckrdbt])(?:[{WS}]*\{[{WS}]*(\\[ij]|[A-Za-z])[{WS}]*\}|[{WS}]+(\\[ij]|[A-Za-z]))")
});
static COMMAND: LazyLock<Regex> = LazyLock::new(|| re(r"\\([A-Za-z]+|[,; ])\*?(\{\})?( ?)"));
static WS_RUN: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]+"));

/// Replaces every match for which `replace` gives a value. A match it rejects counts as no
/// match at that position (the search resumes one character later); this stands in for the
/// look-ahead assertions of the TypeScript patterns.
fn replace_where(
    pattern: &Regex,
    text: &str,
    mut replace: impl FnMut(&Captures) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while from <= text.len() {
        let Some(caps) = pattern.captures_at(text, from) else {
            break;
        };
        let whole = caps.get(0).expect("whole match");
        match replace(&caps) {
            Some(replacement) => {
                out.push_str(&text[copied..whole.start()]);
                out.push_str(&replacement);
                copied = whole.end();
                from = if whole.end() == whole.start() {
                    whole.end() + 1
                } else {
                    whole.end()
                };
            }
            None => from = whole.start() + 1,
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// True when the text after the match continues with an ASCII letter (the `(?![A-Za-z])`
/// look-ahead of the accent patterns).
fn letter_follows(text: &str, caps: &Captures) -> bool {
    let end = caps.get(0).map_or(0, |m| m.end());
    text[end..].starts_with(|c: char| c.is_ascii_alphabetic())
}

fn replace_accents(s: &str) -> String {
    let after_symbols = replace_where(&SYMBOL_ACCENT, s, |m| {
        let base = m.get(2).or_else(|| m.get(3)).or_else(|| m.get(4))?.as_str();
        if m.get(3).is_some() && letter_follows(s, m) {
            return None;
        }
        Some(accent(base, table(SYMBOL_ACCENTS, &m[1]).unwrap_or("")))
    });
    replace_where(&LETTER_ACCENT, &after_symbols, |m| {
        let base = m.get(2).or_else(|| m.get(3))?;
        if m.get(3).is_some_and(|g| g.as_str().starts_with('\\'))
            && letter_follows(&after_symbols, m)
        {
            return None;
        }
        Some(accent(
            base.as_str(),
            table(LETTER_ACCENTS, &m[1]).unwrap_or(""),
        ))
    })
}

fn replace_commands(s: &str) -> String {
    COMMAND
        .replace_all(s, |m: &Captures| {
            let name = &m[1];
            let empty = m.get(2).is_some();
            let space = m.get(3).map_or("", |g| g.as_str());
            // TeX skips the space after a control word, so `\TeX book` is one word too (but
            // not after `\TeX{}`).
            if let Some(logo) = table(LOGOS, name) {
                return format!("{logo}{}", if empty { space } else { "" });
            }
            let keep = |text: &str| format!("{text}{space}");
            if let Some(t) = table(SPECIAL_LETTERS, name) {
                return keep(t);
            }
            if let Some(t) = table(GREEK_MAP, name) {
                return keep(t);
            }
            if let Some(t) = table(NAMED_SYMBOLS, name) {
                return keep(t);
            }
            if MATH_OPERATORS.contains(&name) {
                return keep(name);
            }
            // Font and structure commands (\emph, \textbf, \mathrm, \url…): the command goes,
            // its `{argument}` stays (braces are removed later).
            space.to_string()
        })
        .into_owned()
}

/// Strips TeX markup from a bibliography field value.
///
/// `{\"o}` gives `ö`, `\'e` gives `é`, `\&` gives `&`, `\emph{x}` gives `x`, `--` gives `–`,
/// `$\alpha$` gives `α`. Braces and math delimiters are removed and whitespace is collapsed.
pub fn tex_to_plain(s: &str) -> String {
    // Private-use placeholders so escaped characters survive brace stripping.
    let mut out = ESCAPED
        .replace_all(s, |m: &Captures| match &m[1] {
            "{" => "\u{e000}".to_string(),
            "}" => "\u{e001}".to_string(),
            "$" => "\u{e002}".to_string(),
            other => other.to_string(),
        })
        .into_owned();
    out = out.replace("\\\\", " ");
    out = replace_accents(&out);
    out = replace_commands(&out);
    out = out
        .replace("---", "—")
        .replace("--", "–")
        .replace("``", "\"")
        .replace("''", "\"")
        .replace('~', " ")
        .replace(['{', '}', '$'], "")
        .replace('\u{e000}', "{")
        .replace('\u{e001}', "}")
        .replace('\u{e002}', "$");
    let collapsed = WS_RUN.replace_all(&out, " ");
    trim(&collapsed).nfc().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tex_markup() {
        assert_eq!(tex_to_plain(r#"{\"o}"#), "ö");
        assert_eq!(tex_to_plain(r"\'e"), "é");
        assert_eq!(tex_to_plain(r"\'\i"), "í");
        assert_eq!(tex_to_plain(r"\v{c}"), "č");
        assert_eq!(tex_to_plain(r"AT\&T 100\% \emph{x}"), "AT&T 100% x");
        assert_eq!(tex_to_plain("a---b--c"), "a—b–c");
        assert_eq!(
            tex_to_plain(r"$\alpha$ and The {\TeX}book"),
            "α and The TeXbook"
        );
        assert_eq!(tex_to_plain(r"\{x\}"), "{x}");
    }
}
