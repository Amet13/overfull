//! The offline and result-based Problem builders of `refs/extra.ts`
//! (docs/design/rust-rewrite.md, phase 4): retracted works, the retraction note, published
//! versions of arXiv preprints, duplicates, uncited entries, truncated authors, unprotected
//! acronyms, inconsistent venues and missing venue DOIs.
//!
//! JavaScript details kept: `trim()` and `\s` use the set of `ids::is_js_space`, string
//! lengths are UTF-16 units, `/i` and `\b` are ASCII-only, and `??` keeps empty strings.

#![allow(
    clippy::implicit_hasher,
    clippy::similar_names,
    clippy::single_match_else
)]

use crate::hygiene::{truncates_authors, unprotected_acronyms};
use crate::ids::is_js_space;
use crate::jsnum::js_string;
use crate::kind::identifiers_of;
use crate::matching::bib_year;
use crate::normalize::normalize_title;
use crate::verdict::RefResult;
use overfull_bib::BibEntry;
use overfull_model::{CheckId, Location, Problem, Severity};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

fn data(value: &Value) -> Option<Map<String, Value>> {
    value.as_object().cloned()
}

fn problem(
    rule: &str,
    severity: Severity,
    message: String,
    location: Option<Location>,
    entry: Option<&BibEntry>,
) -> Problem {
    Problem {
        rule: rule.to_string(),
        check: CheckId::References,
        severity,
        message,
        location,
        detail: None,
        fix: None,
        related: None,
        evidence: entry.filter(|e| !e.raw.is_empty()).map(|e| e.raw.clone()),
        data: None,
    }
}

/// `entry?.line ? { line, file? } : undefined`, and the result's own location first.
pub(crate) fn location_of(
    result: Option<&RefResult>,
    entry: Option<&BibEntry>,
) -> Option<Location> {
    if let Some(loc) = result
        .and_then(|r| r.location.as_ref())
        .filter(|v| !v.is_null())
    {
        return serde_json::from_value(loc.clone()).ok();
    }
    entry.filter(|e| e.line != 0).map(|e| Location {
        file: e.file.clone().filter(|f| !f.is_empty()),
        line: Some(e.line),
        column: None,
        end_line: None,
        end_column: None,
        page: None,
    })
}

/// JavaScript truthiness of a copied JSON value, as text, for the values `String(x)` makes
/// sense of (a string, a number or `true`).
fn truthy_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => n
            .as_f64()
            .filter(|x| *x != 0.0 && !x.is_nan())
            .map(js_string),
        Value::Bool(true) => Some("true".to_string()),
        _ => None,
    }
}

fn text_field(v: &Value, name: &str) -> Option<String> {
    v.get(name).and_then(truthy_text)
}

/// `reference-retracted`: CrossRef records the matched work as retracted or withdrawn.
#[must_use]
pub fn retracted_problems(
    results: &[RefResult],
    by_key: &HashMap<String, &BibEntry>,
) -> Vec<Problem> {
    let mut out = Vec::new();
    for r in results {
        let Some(n) = r.retraction.as_ref().filter(|n| truthy(n)) else {
            continue;
        };
        let entry = by_key.get(&r.key).copied();
        let kind = n.get("kind").and_then(Value::as_str).unwrap_or("");
        let word = if kind == "withdrawal" {
            "withdrawn"
        } else {
            "retracted"
        };
        let doi = n.get("doi").and_then(truthy_text).unwrap_or_default();
        let who = n
            .get("assertedBy")
            .and_then(truthy_text)
            .map(|s| match s.as_str() {
                "retraction-watch" => "Retraction Watch".to_string(),
                "publisher" => "the publisher".to_string(),
                _ => s,
            });
        let notice = text_field(n, "noticeDoi").map(|d| format!("https://doi.org/{d}"));
        let date = text_field(n, "date");
        let mut p = problem(
            "reference-retracted",
            Severity::Error,
            format!("`{}` is recorded as {word} (DOI {doi})", r.key),
            location_of(Some(r), entry),
            entry,
        );
        let detail: Vec<String> = [
            Some(format!(
                "CrossRef lists a {kind} for {doi}{}{}.",
                date.as_ref()
                    .map(|d| format!(", dated {d}"))
                    .unwrap_or_default(),
                who.as_ref()
                    .map(|w| format!(", asserted by {w}"))
                    .unwrap_or_default()
            )),
            notice.as_ref().map(|u| format!("Notice: {u}")),
        ]
        .into_iter()
        .flatten()
        .collect();
        p.detail = Some(detail.join(" "));
        p.fix = Some(format!(
            "Read the notice{}. Do not cite the work as sound evidence: replace it with a work that stands, or cite it only to say it was {word}, together with the notice.",
            notice
                .as_ref()
                .map(|u| format!(" ({u})"))
                .unwrap_or_default()
        ));
        let mut d = json!({ "key": r.key, "doi": n.get("doi").cloned().unwrap_or(Value::Null), "kind": n.get("kind").cloned().unwrap_or(Value::Null) });
        for (name, source) in [
            ("noticeDoi", "noticeDoi"),
            ("date", "date"),
            ("assertedBy", "assertedBy"),
        ] {
            if let Some(v) = n.get(source).filter(|v| truthy(v)) {
                d[name] = v.clone();
            }
        }
        p.data = data(&d);
        out.push(p);
    }
    out
}

