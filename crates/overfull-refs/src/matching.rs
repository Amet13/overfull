//! Compares one bib entry with one index record and decides whether the record confirms
//! the entry (verified), contradicts it (mismatch) or is unrelated (`refs/match.ts`).
//!
//! Thresholds: a title is a strong match at Dice >= 0.9 (or a main-title/subtitle match);
//! 0.75 to 0.9 with the same authors and year is "similar but different".

use crate::normalize::{fold_name, names_match, normalize_title, strip_markup, title_similarity};
use crate::types::{RecordAuthor, RefDifference, WorkRecord};
use overfull_bib::{BibEntry, parse_names};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub const STRONG_TITLE: f64 = 0.9;
const SIMILAR_TITLE: f64 = 0.75;
/// Below this, a record reached through the entry's own DOI is a different work.
const DIFFERENT_WORK_TITLE: f64 = 0.6;
/// Words of two or more letters a title needs before a shared title can be called a mismatch.
pub const DISTINCTIVE_TITLE_WORDS: usize = 6;
/// Words a title needs before an exact copy of it under other authors counts as wrong authors.
const EXACT_TITLE_WORDS: usize = 4;

/// What the matcher needs from a bib entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BibFacts {
    /// The title as written (TeX); unset when it has no letter or digit to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The entry has a title field, even one with nothing to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_title_field: Option<bool>,
    /// Folded surnames of personal authors (corporate authors excluded).
    pub surnames: Vec<String>,
    /// First listed author is personal (not `{ATLAS Collaboration}`).
    pub first_is_personal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Verified,
    Mismatch,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    pub record: WorkRecord,
    pub verdict: Verdict,
    pub title_score: f64,
    /// Fraction of the shorter author list found in the other; `None` when not comparable.
    pub author_overlap: Option<f64>,
    pub year_diff: Option<f64>,
    pub differences: Vec<RefDifference>,
    /// The entry's own DOI resolves to an unrelated work.
    pub different_work: bool,
    pub score: f64,
}

/// `String(n)` for the whole numbers years are.
fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{n:.0}")
    } else {
        n.to_string()
    }
}

static YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)(1[5-9][0-9][0-9]|20[0-9][0-9])(?-u:\b)").expect("year"));

pub fn bib_year(entry: &BibEntry) -> Option<i32> {
    let text = entry
        .get("year")
        .or_else(|| entry.get("date"))
        .unwrap_or("");
    YEAR.captures(text).and_then(|c| c[1].parse().ok())
}

pub fn bib_facts(entry: &BibEntry) -> BibFacts {
    let author_field = entry.get("author").or_else(|| entry.get("editor"));
    let people = parse_names(author_field);
    let surnames = people
        .iter()
        .filter(|p| !p.corporate)
        .map(|p| fold_name(&p.family))
        .filter(|s| !s.is_empty())
        .collect();
    let first_is_personal = people
        .first()
        .is_some_and(|p| !p.corporate && !fold_name(&p.family).is_empty());
    let mut facts = BibFacts {
        title: None,
        has_title_field: None,
        surnames,
        first_is_personal,
        author_text: None,
        year: None,
    };
    if let Some(title) = entry.get("title").filter(|t| !t.is_empty()) {
        facts.has_title_field = Some(true);
        if !normalize_title(title, true).is_empty() {
            facts.title = Some(title.to_string());
        }
    }
    facts.author_text = author_field.filter(|t| !t.is_empty()).map(str::to_string);
    facts.year = bib_year(entry);
    facts
}

fn record_name_matches(surname: &str, a: &RecordAuthor) -> bool {
    // Given/family swaps are common for East Asian names; accept either.
    names_match(surname, &fold_name(&a.family))
        || a.given
            .as_deref()
            .is_some_and(|g| !g.is_empty() && names_match(surname, &fold_name(g)))
}

fn author_overlap(facts: &BibFacts, record: &WorkRecord) -> Option<f64> {
    if facts.surnames.is_empty() || record.authors.is_empty() {
        return None;
    }
    let matched = facts
        .surnames
        .iter()
        .filter(|s| record.authors.iter().any(|a| record_name_matches(s, a)))
        .count();
    let shorter = facts.surnames.len().min(record.authors.len());
    Some(
        f64::from(u32::try_from(matched).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(shorter).unwrap_or(u32::MAX)),
    )
}

