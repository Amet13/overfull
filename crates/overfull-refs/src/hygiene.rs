//! The pure parts of the entry hygiene rules of `refs/extra.ts`: `truncatesAuthors` and
//! `unprotectedAcronyms` (docs/design/rust-rewrite.md, phase 4). JavaScript's `/i` is
//! ASCII-only here (no `u` flag) and its `\s` is the set in `ids::is_js_space`.

use crate::ids::is_js_space;

/// `text` without its last `tail.len()` bytes when they equal `tail`, ignoring ASCII case.
fn strip_ci<'a>(text: &'a str, tail: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(tail.len())?;
    let bytes = text.as_bytes();
    if !bytes[at..].eq_ignore_ascii_case(tail.as_bytes()) || !text.is_char_boundary(at) {
        return None;
    }
    Some(&text[..at])
}

fn ends_with_space(text: &str) -> bool {
    text.chars().next_back().is_some_and(is_js_space)
}

/// True when an `author` field ends the list with `and others`, `et al.` or an ellipsis.
/// Braced names (`{Open et al Team}`) are left alone.
#[must_use]
pub fn truncates_authors(author: &str) -> bool {
    let mut top = String::new();
    let mut depth = 0usize;
    for c in author.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => top.push(c),
            _ => {}
        }
    }
    let t = top.trim_matches(is_js_space);
    ends_and_others(t) || ends_et_al(t) || t.ends_with("...") || t.ends_with('…')
}

/// /(?:^|\s)and\s+others$/i
fn ends_and_others(t: &str) -> bool {
    let Some(rest) = strip_ci(t, "others").filter(|r| ends_with_space(r)) else {
        return false;
    };
    strip_ci(rest.trim_end_matches(is_js_space), "and")
        .is_some_and(|before| before.is_empty() || ends_with_space(before))
}

/// /(?:^|[\s,])et\.?\s+al\.?$/i
fn ends_et_al(t: &str) -> bool {
    let rest = t.strip_suffix('.').unwrap_or(t);
    let Some(rest) = strip_ci(rest, "al").filter(|r| ends_with_space(r)) else {
        return false;
    };
    let rest = rest.trim_end_matches(is_js_space);
    let rest = rest.strip_suffix('.').unwrap_or(rest);
    strip_ci(rest, "et")
        .is_some_and(|before| before.is_empty() || ends_with_space(before) || before.ends_with(','))
}

/// Acronyms and mixed-case names (`BERT`, `GPT-4`, `ImageNet`) outside braces in a `title`.
/// Math, commands and braced text are skipped, and so is a title written in capitals.
#[must_use]
pub fn unprotected_acronyms(title: &str) -> Vec<String> {
    let chars: Vec<char> = title.chars().collect();
    let mut top = String::new();
    let mut depth = 0usize;
    let mut math = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 1;
            // JavaScript skips one UTF-16 unit: after an astral character only its low
            // surrogate follows, which is not a letter, so no letters are skipped.
            let astral = chars.get(i).is_some_and(|c| u32::from(*c) > 0xFFFF);
            while !astral && i + 1 < chars.len() && chars[i + 1].is_ascii_alphabetic() {
                i += 1;
            }
            top.push(' ');
        } else if c == '$' {
            math = !math;
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth = depth.saturating_sub(1);
        } else {
            top.push(if depth == 0 && !math { c } else { ' ' });
        }
        i += 1;
    }
    let letters: String = top.chars().filter(char::is_ascii_alphabetic).collect();
    if letters.len() > 3 && letters.chars().all(|c| c.is_ascii_uppercase()) {
        return Vec::new();
    }
    let mut found: Vec<String> = Vec::new();
    for word in top.split(|c: char| !c.is_ascii_alphanumeric()) {
        if word.chars().filter(char::is_ascii_uppercase).count() >= 2
            && !found.iter().any(|w| w == word)
        {
            found.push(word.to_string());
        }
    }
    found
}
