//! JavaScript string semantics the port relies on: the `\s` set, `trim`, UTF-16 units.

/// The characters JavaScript's `\s` matches, as a regex class body (no brackets).
pub const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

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

pub fn is_space_unit(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_js_space)
}

/// `units.trim()` on UTF-16 units.
pub fn trim_units(units: &[u16]) -> &[u16] {
    let start = units
        .iter()
        .position(|&u| !is_space_unit(u))
        .unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|&u| !is_space_unit(u))
        .map_or(start, |i| i + 1);
    &units[start..end]
}

/// `units.replace(/\s+/g, ' ')`.
pub fn collapse_space(units: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(units.len());
    let mut in_run = false;
    for &u in units {
        if is_space_unit(u) {
            if !in_run {
                out.push(u16::from(b' '));
            }
            in_run = true;
        } else {
            out.push(u);
            in_run = false;
        }
    }
    out
}

pub fn lossy(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}
