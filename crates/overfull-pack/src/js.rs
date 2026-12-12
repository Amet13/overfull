//! JavaScript details shared by the two modules.

use serde::Serializer;
use std::cmp::Ordering;

/// The JavaScript whitespace set (`\s`, `trim()`), as a regex class body.
pub const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

pub fn is_space(c: char) -> bool {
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

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// The length of `s` in UTF-16 units, like `String.prototype.length`.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// String order of JavaScript's `<` and default `sort()`: by UTF-16 code units.
pub fn cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `Number.prototype.toFixed` for the sizes used here: ties round away from zero, where
/// Rust's formatting rounds them to even.
pub fn to_fixed(x: f64, digits: usize) -> String {
    if x == 0.0 {
        return format!("{:.*}", digits, 0.0);
    }
    let negative = x < 0.0;
    let long = format!("{:.*}", digits + 30, x.abs());
    let (int, frac) = long.split_once('.').unwrap_or((long.as_str(), ""));
    let tail = &frac[digits..];
    let mut out = if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
        // A tie: increment the kept digits as a decimal string.
        let mut digs: Vec<u8> = format!("{int}{}", &frac[..digits]).into_bytes();
        let mut k = digs.len();
        loop {
            if k == 0 {
                digs.insert(0, b'1');
                break;
            }
            k -= 1;
            if digs[k] == b'9' {
                digs[k] = b'0';
            } else {
                digs[k] += 1;
                break;
            }
        }
        let s = String::from_utf8(digs).expect("ascii");
        let cut = s.len() - digits;
        if digits == 0 {
            s
        } else {
            format!("{}.{}", &s[..cut], &s[cut..])
        }
    } else {
        format!("{:.*}", digits, x.abs())
    };
    if negative {
        out.insert(0, '-');
    }
    out
}

/// Serializes a size like JSON.stringify: integral values as integers.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub fn ser_num<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.0e15 {
        #[allow(clippy::cast_possible_truncation)]
        s.serialize_i64(*n as i64)
    } else {
        s.serialize_f64(*n)
    }
}
