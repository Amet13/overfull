//! What an index can be expected to know about an entry, and the identifiers an entry
//! names. Port of `packages/core/src/refs/kind.ts`; JavaScript's `\s`, `\b` and non-unicode
//! `/i` (ASCII letters only) are spelled out.

use crate::ids::{parse_acl_id, parse_arxiv_id, parse_doi, parse_pmcid, parse_pmid, re, trim};
use overfull_bib::BibEntry;
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::LazyLock;
use url::Url;

/// How far an index is expected to know an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntryKind {
    /// Journal/conference/collection papers: indexes are expected to have them.
    Scholarly,
    /// Books, theses, reports, preprints-as-misc: search, but a miss is not evidence.
    MaybeIndexed,
    /// Websites, software, standards, datasets: not searched.
    NotIndexed,
}

const SCHOLARLY: &[&str] = &["article", "inproceedings", "conference", "incollection"];
const NOT_INDEXED: &[&str] = &[
    "online",
    "www",
    "webpage",
    "electronic",
    "software",
    "codefragment",
    "softwareversion",
    "softwaremodule",
    "dataset",
    "data",
    "standard",
    "manual",
    "patent",
    "artwork",
    "audio",
    "video",
    "image",
    "movie",
    "music",
    "performance",
    "legislation",
    "legal",
    "jurisdiction",
];

/// The identifiers an entry names (field order is the TypeScript's, for the JSON output).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Identifiers {
    #[serde(rename = "arxivId", skip_serializing_if = "Option::is_none")]
    pub arxiv_id: Option<String>,
    /// The arXiv version the entry names (`2602.12250v1` in `url` or `eprint`), if any.
    #[serde(rename = "arxivVersion", skip_serializing_if = "Option::is_none")]
    pub arxiv_version: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    /// ACL Anthology id (`2020.acl-main.1`), from the `url` or an ACL DOI.
    #[serde(rename = "aclId", skip_serializing_if = "Option::is_none")]
    pub acl_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pmid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pmcid: Option<String>,
    /// OpenReview forum id, from an openreview.net URL.
    #[serde(rename = "openreviewId", skip_serializing_if = "Option::is_none")]
    pub openreview_id: Option<String>,
}

static OPENREVIEW_ID: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z0-9_-]{5,40}$"));

/// `value.trim().slice(0, 600)`, then `\url{x}` → `x`.
fn unwrap_url(value: &str) -> String {
    let v = trim(value);
    let mut units = 0;
    let mut end = v.len();
    for (i, c) in v.char_indices() {
        units += c.len_utf16();
        if units > 600 {
            end = i;
            break;
        }
    }
    let v = &v[..end];
    if v.starts_with("\\url{") && v.ends_with('}') && v.len() >= 6 {
        trim(&v[5..v.len() - 1]).to_string()
    } else {
        v.to_string()
    }
}

/// The forum id of an openreview.net `forum?id=` or `pdf?id=` URL.
#[must_use]
pub fn parse_openreview_id(value: &str) -> Option<String> {
    let url = Url::parse(&unwrap_url(value)).ok()?;
    let host = url.host_str()?;
    if host != "openreview.net" && host != "www.openreview.net" {
        return None;
    }
    if url.path() != "/forum" && url.path() != "/pdf" {
        return None;
    }
    let id = url.query_pairs().find(|(k, _)| k == "id")?.1.into_owned();
    OPENREVIEW_ID.is_match(&id).then_some(id)
}

static TEX_ESCAPE: LazyLock<Regex> = LazyLock::new(|| re(r"\\([_%#&])"));

/// `\_`, `\%`, `\#` and `\&` become the plain character and braces go.
#[must_use]
pub fn unescape_tex_id(value: &str) -> String {
    TEX_ESCAPE.replace_all(value, "$1").replace(['{', '}'], "")
}

type Fields = HashMap<String, String>;

/// A field's value, or `None` when it is absent; an empty value counts as present.
fn get<'a>(f: &'a Fields, name: &str) -> Option<&'a str> {
    f.get(name).map(String::as_str)
}

/// A field's value when it is truthy in JavaScript (non-empty).
fn truthy<'a>(f: &'a Fields, name: &str) -> Option<&'a str> {
    get(f, name).filter(|v| !v.is_empty())
}