/// JavaScript truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `reference-retraction-unchecked`: one note for the run when CrossRef could not be asked
/// about some works.
#[must_use]
pub fn retraction_unchecked_problems(results: &[RefResult]) -> Vec<Problem> {
    let missed: Vec<&RefResult> = results
        .iter()
        .filter(|r| {
            r.retraction_unchecked
                .as_ref()
                .is_some_and(|s| !s.is_empty())
        })
        .collect();
    let Some(last) = missed.last() else {
        return Vec::new();
    };
    let reason = last.retraction_unchecked.clone().unwrap_or_default();
    let keys: Vec<&str> = missed.iter().map(|r| r.key.as_str()).collect();
    let n = keys.len();
    let list: Vec<String> = keys.iter().map(|k| format!("`{k}`")).collect();
    let mut p = problem(
        "reference-retraction-unchecked",
        Severity::Info,
        format!("retraction check incomplete: {reason}"),
        None,
        None,
    );
    p.detail = Some(format!(
        "{n} matched {} not checked for a retraction or withdrawal: {}.",
        if n == 1 { "work was" } else { "works were" },
        list.join(", ")
    ));
    p.fix = Some(
        "Run `overfull check` again later; only the works that were missed are asked about again."
            .to_string(),
    );
    p.data = data(&json!({ "keys": keys, "reason": reason }));
    vec![p]
}

/// `reference-published-version`: the entry's arXiv record names a published DOI.
#[must_use]
pub fn published_version_problems(
    results: &[RefResult],
    by_key: &HashMap<String, &BibEntry>,
) -> Vec<Problem> {
    let mut out = Vec::new();
    for r in results {
        let entry = by_key.get(&r.key).copied();
        let doi = r
            .matched
            .as_ref()
            .and_then(|m| m.doi.as_deref())
            .filter(|d| !d.is_empty());
        let (Some(entry), Some(doi)) = (entry, doi) else {
            continue;
        };
        if r.source.as_deref() != Some("arxiv") || doi.starts_with("10.48550/") {
            continue;
        }
        if r.status != "verified" && r.status != "mismatch" {
            continue;
        }
        // An entry that already carries a DOI points at a published version itself.
        if identifiers_of(entry).doi.is_some() || entry.get("doi").is_some_and(|d| !d.is_empty()) {
            continue;
        }
        let mut p = problem(
            "reference-published-version",
            Severity::Info,
            format!(
                "`{}` is an arXiv preprint whose arXiv record names a published version (DOI {doi})",
                r.key
            ),
            location_of(Some(r), Some(entry)),
            Some(entry),
        );
        p.detail = Some("The arXiv record of this paper gives a DOI for the published article. If you read the published version, cite that; if you read the preprint, keep this entry.".to_string());
        p.fix = Some(format!(
            "Run `overfull cite {doi}`, use the key it prints in `\\cite{{}}`, and remove this entry if nothing else cites it."
        ));
        let mut d = json!({ "key": r.key, "doi": doi });
        if let Some(t) = r
            .matched
            .as_ref()
            .map(|m| m.title.as_str())
            .filter(|t| !t.is_empty())
        {
            d["title"] = json!(t);
        }
        p.data = data(&d);
        out.push(p);
    }
    out
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn what(kind: &str) -> &'static str {
    match kind {
        "doi" => "the same DOI",
        "arxiv" => "the same arXiv id",
        _ => "the same title and year",
    }
}

