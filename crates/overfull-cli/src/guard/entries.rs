//! `guard/entries.ts`: comparing two versions of a .bib file by their entries.

use crate::text::is_js_space;
use overfull_bib::{BibEntry, parse_bib_with_issues};
use std::collections::HashMap;

/// Compares two strings the way `Array.prototype.sort` does: by UTF-16 code units.
#[must_use]
pub fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `s.replace(/\s+/g, ' ').trim()`.
fn ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for c in s.chars() {
        if is_js_space(c) {
            in_ws = true;
        } else {
            if in_ws {
                out.push(' ');
            }
            in_ws = false;
            out.push(c);
        }
    }
    // A run at either end is dropped by the trim.
    out
}

/// Entry text with whitespace and field order removed, so only real changes differ.
#[must_use]
pub fn canonical_entry(e: &BibEntry) -> String {
    let mut fields: Vec<String> = e
        .fields
        .iter()
        .map(|(k, v)| format!("{k}={}", ws(v)))
        .collect();
    fields.sort_by(|a, b| utf16_cmp(a, b));
    format!(
        "{}\u{0}{}\u{0}{}",
        e.kind.to_lowercase(),
        e.key,
        fields.join("\u{1}")
    )
}

/// True when every entry in `after` is an entry of `before`, unchanged (whitespace and field
/// order aside), and `after` has no more unparsable entries than `before`. So the change can
/// only have removed entries.
#[must_use]
pub fn only_removes_entries(before: &str, after: &str) -> bool {
    let b = parse_bib_with_issues(before);
    let a = parse_bib_with_issues(after);
    if a.issues.len() > b.issues.len() {
        return false;
    }
    let mut left: HashMap<String, usize> = HashMap::new();
    for e in &b.entries {
        *left.entry(canonical_entry(e)).or_insert(0) += 1;
    }
    for e in &a.entries {
        match left.get_mut(&canonical_entry(e)) {
            Some(n) if *n > 0 => *n -= 1,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIB: &str =
        "@article{a,\n  title = {T  x},\n  year = {2020},\n}\n\n@book{b,\n  title = {U},\n}\n";

    #[test]
    fn removal_only() {
        assert!(only_removes_entries(BIB, "@book{b,\n  title = {U},\n}\n"));
        assert!(only_removes_entries(BIB, ""));
        assert!(!only_removes_entries("", BIB));
        assert!(only_removes_entries(
            BIB,
            "@article{a, year={2020}, title={T x}}\n"
        ));
        assert!(!only_removes_entries(
            BIB,
            &format!("{BIB}@book{{c, title={{N}}}}")
        ));
    }
}