/// The entry's fields, with TeX escapes taken out of the identifier fields.
fn id_fields(entry: &BibEntry) -> Fields {
    let mut f: Fields = entry.fields.iter().cloned().collect();
    for name in ["doi", "eprint", "pmid", "pmcid"] {
        if let Some(v) = f.get_mut(name) {
            *v = unescape_tex_id(v);
        }
    }
    for name in ["url", "howpublished"] {
        if let Some(v) = f.get_mut(name)
            && v.contains('\\')
        {
            *v = TEX_ESCAPE.replace_all(v, "$1").into_owned();
        }
    }
    f
}

static DIGITS: LazyLock<Regex> = LazyLock::new(|| re(r"^[0-9]+$"));

/// ACL, PubMed and PubMed Central ids named by an entry's fields.
fn other_identifiers(entry: &BibEntry, doi: Option<&str>) -> Identifiers {
    let f = id_fields(entry);
    let mut ids = Identifiers::default();
    let archive = get(&f, "eprinttype")
        .or_else(|| get(&f, "archiveprefix"))
        .unwrap_or("")
        .to_lowercase();
    ids.acl_id = [
        truthy(&f, "url"),
        truthy(&f, "howpublished"),
        doi.filter(|d| !d.is_empty()),
    ]
    .into_iter()
    .flatten()
    .find_map(|v| parse_acl_id(&unwrap_url(v)));
    let eprint_pubmed = if archive == "pubmed" || archive == "pmid" {
        truthy(&f, "eprint")
    } else {
        None
    };
    ids.pmid = [truthy(&f, "pmid"), eprint_pubmed, truthy(&f, "url")]
        .into_iter()
        .flatten()
        .find_map(|v| {
            let t = trim(v);
            parse_pmid(&if DIGITS.is_match(t) {
                format!("PMID:{t}")
            } else {
                t.to_string()
            })
        });
    let eprint_pmc = if archive == "pmc" || archive == "pmcid" {
        truthy(&f, "eprint")
    } else {
        None
    };
    ids.pmcid = [truthy(&f, "pmcid"), eprint_pmc, truthy(&f, "url")]
        .into_iter()
        .flatten()
        .find_map(|v| parse_pmcid(trim(v)));
    ids.openreview_id = [
        truthy(&f, "url"),
        truthy(&f, "howpublished"),
        truthy(&f, "note"),
    ]
    .into_iter()
    .flatten()
    .find_map(parse_openreview_id);
    ids
}

static DOI_LINK: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i-u:https?://(?:dx\.)?doi\.org/)(10\.[0-9]{4,9}/[^{WS}{}]+)"));
static ARXIV_MENTION: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i-u:arxiv)[.:/{WS}]{0,8}(?:(?i-u:abs/|org/abs/))?[{WS}]{0,8}([A-Za-z-]+(?:\.[A-Za-z]{2})?/[0-9]{7}|[0-9]{4}\.[0-9]{4,5})(?:[vV][0-9]+)?",
    )
});