fn duplicate_keys(entry: &BibEntry) -> Vec<(&'static str, String)> {
    let ids = identifiers_of(entry);
    let mut keys = Vec::new();
    if let Some(doi) = ids.doi.filter(|d| !d.is_empty()) {
        keys.push(("doi", doi.to_lowercase()));
    }
    if let Some(id) = ids.arxiv_id.filter(|d| !d.is_empty()) {
        keys.push(("arxiv", id.to_lowercase()));
    }
    let title = normalize_title(entry.get("title").unwrap_or(""), true);
    // A very short title ("Introduction") says nothing about which work is meant.
    if let Some(year) = bib_year(entry).filter(|_| utf16_len(&title) >= 12) {
        keys.push(("title", format!("{title}|{year}")));
    }
    keys
}

/// `reference-duplicate`: two entries for one work (same DOI, same arXiv id, or same
/// normalized title and year). Reported once per later entry, naming the first.
#[must_use]
pub fn duplicate_problems(entries: &[BibEntry]) -> Vec<Problem> {
    let mut first: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let mut reported = false;
        for (kind, value) in duplicate_keys(entry) {
            let id = format!("{kind}:{value}");
            let Some(&earlier_at) = first.get(&id) else {
                first.insert(id, index);
                continue;
            };
            if reported || earlier_at == index {
                continue;
            }
            reported = true;
            let earlier = &entries[earlier_at];
            let mut p = problem(
                "reference-duplicate",
                Severity::Warning,
                format!(
                    "`{}` and `{}` are the same work ({})",
                    entry.key,
                    earlier.key,
                    what(kind)
                ),
                location_of(None, Some(entry)),
                Some(entry),
            );
            let value_text = if kind == "title" {
                String::new()
            } else {
                format!(": {value}")
            };
            let place = if earlier.line == 0 {
                String::new()
            } else {
                let file = earlier
                    .file
                    .as_ref()
                    .filter(|f| !f.is_empty())
                    .map(|f| format!(" of {f}"))
                    .unwrap_or_default();
                format!(" (line {}{file})", earlier.line)
            };
            p.detail = Some(format!(
                "Both entries have {}{value_text}. `{}` comes first{place}.",
                what(kind),
                earlier.key
            ));
            p.fix = Some("Keep one entry, use its key in every `\\cite{}`, and delete the other. If they are two different works (for example two editions), give them different titles or years.".to_string());
            p.data = data(&json!({ "key": entry.key, "duplicateOf": earlier.key, "by": kind }));
            out.push(p);
        }
    }
    out
}

/// `reference-uncited`: entries whose key no `\cite` uses.
#[must_use]
pub fn uncited_problems(entries: &[BibEntry], cited: &[String]) -> Vec<Problem> {
    entries
        .iter()
        .filter(|e| !cited.iter().any(|c| c == &e.key))
        .map(|entry| {
            let mut p = problem(
                "reference-uncited",
                Severity::Info,
                format!(
                    "`{}` is in the bibliography but no `\\cite` uses it",
                    entry.key
                ),
                location_of(None, Some(entry)),
                None,
            );
            p.fix = Some(
                "Cite it where it belongs, or remove the entry if you do not need it.".to_string(),
            );
            p.data = data(&json!({ "key": entry.key }));
            p
        })
        .collect()
}

/// `reference-truncated-authors`: the `author` field ends with `and others`, `et al.` or `...`.
#[must_use]
pub fn truncated_authors_problems(entries: &[BibEntry]) -> Vec<Problem> {
    entries
        .iter()
        .filter(|e| truncates_authors(e.get("author").unwrap_or("")))
        .map(|entry| {
            let mut p = problem(
                "reference-truncated-authors",
                Severity::Info,
                format!("`{}` lists only some of its authors (the author field ends with an abbreviation)", entry.key),
                location_of(None, Some(entry)),
                Some(entry),
            );
            p.detail = Some("The author field ends with `and others`, `et al.` or an ellipsis, so the reference list cannot show every author, and a lookup cannot tell which authors you meant. Many exports from Google Scholar and arXiv do this.".to_string());
            p.fix = Some("Replace the abbreviated list with the full author list from the publisher page, or run `overfull cite <doi>` to add a complete entry. Most venues accept `et al.` in the PDF, which the bibliography style adds by itself.".to_string());
            p.data = data(&json!({ "key": entry.key }));
            p
        })
        .collect()
}

