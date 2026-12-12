//! Bib entries built from index metadata and the `x-overfull` provenance marker
//! (`refs/entry.ts`, docs/design/rust-rewrite.md, phase 4), plus `isUnproven` and
//! `hasValidProvenance` of `refs/verify.ts`.
//!
//! JavaScript details kept: `\s` and `trim()` use the set of `ids::is_js_space`, `/i` is
//! ASCII-only, `\d` is ASCII, `String(year)` prints like `js_string`, and the lookups in
//! the tables are own-key lookups (the TypeScript had `Object.prototype` keys such as
//! `constructor` read as table hits; fixed there in the same change). One difference: a
//! numeric entity naming a lone surrogate (`&#xD800;`) cannot be a Rust string, so it
//! decodes to U+FFFD, which is what writing the text to a file would produce anyway.

use crate::cache::sha256_hex;
use crate::ids::{WS, is_js_space};
use crate::jsnum::js_string;
use crate::kind::identifiers_of;
use crate::normalize::{ascii_normalize_title, fold_text, normalize_title, strip_markup};
use crate::types::WorkRecord;
use overfull_bib::{BibEntry, parse_bib, parse_names, tex_to_plain};
use regex::{Captures, Regex};
use std::sync::LazyLock;

fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{WS}", WS)).expect("valid pattern")
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn get<'a>(entry: &'a BibEntry, name: &str) -> Option<&'a str> {
    entry.get(name)
}

fn truthy(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `text.split(/\s+/)`: runs of JavaScript whitespace separate; the ends can give "".
fn split_ws(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    let mut space_start = 0;
    for (i, c) in text.char_indices() {
        if is_js_space(c) {
            if !in_space {
                in_space = true;
                space_start = i;
            }
        } else if in_space {
            parts.push(&text[start..space_start]);
            start = i;
            in_space = false;
        }
    }
    if in_space {
        parts.push(&text[start..space_start]);
        parts.push("");
    } else {
        parts.push(&text[start..]);
    }
    parts
}

/// `value.replace(/\s+/g, ' ').trim()`.
fn collapse_trim(value: &str) -> String {
    static RUN: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]+"));
    trim(&RUN.replace_all(value, " ")).to_string()
}

const STOPWORDS: &[&str] = &[
    "a", "an", "the", "on", "of", "in", "for", "and", "to", "with", "at", "by", "from", "towards",
    "toward", "via", "is", "are", "do", "does", "how", "what", "why", "when", "can", "we", "all",
    "into", "about", "over", "under", "using", "der", "die", "das", "le", "la", "les", "zur",
    "uber",
];

fn ascii_word(s: &str) -> String {
    fold_text(s)
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// The first run of four ASCII digits (`/\d{4}/`).
fn four_digits(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(3))
        .find(|&i| bytes[i..i + 4].iter().all(u8::is_ascii_digit))
        .map(|i| &text[i..i + 4])
}

/// `<first author surname><year><first significant title word>`, lowercase ASCII:
/// `ongaro2014search`, `vaswani2017attention`, `godel1931formal`.
#[must_use]
pub fn generate_key(entry: &BibEntry) -> String {
    let names = parse_names(get(entry, "author").or_else(|| get(entry, "editor")));
    let surname = names.first().map_or_else(String::new, |first| {
        let parts = split_ws(&first.family);
        let word = if first.corporate {
            parts.first().copied().unwrap_or("")
        } else {
            parts.last().copied().unwrap_or("")
        };
        ascii_word(word)
    });
    let year = four_digits(
        get(entry, "year")
            .or_else(|| get(entry, "date"))
            .unwrap_or(""),
    )
    .unwrap_or("");
    let folded = fold_text(&tex_to_plain(get(entry, "title").unwrap_or("")));
    let words: Vec<&str> = folded
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| !w.is_empty())
        .collect();
    let word = words
        .iter()
        .find(|w| !STOPWORDS.contains(w) && w.len() > 1)
        .or_else(|| words.first())
        .copied()
        .unwrap_or("");
    format!(
        "{}{year}{word}",
        if surname.is_empty() { "anon" } else { &surname }
    )
}

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "ndash" => "–",
        "mdash" => "—",
        _ => return None,
    })
}