/// The bib's first author is among the record's first two authors (equal-contribution swaps).
fn first_author_ok(facts: &BibFacts, record: &WorkRecord) -> Option<bool> {
    let first = facts.surnames.first()?;
    if !facts.first_is_personal || first.is_empty() || record.authors.is_empty() {
        return None;
    }
    Some(
        record
            .authors
            .iter()
            .take(2)
            .any(|a| record_name_matches(first, a)),
    )
}

fn year_diff(facts: &BibFacts, record: &WorkRecord) -> Option<f64> {
    let year = f64::from(facts.year?);
    record
        .years
        .iter()
        .map(|y| (y - year).abs())
        .reduce(f64::min)
}

pub fn record_author_text(record: &WorkRecord) -> String {
    const MAX: usize = 3;
    let names: Vec<String> = record
        .authors
        .iter()
        .take(MAX)
        .map(|a| match a.given.as_deref() {
            Some(g) if !g.is_empty() => format!("{g} {}", a.family),
            _ => a.family.clone(),
        })
        .collect();
    names.join(", ")
        + if record.authors.len() > MAX {
            ", …"
        } else {
            ""
        }
}

/// The record year closest to the entry's (the first of equals).
fn closest_year(facts: &BibFacts, record: &WorkRecord) -> Option<f64> {
    let Some(year) = facts.year else {
        return record.years.first().copied();
    };
    let year = f64::from(year);
    let mut best: Option<f64> = None;
    for &y in &record.years {
        if best.is_none_or(|b| (y - year).abs() < (b - year).abs()) {
            best = Some(y);
        }
    }
    best
}

struct Signals {
    title_score: f64,
    overlap: Option<f64>,
    first_ok: Option<bool>,
    years: Option<f64>,
}

fn differences_for(facts: &BibFacts, record: &WorkRecord, s: &Signals) -> Vec<RefDifference> {
    let mut diffs = Vec::new();
    if let Some(title) = facts.title.as_deref().filter(|t| !t.is_empty())
        && s.title_score < STRONG_TITLE
    {
        diffs.push(RefDifference {
            field: "title".into(),
            bib: title.to_string(),
            record: strip_markup(&record.title),
        });
    }
    if s.overlap == Some(0.0) || s.first_ok == Some(false) {
        diffs.push(RefDifference {
            field: "author".into(),
            bib: facts.author_text.clone().unwrap_or_default(),
            record: record_author_text(record),
        });
    }
    if s.years.is_some_and(|y| y > 1.0) {
        diffs.push(year_difference(facts, record));
    }
    diffs
}

fn year_difference(facts: &BibFacts, record: &WorkRecord) -> RefDifference {
    RefDifference {
        field: "year".into(),
        bib: facts.year.map_or("undefined".into(), |y| y.to_string()),
        record: closest_year(facts, record).map_or("undefined".into(), number_text),
    }
}

fn verdict_for(s: &Signals, identified: bool) -> (Verdict, bool) {
    let authors_conflict = s.overlap == Some(0.0) || s.first_ok == Some(false);
    let year_conflict = s.years.is_some_and(|y| y > 1.0);
    if s.title_score >= STRONG_TITLE {
        // Same title, other authors *and* another year: a different work that shares the title.
        if !identified && authors_conflict && year_conflict {
            return (Verdict::None, false);
        }
        let verdict = if authors_conflict || year_conflict {
            Verdict::Mismatch
        } else {
            Verdict::Verified
        };
        return (verdict, false);
    }
    let same_authors = s.overlap.is_some_and(|o| o > 0.0) && s.first_ok != Some(false);
    if s.title_score >= SIMILAR_TITLE && same_authors && !year_conflict {
        return (Verdict::Mismatch, false);
    }
    if !identified {
        return (Verdict::None, false);
    }
    // Reached through the entry's own DOI / arXiv id: the record *is* what the entry points to.
    let different_work = s.title_score < DIFFERENT_WORK_TITLE || !same_authors;
    (Verdict::Mismatch, different_work)
}

/// Record types that are often later re-deposits (posted copies, components), never the original.
const REDEPOSIT_TYPES: [&str; 5] = [
    "posted-content",
    "preprint",
    "other",
    "component",
    "dataset",
];

/// A posted copy that appeared after the entry's year says nothing about the original
/// publication, so a search hit like that is ignored.
fn is_later_redeposit(facts: &BibFacts, record: &WorkRecord, identified: bool) -> bool {
    let Some(year) = facts.year else {
        return false;
    };
    if identified || record.years.is_empty() {
        return false;
    }
    let min = record.years.iter().copied().reduce(f64::min).unwrap_or(0.0);
    REDEPOSIT_TYPES.contains(&record.kind.as_deref().unwrap_or("")) && min > f64::from(year + 1)
}