/// `reference-unprotected-acronym`: the title has acronyms outside braces.
#[must_use]
pub fn unprotected_acronym_problems(entries: &[BibEntry]) -> Vec<Problem> {
    let mut out = Vec::new();
    for entry in entries {
        let words = unprotected_acronyms(entry.get("title").unwrap_or(""));
        if words.is_empty() {
            continue;
        }
        let list: Vec<String> = words.iter().map(|w| format!("`{w}`")).collect();
        let mut p = problem(
            "reference-unprotected-acronym",
            Severity::Warning,
            format!(
                "`{}` has a title with unprotected capitals: {}",
                entry.key,
                list.join(", ")
            ),
            location_of(None, Some(entry)),
            Some(entry),
        );
        p.detail = Some("Bibliography styles that use sentence case for titles (plain, abbrv, ieeetr and many conference styles) lowercase every capital that is not inside braces, so BERT is printed as Bert.".to_string());
        p.fix = Some(format!(
            "Put braces around the capitals in the title, for example `{{{}}}`. Ignore this if your style keeps titles as written.",
            words[0]
        ));
        p.data = data(&json!({ "key": entry.key, "words": words }));
        out.push(p);
    }
    out
}

const VENUE_FAMILIES: [(&str, &str); 13] = [
    (
        "NeurIPS",
        r"neural information processing systems|\bneurips\b|\bnips\b",
    ),
    (
        "ICML",
        r"international conference on machine learning|\bicml\b",
    ),
    (
        "ICLR",
        r"international conference on learning representations|\biclr\b",
    ),
    ("CVPR", r"computer vision and pattern recognition|\bcvpr\b"),
    (
        "ICCV",
        r"international conference on computer vision|\biccv\b",
    ),
    ("ECCV", r"european conference on computer vision|\beccv\b"),
    (
        "ACL",
        r"annual meeting of the association for computational linguistics|\bacl\b",
    ),
    (
        "EMNLP",
        r"empirical methods in natural language processing|\bemnlp\b",
    ),
    (
        "NAACL",
        r"north american chapter of the association|\bnaacl\b",
    ),
    (
        "AAAI",
        r"aaai conference on artificial intelligence|\baaai\b",
    ),
    (
        "IJCAI",
        r"joint conference on artificial intelligence|\bijcai\b",
    ),
    (
        "AISTATS",
        r"artificial intelligence and statistics|\baistats\b",
    ),
    ("KDD", r"knowledge discovery and data mining|\bkdd\b"),
];

static FAMILY_RES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    VENUE_FAMILIES
        .iter()
        .map(|(family, re)| (*family, Regex::new(re).expect("venue family")))
        .collect()
});
static TEX_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\[a-zA-Z@]+\*?").expect("command"));
static ORDINAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)[0-9]+(?:st|nd|rd|th)?(?-u:\b)").expect("ordinal"));
static PROCEEDINGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ *(?:in +)?proceedings +of +(?:the +)?").expect("proceedings"));
static NOT_A_VENUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:findings|workshops?|companion|tutorials?|demos?|demonstrations?)\b")
        .expect("excluded")
});

