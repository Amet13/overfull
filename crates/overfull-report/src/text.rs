//! JavaScript string semantics the ported code relies on.

use regex::Regex;

/// The characters JavaScript's `\s` matches, as a regex class body (no brackets).
pub const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// Compiles a pattern whose `{WS}` placeholder stands for JavaScript's `\s` class body.
///
/// # Panics
/// On an invalid pattern; patterns are literals in this crate.
pub fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{WS}", WS)).expect("valid pattern")
}

/// JavaScript whitespace (`\s`, `String.prototype.trim`).
pub fn is_js_space(c: char) -> bool {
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
}

/// Length in UTF-16 code units, as JavaScript's `.length`.
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `text.slice(0, units)`, cutting on a character boundary.
pub fn truncate_units(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (i, c) in text.char_indices() {
        if used + c.len_utf16() > units {
            return &text[..i];
        }
        used += c.len_utf16();
    }
    text
}
