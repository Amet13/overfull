//! The `venue.leftoversAllow` list, ported from `leftover-allow.ts`: macros and words the
//! author keeps on purpose. An entry with a backslash (`\todo`) allows that macro, a bare
//! word (`XXX`) that word, case-sensitively, matched against the text a rule matched.

use std::collections::HashSet;

fn is_letter(b: u8) -> bool {
    b.is_ascii_alphabetic()
}

/// Tokens of a matched snippet: its macros (with the backslash) and its words.
fn tokens(text: &str) -> HashSet<&str> {
    let b = text.as_bytes();
    let mut out = HashSet::new();
    let mut i = 0;
    while i < b.len() {
        let macro_start =
            b[i] == b'\\' && b.get(i + 1).is_some_and(|c| is_letter(*c) || *c == b'@');
        if macro_start {
            let mut j = i + 1;
            while j < b.len() && (is_letter(b[j]) || b[j] == b'@') {
                j += 1;
            }
            out.insert(&text[i..j]);
            // The words inside the macro name.
            let mut k = i + 1;
            while k < j {
                if is_letter(b[k]) {
                    let s = k;
                    while k < j && is_letter(b[k]) {
                        k += 1;
                    }
                    out.insert(&text[s..k]);
                } else {
                    k += 1;
                }
            }
            i = j;
        } else if is_letter(b[i]) {
            let s = i;
            while i < b.len() && is_letter(b[i]) {
                i += 1;
            }
            out.insert(&text[s..i]);
        } else {
            i += 1;
        }
    }
    out
}

/// True when `text` contains an allowed macro or word.
#[must_use]
pub fn is_allowed(text: &str, allow: &[String]) -> bool {
    if allow.is_empty() {
        return false;
    }
    let have = tokens(text);
    allow.iter().any(|entry| have.contains(entry.as_str()))
}
