//! Unresolved references ("??") and citations ("[?]") in the PDF text, ported from
//! `pdf/output.ts`. Positions are UTF-16 units, as in the TypeScript, because the evidence
//! snippets are cut by them.

use crate::js::{WS, collapse_space, lossy, trim_units};
use crate::types::PdfFacts;
use fancy_regex::{Regex as Fancy, RegexBuilder};
use overfull_model::{CheckId, Location, Problem, Severity};
use regex::Regex;
use serde_json::{Map, json};
use std::sync::LazyLock;

const REF_WORDS: &[&str] = &[
    "Figure",
    "Figures",
    r"Fig\.",
    r"Figs\.",
    "Table",
    "Tables",
    r"Tab\.",
    "Section",
    "Sections",
    r"Sec\.",
    r"Secs\.",
    "Chapter",
    "Chapters",
    r"Ch\.",
    "Appendix",
    "Appendices",
    r"App\.",
    "Equation",
    "Equations",
    r"Eq\.",
    r"Eqs\.",
    "Algorithm",
    r"Alg\.",
    "Listing",
    "Theorem",
    r"Thm\.",
    "Lemma",
    "Definition",
    r"Def\.",
    "Corollary",
    "Proposition",
    r"Prop\.",
    "Example",
    "Remark",
    "Line",
    "Lines",
    "Page",
    "Pages",
    r"p\.",
    r"pp\.",
    "Part",
    "Step",
    "Footnote",
    "§",
];

/// JavaScript's multiline line terminators; `^` and `$` of the `m` flag use them.
const NOT_EOL: &str = r"[^\n\r\x{2028}\x{2029}]";

/// A pattern with lookarounds. It counts at least one backtrack per position searched, so
/// the default limit (a million) is passed in a long PDF and the rest goes unread.
#[allow(clippy::result_large_err)] // the error type is fancy-regex's
fn fancy(pattern: &str) -> fancy_regex::Result<Fancy> {
    RegexBuilder::new(pattern)
        .backtrack_limit(100_000_000)
        .build()
}

static CONTEXT_REF: LazyLock<Fancy> = LazyLock::new(|| {
    fancy(&format!(
        r"(?i)(?<!\p{{L}})(?:{})[{WS}~]*\(?\?\?\)?",
        REF_WORDS.join("|")
    ))
    .expect("pattern")
});
static STANDALONE_REF: LazyLock<Fancy> = LazyLock::new(|| {
    fancy(&format!(
        r"(?:\(\?\?\))|(?:(?:(?<!{NOT_EOL})|(?<=[{WS}(\[]))\?\?(?:(?=[.,;:)\]])|(?:(?=[{WS}]*(?!{NOT_EOL})))))"
    ))
    .expect("pattern")
});
static BARE_QQ: LazyLock<Fancy> = LazyLock::new(|| fancy(r"(?<!\?)\?\?(?!\?)").expect("pattern"));
static PROSE_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)(?:^|[^\p{{L}}\p{{N}}_])(?:see|in|of|from|by|and|or|to|cf\.|with|on|under|at|than|like|as|per|also)[{WS}~]{{1,3}}$"
    ))
    .expect("pattern")
});
static PROSE_AFTER: LazyLock<Fancy> = LazyLock::new(|| {
    fancy(&format!(
        r"(?i)^[{WS}]{{1,3}}(?:and|or|shows?|for|to|in|is|are|was|were|we|that|which|with|of|on|gives?|illustrates?|lists?|summari[sz]es?|presents?|describes?|compares?|reports?|depicts?)(?![\p{{L}}\p{{N}}_])"
    ))
    .expect("pattern")
});
static UNRESOLVED_CITE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\[\?(?:[{WS}]*[,;][{WS}]*\?)*\]")).expect("pattern"));

#[derive(Clone, Copy)]
struct Hit {
    index: usize,
    length: usize,
}

/// A page text with the map from byte offsets to UTF-16 offsets.
#[allow(clippy::struct_field_names)]
struct Text<'a> {
    text: &'a str,
    units: Vec<u16>,
    offsets: Vec<usize>,
}

impl<'a> Text<'a> {
    fn new(text: &'a str) -> Self {
        let mut offsets = vec![0; text.len() + 1];
        let mut units = 0;
        for (i, c) in text.char_indices() {
            for o in offsets.iter_mut().skip(i).take(c.len_utf8()) {
                *o = units;
            }
            units += c.len_utf16();
        }
        offsets[text.len()] = units;
        Self {
            text,
            units: text.encode_utf16().collect(),
            offsets,
        }
    }