/// The venue a `booktitle` or `journal` names: the family (`NeurIPS`) and its spelling.
#[must_use]
pub fn venue_spelling(name: &str) -> Option<(&'static str, String)> {
    if name.is_empty() {
        return None;
    }
    let step = TEX_COMMAND.replace_all(name, " ");
    let step: String = step
        .chars()
        .map(|c| {
            if matches!(c, '{' | '}' | '~' | '\\') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let step = step.to_lowercase();
    let step = ORDINAL.replace_all(&step, " ");
    let step: String = {
        let mut out = String::new();
        let mut gap = false;
        for c in step.chars() {
            if c.is_ascii_lowercase() {
                out.push(c);
                gap = false;
            } else if !gap {
                out.push(' ');
                gap = true;
            }
        }
        out
    };
    let step = PROCEEDINGS.replace(&step, "");
    let mut spelling = String::new();
    for word in step.split(' ').filter(|w| !w.is_empty()) {
        if !spelling.is_empty() {
            spelling.push(' ');
        }
        spelling.push_str(word);
    }
    if spelling.is_empty() || NOT_A_VENUE.is_match(&spelling) {
        return None;
    }
    FAMILY_RES
        .iter()
        .find(|(_, re)| re.is_match(&spelling))
        .map(|(family, _)| (*family, spelling))
}

struct Group<'a> {
    spelling: String,
    name: String,
    entries: Vec<&'a BibEntry>,
}

/// `reference-inconsistent-venue`: one venue spelled two or more ways across entries.
#[must_use]
pub fn inconsistent_venue_problems(entries: &[BibEntry]) -> Vec<Problem> {
    let mut families: Vec<(&'static str, Vec<Group>)> = Vec::new();
    for entry in entries {
        let Some(raw) = entry.get("booktitle").or_else(|| entry.get("journal")) else {
            continue;
        };
        let Some((family, spelling)) = venue_spelling(raw) else {
            continue;
        };
        let at = match families.iter().position(|(f, _)| *f == family) {
            Some(at) => at,
            None => {
                families.push((family, Vec::new()));
                families.len() - 1
            }
        };
        let groups = &mut families[at].1;
        match groups.iter_mut().find(|g| g.spelling == spelling) {
            Some(g) => g.entries.push(entry),
            None => groups.push(Group {
                name: raw
                    .replace(['{', '}'], "")
                    .trim_matches(is_js_space)
                    .to_string(),
                spelling,
                entries: vec![entry],
            }),
        }
    }
    let mut out = Vec::new();
    for (family, groups) in &families {
        if groups.len() < 2 {
            continue;
        }
        let mut main = &groups[0];
        for g in groups {
            if g.entries.len() > main.entries.len() {
                main = g;
            }
        }
        let mut odd: Vec<&BibEntry> = groups
            .iter()
            .filter(|g| !std::ptr::eq(*g, main))
            .flat_map(|g| g.entries.iter().copied())
            .collect();
        odd.sort_by_key(|e| e.line);
        let first = odd[0];
        let list: Vec<String> = groups
            .iter()
            .map(|g| format!("\"{}\" ({})", g.name, g.entries.len()))
            .collect();
        let keys: Vec<String> = odd.iter().map(|e| format!("`{}`", e.key)).collect();
        let mut p = problem(
            "reference-inconsistent-venue",
            Severity::Info,
            format!(
                "{family} is spelled {} different ways in the bibliography",
                groups.len()
            ),
            location_of(None, Some(first)),
            Some(first),
        );
        p.detail = Some(format!(
            "Spellings found: {}. The most common is \"{}\". Entries that differ: {}.",
            list.join(", "),
            main.name,
            keys.join(", ")
        ));
        p.fix = Some(format!(
            "Use one spelling in every entry, for example \"{}\". Many venues ask for a consistent form, and a style that abbreviates venue names works best when the names match.",
            main.name
        ));
        let spellings: Vec<Value> = groups
            .iter()
            .map(|g| {
                json!({
                    "name": g.name,
                    "keys": g.entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
                })
            })
            .collect();
        p.data = data(&json!({ "family": family, "spellings": spellings }));
        out.push(p);
    }
    out
}

static PREPRINT_VENUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u:\b)(?i-u:arxiv|corr|openreview|ssrn|biorxiv|medrxiv|preprint)(?-u:\b)")
        .expect("preprint")
});

fn nonempty<'a>(entry: &'a BibEntry, name: &str) -> Option<&'a str> {
    entry.get(name).filter(|v| !v.is_empty())
}

fn is_preprint_entry(entry: &BibEntry) -> bool {
    if nonempty(entry, "eprint").is_some()
        || nonempty(entry, "archiveprefix").is_some()
        || nonempty(entry, "eprinttype").is_some()
    {
        return true;
    }
    let venue = entry
        .get("journal")
        .or_else(|| entry.get("booktitle"))
        .or_else(|| entry.get("howpublished"))
        .unwrap_or("");
    PREPRINT_VENUE.is_match(venue)
}

/// `reference-missing-venue-doi`: a published-looking entry with no venue, or no `doi` or `url`.
#[must_use]
pub fn missing_venue_doi_problems(entries: &[BibEntry]) -> Vec<Problem> {
    let mut out = Vec::new();
    for entry in entries {
        let field = match entry.kind.as_str() {
            "article" => "journal",
            "inproceedings" | "conference" | "incollection" => "booktitle",
            _ => continue,
        };
        if is_preprint_entry(entry) {
            continue;
        }
        let blank = |name: &str| {
            entry
                .get(name)
                .is_none_or(|v| v.trim_matches(is_js_space).is_empty())
        };
        let mut missing: Vec<&str> = Vec::new();
        if blank(field) {
            missing.push(field);
        }
        if blank("doi") && blank("url") {
            missing.push("doi");
        }
        if missing.is_empty() {
            continue;
        }
        let mut p = problem(
            "reference-missing-venue-doi",
            Severity::Info,
            format!("`{}` has no {}", entry.key, missing.join(" and no ")),
            location_of(None, Some(entry)),
            Some(entry),
        );
        p.detail = Some(format!(
            "An `@{}` entry is expected to name where it was published (`{field}`) and to give a `doi` or `url`. Without them a reader and a lookup cannot find the paper, and reviewers often ask for them.",
            entry.kind
        ));
        p.fix = Some("Add the missing fields from the publisher page, or run `overfull cite <doi>` to get a complete entry.".to_string());
        p.data = data(&json!({ "key": entry.key, "missing": missing }));
        out.push(p);
    }
    out
}