/// The value of ASCII digits in `radix`, or `None` when it is above U+10FFFF (the
/// JavaScript number would be too, or `Infinity`).
fn code_of(digits: &str, radix: u32) -> Option<u32> {
    let mut value: u32 = 0;
    for c in digits.chars() {
        value = value
            .checked_mul(radix)?
            .checked_add(c.to_digit(radix).expect("digit"))?;
        if value > 0x0010_ffff {
            return None;
        }
    }
    Some(value)
}

/// Decodes HTML entities that indexes leave in metadata (`&amp;`, `&#39;`, `&#x2014;`).
#[must_use]
pub fn html_unescape(s: &str) -> String {
    static ENTITY: LazyLock<Regex> =
        LazyLock::new(|| re(r"&(#[xX][0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);"));
    ENTITY
        .replace_all(s, |m: &Captures| {
            let name = &m[1];
            if let Some(rest) = name.strip_prefix('#') {
                let code = match rest.strip_prefix(['x', 'X']) {
                    Some(hex) => code_of(hex, 16),
                    None => code_of(rest, 10),
                };
                return match code {
                    Some(c) if c > 0 => char::from_u32(c).unwrap_or('\u{fffd}').to_string(),
                    _ => m[0].to_string(),
                };
            }
            named_entity(&name.to_ascii_lowercase())
                .map_or_else(|| m[0].to_string(), str::to_string)
        })
        .into_owned()
}

/// Removes emoji and pictographs (with their variation selectors and joiners), tidying spaces.
#[must_use]
pub fn strip_pictographs(s: &str) -> String {
    static PICTO: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\p{Extended_Pictographic}|[\x{1F3FB}-\x{1F3FF}]|\x{200d}|\x{fe0e}|\x{fe0f}")
    });
    static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r" {2,}"));
    static BEFORE_PUNCT: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]+([}.,;:!?])"));
    let out = PICTO.replace_all(s, "");
    if out == s {
        return s.to_string();
    }
    let out = SPACES.replace_all(&out, " ");
    let out = BEFORE_PUNCT.replace_all(&out, "$1");
    trim(&out).to_string()
}

/// Escapes the TeX specials in a value that is mostly plain text but may already contain
/// TeX (publisher BibTeX): unescaped `&`, `%`, `#` get a backslash, and `_` outside `$…$` too.
#[must_use]
pub fn escape_loose_tex(s: &str) -> String {
    let mut out = String::new();
    let mut math = false;
    let mut previous: Option<char> = None;
    for c in s.chars() {
        let escaped = previous == Some('\\');
        if c == '$' && !escaped {
            math = !math;
        }
        if !escaped && (c == '&' || c == '%' || c == '#' || (c == '_' && !math)) {
            out.push('\\');
        }
        out.push(c);
        previous = Some(c);
    }
    out
}

/// Fields that hold plain text (not names, numbers, URLs or identifiers).
const TEXT_FIELDS: &[&str] = &[
    "title",
    "booktitle",
    "journal",
    "journaltitle",
    "publisher",
    "series",
    "collection",
    "school",
    "institution",
    "organization",
];

const DROP_FIELDS: &[&str] = &[
    "issn",
    "abstract",
    "abstractnote",
    "keywords",
    "copyright",
    "language",
    "month",
];

fn clean_value(v: &str) -> String {
    strip_pictographs(&html_unescape(v))
}

/// Escapes plain text from an index (titles, venues, names) for BibTeX/LaTeX.
#[must_use]
pub fn escape_tex(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '^' => out.push_str("\\^{}"),
            '~' => out.push_str("\\~{}"),
            '{' | '}' | '&' | '%' | '$' | '#' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn bib_type(record: &WorkRecord) -> &'static str {
    if record.source == "arxiv" {
        return "misc";
    }
    lookup(CROSSREF_TYPES, record.kind.as_deref().unwrap_or("")).unwrap_or("misc")
}