    fn hit(&self, start: usize, end: usize) -> Hit {
        Hit {
            index: self.offsets[start],
            length: self.offsets[end] - self.offsets[start],
        }
    }

    fn slice(&self, from: usize, to: usize) -> &[u16] {
        let to = to.min(self.units.len());
        &self.units[from.min(to)..to]
    }

    fn find_fancy(&self, re: &Fancy) -> Vec<Hit> {
        re.find_iter(self.text)
            .map_while(Result::ok)
            .map(|m| self.hit(m.start(), m.end()))
            .collect()
    }
}

fn is_ws(unit: u16) -> bool {
    crate::js::is_space_unit(unit)
}

/// A standalone "??" in running prose ("See ?? and the table"): whitespace or punctuation
/// on both sides and a prose word before or after it.
fn prose_hits(t: &Text) -> Vec<Hit> {
    let mut hits = Vec::new();
    for h in t.find_fancy(&BARE_QQ) {
        let i = h.index;
        let prev = if i == 0 {
            u16::from(b' ')
        } else {
            t.units[i - 1]
        };
        let next = t.units.get(i + 2).copied().unwrap_or(u16::from(b' '));
        let prev_ok = is_ws(prev) || b"~([".iter().any(|&c| u16::from(c) == prev);
        let next_ok = is_ws(next) || b".,;:)]".iter().any(|&c| u16::from(c) == next);
        if !prev_ok || !next_ok {
            continue;
        }
        let before = lossy(t.slice(i.saturating_sub(12), i));
        let after = lossy(t.slice(i + 2, i + 18));
        if PROSE_BEFORE.is_match(&before) || PROSE_AFTER.is_match(&after).unwrap_or(false) {
            hits.push(Hit {
                index: i,
                length: 2,
            });
        }
    }
    hits
}

fn ref_hits(t: &Text) -> Vec<Hit> {
    let ctx = t.find_fancy(&CONTEXT_REF);
    let covered = |i: usize| ctx.iter().any(|h| i >= h.index && i < h.index + h.length);
    let alone: Vec<Hit> = t
        .find_fancy(&STANDALONE_REF)
        .into_iter()
        .filter(|h| !covered(h.index + h.length - 1))
        .collect();
    let seen =
        |i: usize| covered(i + 1) || alone.iter().any(|h| i >= h.index && i < h.index + h.length);
    let prose: Vec<Hit> = prose_hits(t)
        .into_iter()
        .filter(|h| !seen(h.index))
        .collect();
    let mut all: Vec<Hit> = ctx.iter().copied().chain(alone).chain(prose).collect();
    all.sort_by_key(|h| h.index);
    all
}

/// The text from a hit onward (about 40 characters, whole words): a locator query that
/// starts on the hit's source line.
fn from_hit(t: &Text, index: usize, length: usize) -> String {
    let tail = collapse_space(t.slice(index, index + length + 48));
    let cut: &[u16] = if tail.len() > length + 40 {
        // `tail.slice(0, tail.lastIndexOf(' '))`; -1 drops the last unit.
        match tail.iter().rposition(|&u| u == u16::from(b' ')) {
            Some(p) => &tail[..p],
            None => &tail[..tail.len() - 1],
        }
    } else {
        &tail
    };
    lossy(trim_units(if cut.len() > length { cut } else { &tail }))
}

fn snippet(t: &Text, index: usize, length: usize) -> String {
    let start = index.saturating_sub(30);
    let end = (index + length + 30).min(t.units.len());
    lossy(trim_units(&collapse_space(t.slice(start, end))))
}

fn times(count: usize, what: &str, form: &str) -> String {
    if count == 1 {
        format!("\"{what}\" printed instead of {form}")
    } else {
        format!("\"{what}\" printed instead of {form} ({count} times)")
    }
}