/// The version written right after an arXiv id in some text (`…2602.12250v1`).
fn version_named(text: &str, id: &str) -> Option<f64> {
    let lower = text.to_lowercase();
    let needle = format!("{}v", id.to_lowercase());
    let at = lower.find(&needle)?;
    let rest = &lower[at + needle.len()..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<f64>().ok()
}

/// DOI and arXiv id from doi/eprint/archiveprefix/journal/url/howpublished/note fields.
#[must_use]
pub fn identifiers_of(entry: &BibEntry) -> Identifiers {
    let f = id_fields(entry);
    let doi = truthy(&f, "doi").and_then(parse_doi).or_else(|| {
        [get(&f, "url"), get(&f, "howpublished")]
            .into_iter()
            .find_map(|v| {
                let m = DOI_LINK.captures(v.unwrap_or(""))?;
                parse_doi(&m[1])
            })
    });
    let archive = get(&f, "archiveprefix")
        .or_else(|| get(&f, "eprinttype"))
        .unwrap_or("")
        .to_lowercase();
    let mut candidates: Vec<Option<String>> = Vec::new();
    candidates.push(
        if archive == "arxiv" || (archive.is_empty() && truthy(&f, "eprint").is_some()) {
            truthy(&f, "eprint").map(str::to_string)
        } else {
            None
        },
    );
    candidates.push(doi.as_ref().filter(|d| d.starts_with("10.48550/")).cloned());
    for name in ["journal", "journaltitle", "url", "note", "howpublished"] {
        candidates.push(
            ARXIV_MENTION
                .captures(get(&f, name).unwrap_or(""))
                .map(|m| m[1].to_string()),
        );
    }
    let mut ids = Identifiers::default();
    for c in candidates.into_iter().flatten().filter(|c| !c.is_empty()) {
        if let Some(id) = parse_arxiv_id(&c) {
            let joined = [
                "eprint",
                "url",
                "journal",
                "journaltitle",
                "note",
                "howpublished",
            ]
            .map(|n| get(&f, n).unwrap_or(""))
            .join(" ");
            if let Some(version) = version_named(&joined, &id)
                && version != 0.0
            {
                ids.arxiv_version = Some(version);
            }
            ids.arxiv_id = Some(id);
            break;
        }
    }
    if let Some(d) = &doi
        && !d.starts_with("10.48550/")
    {
        ids.doi = Some(d.clone());
    }
    let other = other_identifiers(entry, doi.as_deref());
    ids.acl_id = other.acl_id;
    ids.pmid = other.pmid;
    ids.pmcid = other.pmcid;
    ids.openreview_id = other.openreview_id;
    ids
}

/// Entry types a standard is filed under. Journal and conference papers never are.
const STANDARD_TYPES: &[&str] = &["techreport", "report", "standard", "manual", "misc"];

static STANDARDS_BODY: LazyLock<Regex> = LazyLock::new(|| {
    re(&ci_pattern(
        r"^(?:the\s+)?(?:ISO|IEC|ISO/IEC|IETF|Internet Engineering Task Force|RFC Editor|W3C|World Wide Web Consortium|ANSI|American National Standards Institute|NIST|National Institute of Standards and Technology|ETSI|European Telecommunications Standards Institute|ITU|ITU-T|ITU-R|International Telecommunication Union|International Organization for Standardization|International Electrotechnical Commission|DIN|BSI|British Standards Institution|CEN|CENELEC|Ecma International|ECMA|Unicode Consortium|The Unicode Consortium|OASIS|IEEE Standards Association|IEEE-SA|3GPP|WHATWG|Khronos Group)(?-u:\b)",
    ))
});
static STANDARD_ID: LazyLock<Regex> = LazyLock::new(|| {
    re(&ci_pattern(
        r"^(?:RFC\s*-?\s*[0-9]+|BCP\s*[0-9]+|ISO(?:/IEC)?(?:/IEEE)?\s+[0-9]{3,}|IEC\s+[0-9]{3,}|IEEE\s+Std(?-u:\b)|IEEE\s+[0-9]{3,}(?:\.[0-9]+)?-[0-9]{4}|ANSI\s+[A-Z]|NIST\s+(?:SP|FIPS|IR)(?-u:\b)|FIPS\s*(?:PUB\s*)?[0-9]+|ITU-[TR]\s+[A-Z]\.[0-9]+|ETSI\s+(?:TS|EN|ES|TR)(?-u:\b)|ECMA-[0-9]+|3GPP\s+TS(?-u:\b)|W3C\s+Recommendation(?-u:\b))",
    ))
});
static STANDARD_URL: LazyLock<Regex> = LazyLock::new(|| {
    re(&ci_pattern(
        r"^https?://(?:www\.)?(?:rfc-editor\.org|datatracker\.ietf\.org|tools\.ietf\.org|iso\.org|w3\.org/TR|nvlpubs\.nist\.gov|etsi\.org/deliver|itu\.int/rec)(?-u:\b)",
    ))
});

/// Makes every ASCII letter outside escapes, classes and groups' syntax a case-insensitive
/// class, as JavaScript's `/i` without `u` does (non-ASCII letters never fold to ASCII).
fn ci_pattern(pattern: &str) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    let mut depth_brace = 0;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                // JavaScript's `\s`.
                Some('s') => out.push_str("[{WS}]"),
                Some(n) => {
                    out.push(c);
                    out.push(n);
                }
                None => out.push(c),
            },
            '{' => {
                depth_brace += 1;
                out.push(c);
            }
            '}' => {
                depth_brace -= 1;
                out.push(c);
            }
            '(' if chars.peek() == Some(&'?') => {
                // `(?:`, `(?-u:`: copy the group opener unchanged.
                out.push(c);
                while let Some(&n) = chars.peek() {
                    out.push(n);
                    chars.next();
                    if n == ':' {
                        break;
                    }
                }
            }
            '[' => {
                // A class: copy it, folding the letters of ranges and members.
                out.push(c);
                let mut members = String::new();
                for n in chars.by_ref() {
                    if n == ']' {
                        break;
                    }
                    members.push(n);
                }
                out.push_str(&fold_class(&members));
                out.push(']');
            }
            c if c.is_ascii_alphabetic() && depth_brace == 0 => {
                out.push('[');
                out.push(c.to_ascii_lowercase());
                out.push(c.to_ascii_uppercase());
                out.push(']');
            }
            _ => out.push(c),
        }
    }
    out
}