fn venue_name(record: &WorkRecord) -> Option<String> {
    let venue = record.venue.as_deref().filter(|v| !v.is_empty())?;
    if record.source != "dblp" {
        return Some(venue.to_string());
    }
    let mut venue = venue;
    // "ECCV (1)" -> "ECCV".
    if let Some(open) = venue.rfind(" (")
        && open > 0
        && venue.ends_with(')')
        && open + 2 < venue.len()
    {
        let digits = &venue[open + 2..venue.len() - 1];
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            venue = venue[..open].trim_end_matches(is_js_space);
        }
    }
    Some(lookup(DBLP_VENUES, venue).unwrap_or(venue).to_string())
}

fn author_field(record: &WorkRecord) -> String {
    record
        .authors
        .iter()
        .map(|a| match a.given.as_deref().filter(|g| !g.is_empty()) {
            Some(given) => format!(
                "{}, {}",
                escape_tex(&clean_value(&a.family)),
                escape_tex(&clean_value(given))
            ),
            None => format!("{{{}}}", escape_tex(&clean_value(&a.family))),
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

fn new_entry(kind: &str, fields: Vec<(String, String)>) -> BibEntry {
    let mut entry = BibEntry {
        key: String::new(),
        kind: kind.to_string(),
        fields,
        line: 0,
        raw: String::new(),
        file: None,
    };
    entry.key = generate_key(&entry);
    entry
}

fn set_field(fields: &mut Vec<(String, String)>, name: &str, value: String) {
    match fields.iter_mut().find(|(n, _)| n == name) {
        Some(slot) => slot.1 = value,
        None => fields.push((name.to_string(), value)),
    }
}

/// A `BibEntry` from a normalized record (used when no publisher BibTeX is available).
#[must_use]
pub fn entry_from_record(record: &WorkRecord) -> BibEntry {
    let kind = bib_type(record);
    let mut fields: Vec<(String, String)> = Vec::new();
    if !record.authors.is_empty() {
        set_field(&mut fields, "author", author_field(record));
    }
    set_field(
        &mut fields,
        "title",
        escape_tex(&clean_value(&strip_markup(&record.title))),
    );
    if let Some(venue) = venue_name(record)
        && record.source != "arxiv"
    {
        let field = if kind == "inproceedings" || kind == "incollection" {
            "booktitle"
        } else {
            "journal"
        };
        set_field(&mut fields, field, escape_tex(&clean_value(&venue)));
    }
    let year = record.years.iter().copied().reduce(f64::min);
    if let Some(year) = year.filter(|y| *y != 0.0 && !y.is_nan()) {
        set_field(&mut fields, "year", js_string(year));
    }
    let doi = truthy(record.doi.as_deref());
    if let Some(doi) = doi
        && !doi.starts_with("10.48550/")
    {
        set_field(&mut fields, "doi", doi.to_string());
    }
    if let Some(id) = truthy(record.arxiv_id.as_deref()) {
        set_field(&mut fields, "eprint", id.to_string());
        set_field(&mut fields, "archiveprefix", "arXiv".to_string());
        set_field(&mut fields, "url", format!("https://arxiv.org/abs/{id}"));
    } else if let Some(url) = truthy(record.url.as_deref())
        && doi.is_none()
    {
        set_field(&mut fields, "url", url.to_string());
    }
    new_entry(kind, fields)
}

/// Control symbols (backslash and one non-letter) that are kept.
const CONTROL_SYMBOLS: &str = "\"'`^~=.&%#_{},;:!-/ |\\$\n\t";

/// Makes a publisher-supplied BibTeX value safe to typeset with an allowlist: only the
/// control sequences in `TEXT_MACROS` (and `MATH_MACROS` inside `$…$`) and harmless control
/// symbols keep their backslash; every other `\name` becomes `\textbackslash{}name`, and
/// `^^` is escaped.
#[must_use]
pub fn sanitize_tex_value(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::new();
    let mut math = false;
    let mut ends_in_word = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        ends_in_word = false;
        if c == '^' && chars.get(i + 1) == Some(&'^') {
            out.push_str("\\textasciicircum{}\\textasciicircum{}");
            i += 2;
            continue;
        }
        if c == '$' {
            math = !math;
        }
        if c != '\\' {
            out.push(c);
            i += 1;
            continue;
        }
        let word: String = chars[i + 1..]
            .iter()
            .take_while(|ch| ch.is_ascii_alphabetic())
            .collect();
        if !word.is_empty() {
            let allowed = TEXT_MACROS.contains(&word.as_str())
                || (math && MATH_MACROS.contains(&word.as_str()));
            if allowed {
                out.push('\\');
                out.push_str(&word);
            } else {
                out.push_str("\\textbackslash{}");
                out.push_str(&word);
            }
            ends_in_word = allowed;
            i += 1 + word.len();
            continue;
        }
        let next = chars.get(i + 1).copied();
        let caret_pair = next == Some('^') && chars.get(i + 2) == Some(&'^');
        if let Some(n) = next
            && CONTROL_SYMBOLS.contains(n)
            && !caret_pair
        {
            out.push('\\');
            out.push(n);
            i += 2;
            continue;
        }
        out.push_str("\\textbackslash{}");
        i += 1;
    }
    if ends_in_word {
        out.push_str("{}");
    }
    out
}

/// True for a doi.org (or dx.doi.org) link; the host is compared, not searched for.
fn is_doi_org_url(value: &str) -> bool {
    url::Url::parse(trim(value)).is_ok_and(|u| {
        let host = u.host_str().unwrap_or("").to_lowercase();
        host == "doi.org" || host == "dx.doi.org"
    })
}

/// Normalizes BibTeX served by doi.org: one entry, cleaned fields (`–` becomes `--` in
/// pages, publisher URL kept, noise like ISSN dropped, dangerous TeX neutralized by
/// `sanitize_tex_value`), generated key.
#[must_use]
pub fn entry_from_publisher_bibtex(bibtex: &str, doi: &str) -> Option<BibEntry> {
    static PAGE_DASH: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]*[–—-]+[{WS}]*"));
    let parsed = parse_bib(bibtex).into_iter().next()?;
    truthy(parsed.get("title"))?;
    let mut fields: Vec<(String, String)> = Vec::new();
    for (name, value) in &parsed.fields {
        if DROP_FIELDS.contains(&name.as_str()) {
            continue;
        }
        let decoded = clean_value(value);
        let clean = sanitize_tex_value(&if TEXT_FIELDS.contains(&name.as_str()) {
            escape_loose_tex(&decoded)
        } else {
            decoded
        });
        let value = if name == "pages" {
            PAGE_DASH.replace_all(&clean, "--").into_owned()
        } else {
            clean
        };
        set_field(&mut fields, name, value);
    }
    set_field(&mut fields, "doi", doi.to_string());
    let find = |fields: &[(String, String)], name: &str| {
        fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    if find(&fields, "url").is_some_and(|u| !u.is_empty() && is_doi_org_url(&u)) {
        fields.retain(|(n, _)| n != "url");
    }
    // `collection` is not a BibTeX or biblatex field: keep it only as `series`.
    if let Some(collection) = find(&fields, "collection").filter(|c| !c.is_empty()) {
        if find(&fields, "series").is_none() {
            set_field(&mut fields, "series", collection);
        }
        fields.retain(|(n, _)| n != "collection");
    }
    Some(new_entry(&parsed.kind, fields))
}

/// BibTeX field that records how an entry was added (`overfull cite`).
pub const PROVENANCE_FIELD: &str = "x-overfull";

/// The string the provenance hash covers: type, key, normalized title, authors, year, DOI
/// and eprint. Editing any of them after `overfull cite` breaks the hash.
#[must_use]
pub fn provenance_canonical(entry: &BibEntry) -> String {
    let ws = |v: Option<&str>| collapse_trim(v.unwrap_or(""));
    [
        entry.kind.to_lowercase(),
        entry.key.clone(),
        normalize_title(get(entry, "title").unwrap_or(""), true),
        ws(get(entry, "author")),
        ws(get(entry, "year").or_else(|| get(entry, "date"))),
        ws(get(entry, "doi")).to_lowercase(),
        ws(get(entry, "eprint")).to_lowercase(),
    ]
    .join("\u{1f}")
}

/// First 12 hex digits of SHA-256 over `provenance_canonical(entry)`.
#[must_use]
pub fn provenance_hash(entry: &BibEntry) -> String {
    sha256_hex(&provenance_canonical(entry))[..12].to_string()
}

/// Records where an entry came from: `x-overfull = {cite <source> <yyyy-mm-dd> <hash>}`.
/// `day` is the `yyyy-mm-dd` text of the date.
#[must_use]
pub fn mark_cited(entry: &BibEntry, source: &str, day: &str) -> BibEntry {
    let mut marked = entry.clone();
    let value = format!("cite {source} {day} {}", provenance_hash(entry));
    set_field(&mut marked.fields, PROVENANCE_FIELD, value);
    marked
}

/// The hash in `cite <source> <yyyy-mm-dd> <hash>` and the marker itself, normalized.
fn marker_of(entry: &BibEntry) -> Option<(String, String)> {
    static MARKER: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"^[cC][iI][tT][eE][{WS}]+[^{WS}]+[{WS}]+[0-9]{4}-[0-9]{2}-[0-9]{2}[{WS}]+([0-9a-fA-F]{12})$",
        )
    });
    let value = collapse_trim(get(entry, PROVENANCE_FIELD)?);
    if value.is_empty() {
        return None;
    }
    let hash = MARKER.captures(&value)?[1].to_string();
    Some((value, hash))
}

