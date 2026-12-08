//! Small helpers that reproduce JavaScript string semantics the parser relies on:
//! UTF-16 lengths and offsets, the JavaScript whitespace set, and number conversion.

use regex::Regex;
use serde_json::{Number, Value};

/// The characters JavaScript's `\s` matches, as a regex class body (no brackets).
pub const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// Compiles a regex whose `{WS}` placeholder stands for JavaScript's `\s` class body.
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

/// A JSON number for `n`, printed as `JSON.stringify` prints it (whole numbers without a fraction).
pub fn f64_value(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.007_199_254_740_992e15 {
        #[allow(clippy::cast_possible_truncation)]
        Value::Number(Number::from(n as i64))
    } else {
        Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// `n.toFixed(1)`: round half up on the exact binary value.
pub fn to_fixed_1(n: f64) -> String {
    let magnitude = n.abs();
    let exact = format!("{magnitude:.60}");
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let (first, rest) = fraction.split_at(1.min(fraction.len()));
    let tie = rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0');
    let text = if tie {
        let tenths: u64 = format!("{whole}{first}").parse().unwrap_or(0) + 1;
        format!("{}.{}", tenths / 10, tenths % 10)
    } else {
        format!("{magnitude:.1}")
    };
    if n < 0.0 && text.bytes().any(|b| b != b'0' && b != b'.') {
        format!("-{text}")
    } else {
        text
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
    fn to_fixed_rounds_half_up_on_exact_ties() {
        assert_eq!(to_fixed_1(202.37006), "202.4");
        assert_eq!(to_fixed_1(12.25), "12.3");
        assert_eq!(to_fixed_1(0.15), "0.1");
        assert_eq!(to_fixed_1(3.0), "3.0");
        assert_eq!(to_fixed_1(0.05), "0.1");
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