/// A class body with ASCII letters folded: `TR` → `TRtr`, `A-Z` → `A-Za-z`.
fn fold_class(members: &str) -> String {
    let mut out = members.to_string();
    if members.contains("A-Z") {
        out.push_str("a-z");
    } else {
        for c in members.chars().filter(char::is_ascii_alphabetic) {
            out.push(c.to_ascii_lowercase());
            out.push(c.to_ascii_uppercase());
        }
    }
    out
}

fn plain(v: Option<&String>) -> String {
    v.map(|v| v.replace(['{', '}'], "").replace("\\url", ""))
        .map(|v| trim(&v).to_string())
        .unwrap_or_default()
}

fn field<'a>(entry: &'a BibEntry, name: &str) -> Option<&'a String> {
    entry.fields.iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

fn has(entry: &BibEntry, name: &str) -> bool {
    field(entry, name).is_some_and(|v| !v.is_empty())
}

/// RFCs, ISO/IEEE standards and similar. Only report-like entry types qualify.
#[must_use]
pub fn is_standard(entry: &BibEntry) -> bool {
    if !STANDARD_TYPES.contains(&entry.kind.as_str()) {
        return false;
    }
    if entry.kind != "standard"
        && (has(entry, "journal") || has(entry, "journaltitle") || has(entry, "booktitle"))
    {
        return false;
    }
    let body = ["institution", "organization", "publisher"].map(|n| plain(field(entry, n)));
    if body.iter().any(|b| STANDARDS_BODY.is_match(b)) {
        return true;
    }
    let ids = ["number", "title", "howpublished", "series"].map(|n| plain(field(entry, n)));
    if ids.iter().any(|v| STANDARD_ID.is_match(v)) {
        return true;
    }
    ["url", "howpublished"]
        .map(|n| plain(field(entry, n)))
        .iter()
        .any(|u| STANDARD_URL.is_match(u))
}

/// Only a URL (and maybe a title/date): a web page, whatever the entry type says.
fn is_web_only(entry: &BibEntry) -> bool {
    let has_venue = [
        "journal",
        "journaltitle",
        "booktitle",
        "publisher",
        "school",
        "institution",
    ]
    .iter()
    .any(|n| has(entry, n));
    let url =
        has(entry, "url") || field(entry, "howpublished").is_some_and(|v| v.contains("\\url"));
    url && !has(entry, "author") && !has_venue
}

#[must_use]
pub fn entry_kind(entry: &BibEntry, ids: &Identifiers) -> EntryKind {
    let scholarly = SCHOLARLY.contains(&entry.kind.as_str());
    if ids.doi.is_some()
        || ids.arxiv_id.is_some()
        || ids.acl_id.is_some()
        || ids.pmid.is_some()
        || ids.pmcid.is_some()
    {
        return if scholarly {
            EntryKind::Scholarly
        } else {
            EntryKind::MaybeIndexed
        };
    }
    if NOT_INDEXED.contains(&entry.kind.as_str()) || is_standard(entry) || is_web_only(entry) {
        return EntryKind::NotIndexed;
    }
    if scholarly {
        EntryKind::Scholarly
    } else {
        EntryKind::MaybeIndexed
    }
}

/// Plain-language label for an entry an index cannot be expected to have.
#[must_use]
pub fn not_indexed_reason(entry: &BibEntry) -> &'static str {
    if is_standard(entry) {
        return "standards and RFCs are not in scholarly indexes";
    }
    match entry.kind.as_str() {
        "software" | "codefragment" | "softwareversion" | "softwaremodule" => {
            "software is not in scholarly indexes"
        }
        "dataset" | "data" => "datasets are not reliably indexed",
        "patent" => "patents are not in scholarly indexes",
        "manual" => "manuals are not in scholarly indexes",
        _ => "web pages are not in scholarly indexes",
    }
}