/// Assesses one record against an entry. `identified` means the record was reached through
/// the entry's own DOI or arXiv id rather than a search.
pub fn assess(facts: &BibFacts, record: &WorkRecord, identified: bool) -> Assessment {
    if is_later_redeposit(facts, record, identified) {
        return Assessment {
            record: record.clone(),
            verdict: Verdict::None,
            title_score: 0.0,
            author_overlap: None,
            year_diff: None,
            differences: Vec::new(),
            different_work: false,
            score: 0.0,
        };
    }
    let title_score = match facts.title.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => title_similarity(t, &record.title),
        None if identified => 1.0,
        None => 0.0,
    };
    let signals = Signals {
        title_score,
        overlap: author_overlap(facts, record),
        first_ok: first_author_ok(facts, record),
        years: year_diff(facts, record),
    };
    let (verdict, different_work) = verdict_for(&signals, identified);
    let mut differences = Vec::new();
    if verdict == Verdict::Mismatch {
        differences = differences_for(facts, record, &signals);
    } else if verdict == Verdict::Verified && signals.years == Some(1.0) {
        differences = vec![year_difference(facts, record)];
    }
    let score = signals.title_score + 0.3 * signals.overlap.unwrap_or(0.5)
        - 0.05 * signals.years.unwrap_or(0.0).min(10.0)
        + if record.doi.as_deref().is_some_and(|d| !d.is_empty()) {
            0.01
        } else {
            0.0
        };
    Assessment {
        record: record.clone(),
        verdict,
        title_score: signals.title_score,
        author_overlap: signals.overlap,
        year_diff: signals.years,
        differences,
        different_work,
        score,
    }
}

fn title_words(title: &str) -> usize {
    normalize_title(title, true)
        .split(' ')
        .filter(|w| w.encode_utf16().count() >= 2)
        .count()
}

/// A title long enough that unrelated works rarely share it: six words of two or more
/// letters. A title in a script written without spaces never is.
pub fn distinctive_title(title: &str) -> bool {
    title_words(title) >= DISTINCTIVE_TITLE_WORDS
}

/// A title long enough to identify a paper when it matches word for word.
pub fn identifying_title(title: &str) -> bool {
    title_words(title) >= EXACT_TITLE_WORDS
}

/// The record's title is the entry's (TeX) title word for word, after normalization. A near
/// match ("Is Attention All You Need?") is not.
pub fn exact_title(title: &str, record: &WorkRecord) -> bool {
    normalize_title(title, true) == normalize_title(&record.title, false)
}

/// German-style transliteration: "Mueller" and "Müller" (folded "muller") compare equal.
fn transliterated(name: &str) -> String {
    static VOWEL_E: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([aou])e").expect("e"));
    VOWEL_E.replace_all(name, "${1}").into_owned()
}

/// Any of the entry's authors is among the record's, also when one side transliterates or
/// swaps given and family name.
pub fn shares_an_author(facts: &BibFacts, record: &WorkRecord) -> bool {
    facts.surnames.iter().any(|s| {
        record.authors.iter().any(|a| {
            record_name_matches(s, a)
                || [Some(a.family.as_str()), a.given.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|n| {
                        !n.is_empty()
                            && names_match(&transliterated(s), &transliterated(&fold_name(n)))
                    })
        })
    })
}

/// A same-title record, as a mismatch with the entry: for when no record with this title
/// lists any of the entry's authors, so the entry's authors (and year) are what is wrong.
pub fn as_mismatch(facts: &BibFacts, a: &Assessment) -> Assessment {
    let signals = Signals {
        title_score: a.title_score,
        overlap: a.author_overlap,
        first_ok: first_author_ok(facts, &a.record),
        years: a.year_diff,
    };
    Assessment {
        verdict: Verdict::Mismatch,
        differences: differences_for(facts, &a.record, &signals),
        ..a.clone()
    }
}

/// Best assessment: any verified beats any mismatch; ties broken by score (first wins).
pub fn best_assessment(list: &[Assessment]) -> Option<&Assessment> {
    let rank = |a: &Assessment| match a.verdict {
        Verdict::Verified => 2,
        Verdict::Mismatch => 1,
        Verdict::None => 0,
    };
    let mut best: Option<&Assessment> = None;
    for a in list.iter().filter(|a| a.verdict != Verdict::None) {
        if best.is_none_or(|b| rank(a) > rank(b) || (rank(a) == rank(b) && a.score > b.score)) {
            best = Some(a);
        }
    }
    best
}
