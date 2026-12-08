//! JavaScript string semantics the ported code relies on.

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

/// `String.prototype.trim`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// The JavaScript whitespace class body, for regex patterns written with `{WS}`.
pub const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// Compiles a pattern whose `{WS}` placeholder stands for JavaScript's `\s` class body.
///
/// # Panics
/// On an invalid pattern; patterns are literals in this crate.
pub fn re(pattern: &str) -> regex::Regex {
    regex::Regex::new(&pattern.replace("{WS}", WS)).expect("valid pattern")
}
