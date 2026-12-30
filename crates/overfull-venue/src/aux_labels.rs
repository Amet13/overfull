//! `\newlabel` lines of a `.aux` file, ported from `aux-file.ts`.

use crate::tex::{is_js_space, read_group};
use fancy_regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

/// A label from the `.aux`: the printed reference and page.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AuxLabel {
    /// The printed reference (e.g. `3.2`).
    #[serde(rename = "ref")]
    pub reference: String,
    /// The printed page (`\thepage`), e.g. `9` or `ix`.
    pub page: String,
}

static NEWLABEL: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(r"\\newlabel[\t\n\x0b\x0c\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]*\{").expect("regex")
});
static RELAX: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(r"\\relax[\t\n\x0b\x0c\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]*").expect("regex")
});
static PROTECT: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(r"\\protect[\t\n\x0b\x0c\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]*").expect("regex")
});

/// Parses `\newlabel{name}{{ref}{page}...}` lines from `.aux` content, in the order the
/// names first appear (a later line for the same name replaces its value, as in a JS `Map`).
/// Handles hyperref's five-field form and ignores biblatex and other noise.
#[must_use]
pub fn parse_aux_labels(aux: &str) -> Vec<(String, AuxLabel)> {
    let mut labels: Vec<(String, AuxLabel)> = Vec::new();
    let mut pos = 0;
    while let Ok(Some(m)) = NEWLABEL.find_from_pos(aux, pos) {
        pos = m.end();
        let Some((name, name_end)) = read_group(aux, m.end() - 1) else {
            continue;
        };
        let mut i = name_end;
        while aux.as_bytes().get(i) == Some(&b' ') {
            i += 1;
        }
        let Some((body, body_end)) = read_group(aux, i) else {
            continue;
        };
        let mut fields: Vec<&str> = Vec::new();
        let mut j = 0;
        while j < body.len() && fields.len() < 2 {
            while body.as_bytes().get(j) == Some(&b' ') {
                j += 1;
            }
            let Some((value, end)) = read_group(body, j) else {
                break;
            };
            fields.push(value);
            j = end;
        }
        if fields.len() < 2 {
            continue;
        }
        let label = AuxLabel {
            reference: clean(fields[0]),
            page: clean(fields[1]),
        };
        match labels.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = label,
            None => labels.push((name.to_string(), label)),
        }
        pos = body_end;
    }
    labels
}

fn clean(s: &str) -> String {
    let s = RELAX.replace_all(s, "");
    let s = PROTECT.replace_all(&s, "");
    s.replace(['{', '}'], "")
        .trim_matches(is_js_space)
        .to_string()
}
