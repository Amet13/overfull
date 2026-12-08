//! Cited keys from `.aux` and biber `.bcf` files (ported from `bib/cited.ts`).

use crate::text::{re, trim};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

static AUX: LazyLock<Regex> =
    LazyLock::new(|| re(r"\\citation\{([^{}]*)\}|\\abx@aux@cite\{([^{}]*)\}(?:\{([^{}]*)\})?"));
static BCF_KEY: LazyLock<Regex> =
    LazyLock::new(|| re(r"<bcf:citekey(?-u:\b)[^>]*>([^<]*)</bcf:citekey>"));
static IS_BCF: LazyLock<Regex> = LazyLock::new(|| re(r"<bcf:citekey(?-u:\b)"));

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn aux_keys(text: &str) -> Vec<String> {
    // \citation{a,b} (BibTeX) and \abx@aux@cite{refsection}{key} / older \abx@aux@cite{key}
    // (biblatex).
    let mut keys = Vec::new();
    for m in AUX.captures_iter(text) {
        if let Some(list) = m.get(1) {
            keys.extend(list.as_str().split(',').map(str::to_string));
        } else if let Some(key) = m.get(3).or_else(|| m.get(2)) {
            keys.push(key.as_str().to_string());
        }
    }
    keys
}

fn bcf_keys(text: &str) -> Vec<String> {
    BCF_KEY
        .captures_iter(text)
        .map(|m| unescape_xml(&m[1]))
        .collect()
}

fn keys_of(aux_or_bcf: &str) -> Vec<String> {
    if IS_BCF.is_match(aux_or_bcf) {
        bcf_keys(aux_or_bcf)
    } else {
        aux_keys(aux_or_bcf)
    }
}

/// Cited keys from a `.aux` file or a biber `.bcf` file, deduplicated in first-cited order.
/// `\nocite{*}` (`*`) is excluded.
pub fn cited_keys(aux_or_bcf: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    for raw in keys_of(aux_or_bcf) {
        let key = trim(&raw);
        if !key.is_empty() && key != "*" && seen.insert(key.to_string()) {
            keys.push(key.to_string());
        }
    }
    keys
}

/// True when a `.aux` or `.bcf` file records `\nocite{*}` (every bibliography entry is
/// cited): `\citation{*}`, `\abx@aux@cite{0}{*}` or `<bcf:citekey>*</bcf:citekey>`.
pub fn cites_all(aux_or_bcf: &str) -> bool {
    keys_of(aux_or_bcf).iter().any(|raw| trim(raw) == "*")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_aux_and_bcf_keys() {
        let aux = "\\citation{a,b}\n\\abx@aux@cite{0}{c}\n\\abx@aux@cite{d}\n\\citation{a}";
        assert_eq!(cited_keys(aux), ["a", "b", "c", "d"]);
        assert!(!cites_all(aux));
        assert!(cites_all("\\citation{*}"));
        let bcf = "<bcf:citekey order=\"1\">x&amp;y</bcf:citekey><bcf:citekey>*</bcf:citekey>";
        assert_eq!(cited_keys(bcf), ["x&y"]);
        assert!(cites_all(bcf));
    }
}
