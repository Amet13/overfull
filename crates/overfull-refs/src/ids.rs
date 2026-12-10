//! Identifier parsers of the index clients: DOI, arXiv, ACL Anthology, PubMed and PubMed
//! Central ids. Port of `parseDoi`, `parseArxivId`, `parseAclId`, `parsePmid` and
//! `parsePmcid` in `packages/core/src/refs/sources`. JavaScript's `\s` and `\d` and its
//! non-unicode `/i` (ASCII letters only) are spelled out.

use regex::Regex;
use std::sync::LazyLock;

/// The JavaScript whitespace class body (`\s`).
pub(crate) const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

pub(crate) fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{WS}", WS)).expect("valid pattern")
}

pub(crate) fn is_js_space(c: char) -> bool {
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
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `value.length` in UTF-16 code units.
pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `decodeURIComponent`, or `None` where JavaScript throws.
fn decode_uri_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
            let hi = hex(bytes.get(i + 1))?;
            let lo = hex(bytes.get(i + 2))?;
            out.push(u8::try_from(hi * 16 + lo).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

static DOI: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^[{WS}]*(?:(?i-u:https?://(?:dx\.)?doi\.org/|doi:)[{WS}]*)?(10\.[0-9]{4,9}/[^{WS}]+?)[{WS}]*$",
    )
});

/// A DOI as typed by people: bare, `doi:`, or a doi.org URL. The lowercase DOI, or `None`.
#[must_use]
pub fn parse_doi(input: &str) -> Option<String> {
    let found = DOI.captures(input)?.get(1)?.as_str();
    let doi = decode_uri_component(found).unwrap_or_else(|| found.to_string());
    let trimmed = doi.trim_end_matches(['.', ',', ';']);
    Some(trimmed.to_lowercase())
}

static ARXIV_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?i-u:(?:https?://)?(?:www\.|export\.)?arxiv\.org/(?:abs|pdf)/)"));
static ARXIV_DOI: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?i-u:(?:https?://(?:dx\.)?doi\.org/)?10\.48550/arxiv\.)"));
static ARXIV_LABEL: LazyLock<Regex> = LazyLock::new(|| re(r"^(?i-u:arxiv:)[{WS}]*"));
static ARXIV_PDF: LazyLock<Regex> = LazyLock::new(|| re(r"(?i-u:\.pdf)$"));
static ARXIV_NEW: LazyLock<Regex> = LazyLock::new(|| re(r"^([0-9]{4}\.[0-9]{4,5})(?:v[0-9]+)?$"));
static ARXIV_OLD: LazyLock<Regex> =
    LazyLock::new(|| re(r"^([a-z-]+(?:\.[A-Z]{2})?/[0-9]{7})(?:v[0-9]+)?$"));

/// An arXiv identifier as people write it (`arXiv:2401.12345v2`, `2401.12345`,
/// `hep-th/9901001`, an arxiv.org URL, a 10.48550 DOI), without the version.
#[must_use]
pub fn parse_arxiv_id(input: &str) -> Option<String> {
    let s = trim(input);
    let s = ARXIV_PREFIX.replace(s, "");
    let s = ARXIV_DOI.replace(&s, "");
    let s = ARXIV_LABEL.replace(&s, "");
    let s = ARXIV_PDF.replace(&s, "");
    let m = ARXIV_NEW.captures(&s).or_else(|| ARXIV_OLD.captures(&s))?;
    Some(m[1].to_string())
}

static ACL_HOST: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?i-u:(?:https?://)?(?:www\.)?(?:aclanthology\.org|aclweb\.org/anthology)/)")
});
static ACL_DOI: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:(?i-u:https?://(?:dx\.)?doi\.org/)|(?i-u:doi:)[{WS}]*)?(?i-u:10\.18653/v1/)")
});
static ACL_LABEL: LazyLock<Regex> = LazyLock::new(|| re(r"^(?i-u:acl:)[{WS}]*"));
static ACL_ID: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:[0-9]{4}\.[a-z0-9]+(?:-[a-z0-9]+)+\.[0-9]+|[A-Za-z][0-9]{2}-[0-9]{4})$")
});
static ACL_OLD: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z][0-9]{2}-[0-9]{4}$"));

/// Drops a query or fragment, a trailing slash and a `.pdf`/`.bib`/`.xml` suffix.
fn strip_suffixes(value: &str) -> String {
    let mut s = value;
    for mark in ['?', '#'] {
        if let Some(at) = s.find(mark) {
            s = &s[..at];
        }
    }
    s = s.strip_suffix('/').unwrap_or(s);
    for ext in [".pdf", ".bib", ".xml"] {
        if s.len() >= ext.len() && s.is_char_boundary(s.len() - ext.len()) {
            let tail = &s[s.len() - ext.len()..];
            if tail.eq_ignore_ascii_case(ext) {
                s = &s[..s.len() - ext.len()];
                break;
            }
        }
    }
    s.strip_suffix('/').unwrap_or(s).to_string()
}

/// An ACL Anthology id as people write it: the bare id, an `aclanthology.org` or old
/// `aclweb.org/anthology` URL, or the ACL DOI `10.18653/v1/<id>`.
#[must_use]
pub fn parse_acl_id(input: &str) -> Option<String> {
    if utf16_len(input) > 512 {
        return None;
    }
    let s = trim(input);
    let s = ACL_HOST.replace(s, "");
    let s = ACL_DOI.replace(&s, "");
    let s = ACL_LABEL.replace(&s, "");
    let id = strip_suffixes(&s);
    if !ACL_ID.is_match(&id) {
        return None;
    }
    Some(if ACL_OLD.is_match(&id) {
        id.to_uppercase()
    } else {
        id
    })
}

static PMID_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| re(r"^[{WS}]*(?i-u:PMID)[{WS}:]+([0-9]{1,9})[{WS}]*$"));
static PMID_URL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?i-u:(?:https?://)?(?:www\.)?(?:pubmed\.ncbi\.nlm\.nih\.gov|ncbi\.nlm\.nih\.gov/pubmed)/)([0-9]{1,9})/?$",
    )
});
static PMCID_BARE: LazyLock<Regex> = LazyLock::new(|| re(r"^((?i-u:PMC)[0-9]{1,9})/?$"));
static PMCID_URL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?i-u:(?:https?://)?(?:(?:www\.)?ncbi\.nlm\.nih\.gov/pmc/articles|pmc\.ncbi\.nlm\.nih\.gov/articles|europepmc\.org/(?:article/PMC|articles))/)((?i-u:PMC)[0-9]{1,9})/?$",
    )
});

/// A PubMed id: `PMID:19872477`, `pmid 19872477` or a pubmed.ncbi.nlm.nih.gov URL.
#[must_use]
pub fn parse_pmid(input: &str) -> Option<String> {
    if utf16_len(input) > 512 {
        return None;
    }
    let s = trim(input);
    let m = PMID_PREFIX.captures(s).or_else(|| PMID_URL.captures(s))?;
    Some(m[1].to_string())
}

/// A PubMed Central id: `PMC2323736`, or a PMC / Europe PMC article URL.
#[must_use]
pub fn parse_pmcid(input: &str) -> Option<String> {
    if utf16_len(input) > 512 {
        return None;
    }
    let s = trim(input);
    let m = PMCID_BARE.captures(s).or_else(|| PMCID_URL.captures(s))?;
    Some(m[1].to_ascii_uppercase())
}