/// Finds unresolved references ("??") and citations ("[?]") in the PDF text, one problem per
/// page and kind. Bare "??" inside code (`a ?? b`, `x??`) is not reported: a reference word,
/// parentheses or trailing punctuation is required.
pub fn pdf_output_problems(facts: &PdfFacts) -> Vec<Problem> {
    let mut problems = Vec::new();
    for page in &facts.pages {
        let t = Text::new(&page.text);
        let refs = ref_hits(&t);
        if let Some(first) = refs.first() {
            problems.push(problem(
                "pdf-unresolved-reference",
                times(refs.len(), "??", "a reference number"),
                "Check the label exists and is spelled the same in `\\label` and `\\ref`, then rebuild (latexmk runs LaTeX until references settle)",
                page.number,
                &t,
                refs.len(),
                *first,
            ));
        }
        let cites: Vec<Hit> = UNRESOLVED_CITE
            .find_iter(t.text)
            .map(|m| t.hit(m.start(), m.end()))
            .collect();
        if let Some(first) = cites.first() {
            problems.push(problem(
                "pdf-unresolved-citation",
                times(cites.len(), "[?]", "a citation"),
                "Add the missing key to the .bib file (or fix its spelling) and rerun biber/bibtex via latexmk",
                page.number,
                &t,
                cites.len(),
                *first,
            ));
        }
    }
    problems
}

fn problem(
    rule: &str,
    message: String,
    fix: &str,
    page: u32,
    t: &Text,
    count: usize,
    first: Hit,
) -> Problem {
    let mut data = Map::new();
    data.insert("count".into(), json!(count));
    data.insert(
        "locate".into(),
        json!(from_hit(t, first.index, first.length)),
    );
    Problem {
        rule: rule.into(),
        check: CheckId::Output,
        severity: Severity::Error,
        message,
        location: Some(Location {
            page: Some(page),
            ..Location::default()
        }),
        detail: None,
        fix: Some(fix.into()),
        related: None,
        evidence: Some(snippet(t, first.index, first.length)),
        data: Some(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{PdfInfo, PdfPage, PdfXmp};

    fn facts(pages: Vec<PdfPage>) -> PdfFacts {
        PdfFacts {
            page_count: u32::try_from(pages.len()).unwrap(),
            pages,
            info: PdfInfo::default(),
            xmp: PdfXmp::default(),
            language: None,
            title: None,
            tagged: false,
            has_struct_tree: false,
            display_doc_title: None,
            figures: Vec::new(),
            fonts: None,
            images: None,
            pdfua: None,
        }
    }

    fn page(number: u32, text: &str) -> PdfPage {
        PdfPage {
            number,
            text: text.into(),
            width_mm: 210.0,
            height_mm: 297.0,
            text_box: None,
            text_edges: None,
            small_text: None,
        }
    }

    fn run(text: &str) -> Vec<Problem> {
        pdf_output_problems(&facts(vec![page(4, text)]))
    }

    #[test]
    fn flags_unresolved_references() {
        for text in [
            "see Figure ?? for details",
            "as in Fig. ??.",
            "Eq. (??) shows",
            "by (??) we get",
            "Sections ?? and 3",
            "shown in ??.",
            "see §??",
            "See ?? and the table",
            "as shown in ?? we see",
            "Results in ?? show",
            "compare ?? with the baseline",
        ] {
            let rules: Vec<String> = run(text).into_iter().map(|p| p.rule).collect();
            assert_eq!(rules, ["pdf-unresolved-reference"], "{text}");
        }
    }

    #[test]
    fn ignores_question_marks_in_code() {
        for text in [
            "const x = a ?? b;",
            "regex a??b is lazy",
            "what?? really",
            "x ?? y",
            "const opts = options ?? defaults;",
            "really??? and then",
            "See ??? and more",
            "pattern a?? and b",
        ] {
            assert!(run(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn flags_unresolved_citations() {
        let p = run("prior work [?] and [?, ?] disagree");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].rule, "pdf-unresolved-citation");
        assert_eq!(p[0].data.as_ref().unwrap()["count"], 2);
    }

    #[test]
    fn counts_per_page_and_kind() {
        let p = pdf_output_problems(&facts(vec![
            page(1, "Figure ?? and Table ?? and (??) [?]"),
            page(2, "clean"),
            page(3, "see Fig. ??"),
        ]));
        let got: Vec<(String, Option<u32>, u64)> = p
            .iter()
            .map(|p| {
                (
                    p.rule.clone(),
                    p.location.as_ref().unwrap().page,
                    p.data.as_ref().unwrap()["count"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("pdf-unresolved-reference".to_string(), Some(1), 3),
                ("pdf-unresolved-citation".to_string(), Some(1), 1),
                ("pdf-unresolved-reference".to_string(), Some(3), 1),
            ]
        );
        assert!(
            p.iter()
                .all(|p| p.check == CheckId::Output && p.severity == Severity::Error)
        );
    }
}
