//! BibTeX name lists (ported from `bib/names.ts`).

use crate::tex::tex_to_plain;
use crate::text::{is_js_space, re, trim};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PersonName {
    /// Family name incl. von/jr parts, TeX stripped (`Erdős`, `van der Aalst`).
    pub family: String,
    pub given: String,
    /// True for `{ATLAS Collaboration}`-style corporate authors.
    pub corporate: bool,
}

#[derive(Clone, Copy)]
enum Separator {
    /// `,`
    Comma,
    /// A run of whitespace.
    Space,
    /// A run of whitespace, `and`, a run of whitespace (case-insensitive).
    And,
}

/// Length in bytes of the separator at the start of `rest`, if it matches there.
fn separator_len(sep: Separator, rest: &str) -> Option<usize> {
    let ws_run = |s: &str| s.len() - s.trim_start_matches(is_js_space).len();
    match sep {
        Separator::Comma => rest.starts_with(',').then_some(1),
        Separator::Space => {
            let n = ws_run(rest);
            (n > 0).then_some(n)
        }
        Separator::And => {
            let lead = ws_run(rest);
            if lead == 0 {
                return None;
            }
            let after = &rest[lead..];
            let word = after.get(..3)?;
            if !word.eq_ignore_ascii_case("and") {
                return None;
            }
            let tail = ws_run(&after[3..]);
            (tail > 0).then_some(lead + 3 + tail)
        }
    }
}

/// Splits a string on a separator, ignoring matches inside braces. A separator that starts
/// with whitespace is only tried at the start of a whitespace run.
fn split_top_level(s: &str, sep: Separator) -> Vec<String> {
    let leading_space = matches!(sep, Separator::Space | Separator::And);
    let mut parts: Vec<&str> = Vec::new();
    let mut depth: i32 = 0;
    let mut last = 0;
    let mut previous: Option<char> = None;
    let mut skip_until = 0;
    for (i, c) in s.char_indices() {
        let prev = previous;
        previous = Some(c);
        if i < skip_until {
            continue;
        }
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
        } else if depth == 0 {
            if leading_space && prev.is_some_and(is_js_space) && is_js_space(c) && i > 0 {
                continue;
            }
            if let Some(len) = separator_len(sep, &s[i..]) {
                parts.push(&s[last..i]);
                skip_until = i + len;
                last = i + len;
            }
        }
    }
    parts.push(&s[last..]);
    parts
        .into_iter()
        .map(|p| trim(p).to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

static CORPORATE: LazyLock<Regex> = LazyLock::new(|| re(r"^\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\}$"));

fn parse_one(raw: &str) -> PersonName {
    let trimmed = trim(raw);
    if CORPORATE.is_match(trimmed) {
        return PersonName {
            family: tex_to_plain(trimmed),
            given: String::new(),
            corporate: true,
        };
    }
    let comma_parts = split_top_level(trimmed, Separator::Comma);
    if comma_parts.len() >= 2 {
        // "von Last, First" or "von Last, Jr, First"
        return PersonName {
            family: tex_to_plain(&comma_parts[0]),
            given: tex_to_plain(&comma_parts[comma_parts.len() - 1]),
            corporate: false,
        };
    }
    let words = split_top_level(trimmed, Separator::Space);
    if words.len() <= 1 {
        return PersonName {
            family: tex_to_plain(trimmed),
            given: String::new(),
            corporate: false,
        };
    }
    // "First von Last": the von part starts at the first lowercase word that is not the last
    // one.
    let mut split = words.len() - 1;
    for (i, word) in words.iter().enumerate().take(words.len() - 1).skip(1) {
        if word.starts_with(|c: char| c.is_ascii_lowercase()) {
            split = i;
            break;
        }
    }
    PersonName {
        family: tex_to_plain(&words[split..].join(" ")),
        given: tex_to_plain(&words[..split].join(" ")),
        corporate: false,
    }
}

/// Parses a BibTeX name list (`A and B and others`). `others` is dropped.
pub fn parse_names(field: Option<&str>) -> Vec<PersonName> {
    let Some(field) = field.filter(|f| !f.is_empty()) else {
        return Vec::new();
    };
    split_top_level(field, Separator::And)
        .iter()
        .filter(|n| n.to_lowercase() != "others")
        .map(|n| parse_one(n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_names() {
        let names = parse_names(Some(
            "Knuth, Donald E. and van der Aalst, Wil and {ATLAS Collaboration} and others",
        ));
        assert_eq!(names.len(), 3);
        assert_eq!(names[0].family, "Knuth");
        assert_eq!(names[0].given, "Donald E.");
        assert_eq!(names[1].family, "van der Aalst");
        assert!(names[2].corporate);
        let plain = parse_names(Some("Ludwig van Beethoven AND Jane Q. Public"));
        assert_eq!(plain[0].family, "van Beethoven");
        assert_eq!(plain[0].given, "Ludwig");
        assert_eq!(plain[1].family, "Public");
        assert_eq!(plain[1].given, "Jane Q.");
    }
}
