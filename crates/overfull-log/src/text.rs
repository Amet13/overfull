//! Small helpers that reproduce JavaScript string semantics the parser relies on:
//! UTF-16 lengths and offsets, the JavaScript whitespace set, and number conversion.

use serde_json::{Number, Value};

/// The characters JavaScript's `\s` matches, as a regex class body (no brackets).
pub const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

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

/// `text.slice(units)`, starting on a character boundary.
pub fn skip_units(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (i, c) in text.char_indices() {
        if used >= units {
            return &text[i..];
        }
        used += c.len_utf16();
    }
    ""
}

/// `Number(text)` for text that matched a digit pattern, as a JSON value.
///
/// Whole numbers become integers, as `JSON.stringify` prints them; text that is not a
/// number gives `null`, as `JSON.stringify(NaN)` does.
pub fn js_number(text: &str) -> Value {
    match text.parse::<f64>() {
        Ok(n) if n.is_finite() => {
            if n.fract() == 0.0 && n.abs() < 9.007_199_254_740_992e15 {
                #[allow(clippy::cast_possible_truncation)]
                Value::Number(Number::from(n as i64))
            } else {
                Number::from_f64(n).map_or(Value::Null, Value::Number)
            }
        }
        _ => Value::Null,
    }
}

/// `Number(text)` for a run of digits, saturating at `u32::MAX`.
pub fn js_u32(text: &str) -> u32 {
    text.parse::<u64>()
        .map_or(u32::MAX, |n| u32::try_from(n).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_json_stringify() {
        assert_eq!(js_number("12"), serde_json::json!(12));
        assert_eq!(js_number("12.0"), serde_json::json!(12));
        assert_eq!(js_number("-0"), serde_json::json!(0));
        assert_eq!(js_number("202.37006"), serde_json::json!(202.37006));
        assert_eq!(js_number("1.2.3"), Value::Null);
    }

    #[test]
    fn unit_offsets_follow_utf16() {
        assert_eq!(utf16_len("a😀"), 3);
        assert_eq!(truncate_units("aé😀b", 2), "aé");
        assert_eq!(skip_units("aé😀b", 2), "😀b");
        assert_eq!(skip_units("ab", 5), "");
    }

    #[test]
    fn js_whitespace_differs_from_unicode() {
        assert!(is_js_space('\u{FEFF}'));
        assert!(!is_js_space('\u{85}'));
        assert_eq!(trim("\u{FEFF} x \n"), "x");
    }
}