/// The `x-overfull = {cite … <hash>}` provenance of an entry, when it has one whose hash
/// matches the entry as it is now.
#[must_use]
pub fn provenance_of(entry: &BibEntry) -> Option<String> {
    let (value, hash) = marker_of(entry)?;
    (hash.to_lowercase() == provenance_hash(entry)).then_some(value)
}

/// An entry the author vouches for: `note = {overfull: author-provided}`.
#[must_use]
pub fn is_author_provided(entry: &BibEntry) -> bool {
    static MARK: LazyLock<Regex> = LazyLock::new(|| re(r"overfull[{WS}]*:[{WS}]*author-provided"));
    let text = format!(
        "{} {}",
        get(entry, "note").unwrap_or(""),
        get(entry, "annote").unwrap_or("")
    );
    MARK.is_match(&text.to_ascii_lowercase())
}

/// A marker written before titles kept letters outside ASCII: its hash covers the title
/// normalized to ASCII letters and digits only.
fn has_legacy_provenance(entry: &BibEntry) -> bool {
    let title = get(entry, "title").unwrap_or("");
    let legacy = ascii_normalize_title(title);
    if legacy == normalize_title(title, true) {
        return false;
    }
    let Some((_, hash)) = marker_of(entry) else {
        return false;
    };
    let canonical = provenance_canonical(entry);
    let mut parts: Vec<&str> = canonical.split('\u{1f}').collect();
    if parts.len() != 7 {
        return false;
    }
    parts[2] = &legacy;
    sha256_hex(&parts.join("\u{1f}"))[..12] == hash.to_lowercase()
}

/// A valid `x-overfull` marker plus something to follow (DOI, eprint or URL).
#[must_use]
pub fn has_valid_provenance(entry: &BibEntry) -> bool {
    let ids = identifiers_of(entry);
    let marked = provenance_of(entry).is_some() || has_legacy_provenance(entry);
    let has = |v: Option<&str>| v.is_some_and(|s| !s.is_empty());
    marked
        && (has(ids.doi.as_deref())
            || has(ids.arxiv_id.as_deref())
            || has(get(entry, "doi"))
            || has(get(entry, "eprint"))
            || has(get(entry, "url")))
}

/// A reference that is neither `verified`, nor skipped or vouched for by the author, nor
/// added by `overfull cite` (a valid provenance marker).
#[must_use]
pub fn is_unproven(entry: &BibEntry, status: &str, reason: Option<&str>) -> bool {
    if status == "verified" {
        return false;
    }
    if reason == Some("skipped by author") || is_author_provided(entry) {
        return false;
    }
    !has_valid_provenance(entry)
}

const TEXT_MACROS: &[&str] = &[
    "c",
    "d",
    "b",
    "H",
    "k",
    "r",
    "t",
    "u",
    "v",
    "i",
    "j",
    "l",
    "L",
    "o",
    "O",
    "ae",
    "AE",
    "oe",
    "OE",
    "aa",
    "AA",
    "ss",
    "SS",
    "dh",
    "DH",
    "dj",
    "DJ",
    "th",
    "TH",
    "ng",
    "NG",
    "textit",
    "textbf",
    "textsc",
    "textrm",
    "textsf",
    "texttt",
    "textup",
    "textsl",
    "textmd",
    "textnormal",
    "emph",
    "textsuperscript",
    "textsubscript",
    "mathrm",
    "mathit",
    "mathbf",
    "mathsf",
    "mathtt",
    "mathcal",
    "mathbb",
    "mathfrak",
    "it",
    "bf",
    "em",
    "sc",
    "rm",
    "sf",
    "tt",
    "sl",
    "upshape",
    "itshape",
    "bfseries",
    "scshape",
    "textendash",
    "textemdash",
    "textquoteright",
    "textquoteleft",
    "textquotedblleft",
    "textquotedblright",
    "textquotesingle",
    "textregistered",
    "texttrademark",
    "textcopyright",
    "textdegree",
    "textasciitilde",
    "textasciicircum",
    "textbackslash",
    "textunderscore",
    "textbar",
    "textless",
    "textgreater",
    "textbullet",
    "textperiodcentered",
    "textellipsis",
    "textmu",
    "ldots",
    "dots",
    "S",
    "P",
    "dag",
    "ddag",
    "pounds",
    "copyright",
    "guillemotleft",
    "guillemotright",
    "TeX",
    "LaTeX",
];
const MATH_MACROS: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "delta",
    "epsilon",
    "varepsilon",
    "zeta",
    "eta",
    "theta",
    "vartheta",
    "iota",
    "kappa",
    "lambda",
    "mu",
    "nu",
    "xi",
    "pi",
    "varpi",
    "rho",
    "varrho",
    "sigma",
    "varsigma",
    "tau",
    "upsilon",
    "phi",
    "varphi",
    "chi",
    "psi",
    "omega",
    "Gamma",
    "Delta",
    "Theta",
    "Lambda",
    "Xi",
    "Pi",
    "Sigma",
    "Upsilon",
    "Phi",
    "Psi",
    "Omega",
    "upalpha",
    "upbeta",
    "upgamma",
    "updelta",
    "upepsilon",
    "upmu",
    "uppi",
    "upsigma",
    "uptau",
    "upphi",
    "upomega",
    "times",
    "cdot",
    "pm",
    "mp",
    "div",
    "ast",
    "star",
    "circ",
    "bullet",
    "leq",
    "geq",
    "le",
    "ge",
    "neq",
    "ne",
    "approx",
    "sim",
    "simeq",
    "cong",
    "equiv",
    "propto",
    "ll",
    "gg",
    "infty",
    "partial",
    "nabla",
    "sum",
    "prod",
    "int",
    "oint",
    "sqrt",
    "frac",
    "dfrac",
    "tfrac",
    "binom",
    "log",
    "ln",
    "exp",
    "sin",
    "cos",
    "tan",
    "lim",
    "sup",
    "inf",
    "max",
    "min",
    "det",
    "to",
    "rightarrow",
    "leftarrow",
    "Rightarrow",
    "Leftarrow",
    "leftrightarrow",
    "Leftrightarrow",
    "mapsto",
    "uparrow",
    "downarrow",
    "in",
    "notin",
    "ni",
    "subset",
    "subseteq",
    "supset",
    "supseteq",
    "cup",
    "cap",
    "setminus",
    "emptyset",
    "varnothing",
    "forall",
    "exists",
    "neg",
    "lnot",
    "land",
    "lor",
    "wedge",
    "vee",
    "ell",
    "hbar",
    "imath",
    "jmath",
    "prime",
    "cdots",
    "vdots",
    "ddots",
    "langle",
    "rangle",
    "lbrace",
    "rbrace",
    "lfloor",
    "rfloor",
    "lceil",
    "rceil",
    "mid",
    "vert",
    "Vert",
    "parallel",
    "perp",
    "hat",
    "tilde",
    "bar",
    "vec",
    "dot",
    "ddot",
    "breve",
    "check",
    "acute",
    "grave",
    "overline",
    "underline",
    "widehat",
    "widetilde",
    "overrightarrow",
    "left",
    "right",
    "big",
    "Big",
    "bigl",
    "bigr",
    "Bigl",
    "Bigr",
    "text",
    "mathnormal",
    "operatorname",
    "boldsymbol",
    "quad",
    "qquad",
    "less",
    "greater",
    "mathsemicolon",
    "mathcolon",
    "mathplus",
    "mathhyphen",
    "mathslash",
];
const CROSSREF_TYPES: &[(&str, &str)] = &[
    ("journal-article", "article"),
    ("article-journal", "article"),
    ("proceedings-article", "inproceedings"),
    ("paper-conference", "inproceedings"),
    ("book-chapter", "incollection"),
    ("chapter", "incollection"),
    ("book", "book"),
    ("monograph", "book"),
    ("edited-book", "book"),
    ("dissertation", "phdthesis"),
    ("thesis", "phdthesis"),
    ("report", "techreport"),
    ("Journal Articles", "article"),
    ("Conference and Workshop Papers", "inproceedings"),
    ("Parts in Books or Collections", "incollection"),
    ("Books and Theses", "book"),
    ("article", "article"),
];
const DBLP_VENUES: &[(&str, &str)] = &[
    ("NIPS", "Advances in Neural Information Processing Systems"),
    (
        "NeurIPS",
        "Advances in Neural Information Processing Systems",
    ),
    (
        "ICLR",
        "International Conference on Learning Representations (ICLR)",
    ),
    (
        "ICML",
        "International Conference on Machine Learning (ICML)",
    ),
    (
        "CVPR",
        "Conference on Computer Vision and Pattern Recognition (CVPR)",
    ),
    ("ICCV", "International Conference on Computer Vision (ICCV)"),
    ("ECCV", "European Conference on Computer Vision (ECCV)"),
    (
        "ACL",
        "Annual Meeting of the Association for Computational Linguistics (ACL)",
    ),
    (
        "EMNLP",
        "Conference on Empirical Methods in Natural Language Processing (EMNLP)",
    ),
    (
        "NAACL",
        "Conference of the North American Chapter of the Association for Computational Linguistics (NAACL)",
    ),
    (
        "NAACL-HLT",
        "Conference of the North American Chapter of the Association for Computational Linguistics (NAACL)",
    ),
    ("AAAI", "AAAI Conference on Artificial Intelligence (AAAI)"),
    (
        "IJCAI",
        "International Joint Conference on Artificial Intelligence (IJCAI)",
    ),
    (
        "AISTATS",
        "International Conference on Artificial Intelligence and Statistics (AISTATS)",
    ),
    (
        "KDD",
        "ACM SIGKDD Conference on Knowledge Discovery and Data Mining (KDD)",
    ),
    ("COLT", "Conference on Learning Theory (COLT)"),
    (
        "UAI",
        "Conference on Uncertainty in Artificial Intelligence (UAI)",
    ),
    (
        "OSDI",
        "USENIX Symposium on Operating Systems Design and Implementation (OSDI)",
    ),
    (
        "SOSP",
        "ACM Symposium on Operating Systems Principles (SOSP)",
    ),
    (
        "NSDI",
        "USENIX Symposium on Networked Systems Design and Implementation (NSDI)",
    ),
    (
        "USENIX ATC",
        "USENIX Annual Technical Conference (USENIX ATC)",
    ),
    (
        "J. Mach. Learn. Res.",
        "Journal of Machine Learning Research",
    ),
    (
        "Trans. Mach. Learn. Res.",
        "Transactions on Machine Learning Research",
    ),
    (
        "Trans. Assoc. Comput. Linguistics",
        "Transactions of the Association for Computational Linguistics",
    ),
    ("Comput. Linguistics", "Computational Linguistics"),
    ("Commun. ACM", "Communications of the ACM"),
    ("J. ACM", "Journal of the ACM"),
    ("ACM Comput. Surv.", "ACM Computing Surveys"),
    ("Proc. VLDB Endow.", "Proceedings of the VLDB Endowment"),
    ("Neural Comput.", "Neural Computation"),
    ("Mach. Learn.", "Machine Learning"),
    ("Artif. Intell.", "Artificial Intelligence"),
    (
        "Int. J. Comput. Vis.",
        "International Journal of Computer Vision",
    ),
    (
        "IEEE Trans. Pattern Anal. Mach. Intell.",
        "IEEE Transactions on Pattern Analysis and Machine Intelligence",
    ),
    ("Nat.", "Nature"),
];
