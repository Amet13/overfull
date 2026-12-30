//! Where the main text ends, found without `\label{overfull:main-end}`, ported from
//! `main-end.ts`: the first References, Bibliography or appendix heading, from the PDF text
//! or the `.aux` table of contents.

use crate::tex::{is_js_space, read_group};
use fancy_regex::Regex;
use overfull_pdf::PdfPage;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const WS: &str = "[\\t\\n\\x0b\\x0c\\r \\u{a0}\\u{1680}\\u{2000}-\\u{200a}\\u{2028}\\u{2029}\\u{202f}\\u{205f}\\u{3000}\\u{feff}]";

/// Where the main text ends.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MainTextEnd {
    /// Last page of the main text (partial pages count as full pages).
    pub page: i64,
    /// The heading that follows the main text, as printed.
    pub heading: String,
    /// The page that heading is on.
    pub heading_page: i64,
}

fn re(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

static BACK_MATTER_LINE: LazyLock<Regex> = LazyLock::new(|| {
    let word = "References|REFERENCES|Bibliography|BIBLIOGRAPHY|Literature Cited|LITERATURE CITED|Appendices|APPENDICES|Appendix(?: [A-Z](?:[.:] [^\\n\\r\\u{2028}\\u{2029}]+)?)?|APPENDIX(?: [A-Z])?";
    re(&format!(
        r"^(?:[0-9]{{1,4}}{{WS}}+)*(?:(?:[0-9]+(?:\.[0-9]+)*|[A-Z])\.?{{WS}}+)?({word})(?:{{WS}}+[0-9]{{1,4}})*$"
    ))
});
static BACK_MATTER_TITLE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i-u)^(?:References|Bibliography|Literature Cited|Appendix|Appendices)\b")
        .expect("regex")
});
static TOC_LINE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^{WS}*\\@writefile\{toc\}\{\\contentsline{WS}*\{(?:part|chapter|section)\}")
});
static PAGE_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"^(?:[0-9]{1,4}|[IVXLCDMivxlcdm]{1,8})$").expect("regex"));
static NUMBERLINE: LazyLock<Regex> = LazyLock::new(|| re(r"\\numberline{WS}*\{([^}]*)\}"));
static MACRO: LazyLock<Regex> = LazyLock::new(|| re(r"\\[a-zA-Z@]+\*?{WS}*"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"{WS}+"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| crate::fancy::new(r"^[0-9]+$").expect("regex"));
static ONE_CAPITAL: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"^[A-Z]$").expect("regex"));

/// Finds where the main text ends: the first References, Bibliography or appendix heading,
/// from the PDF text or the `.aux` table of contents. When the heading opens its page, the
/// main text ends on the page before; otherwise on the heading's page. `None` when there
/// is no such heading.
#[must_use]
pub fn infer_main_text_end(pages: &[PdfPage], aux: &str) -> Option<MainTextEnd> {
    let running = running_lines(pages);
    let mut candidates: Vec<MainTextEnd> = from_pdf_text(pages, &running);
    candidates.extend(from_toc(aux, pages, &running));
    candidates.retain(|c| c.page >= 1);
    candidates.sort_by_key(|c| c.page);
    candidates.into_iter().next()
}

/// Lines of a page without running heads and page or line numbers.
fn content_lines<'a>(page: Option<&'a PdfPage>, running: &HashSet<String>) -> Vec<&'a str> {
    let Some(page) = page else {
        return Vec::new();
    };
    page.text
        .split('\n')
        .map(|l| l.trim_matches(is_js_space))
        .filter(|l| {
            !l.is_empty() && !running.contains(*l) && !PAGE_NUMBER.is_match(l).unwrap_or(false)
        })
        .collect()
}

/// Lines at the top of at least half of the pages (from three on): running heads.
fn running_lines(pages: &[PdfPage]) -> HashSet<String> {
    let with_text: Vec<&PdfPage> = pages
        .iter()
        .filter(|p| !p.text.trim_matches(is_js_space).is_empty())
        .collect();
    if with_text.len() < 3 {
        return HashSet::new();
    }
    let none = HashSet::new();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for p in &with_text {
        let top: HashSet<&str> = content_lines(Some(p), &none).into_iter().take(2).collect();
        for l in top {
            *counts.entry(l).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, n)| n * 2 >= with_text.len())
        .map(|(l, _)| l.to_string())
        .collect()
}

fn from_pdf_text(pages: &[PdfPage], running: &HashSet<String>) -> Vec<MainTextEnd> {
    for p in pages {
        if p.number < 2 {
            continue;
        }
        let lines = content_lines(Some(p), running);
        let Some((at, caps)) = lines
            .iter()
            .enumerate()
            .find_map(|(i, l)| BACK_MATTER_LINE.captures(l).ok().flatten().map(|c| (i, c)))
        else {
            continue;
        };
        let heading = caps.get(1).map_or("", |m| m.as_str()).to_string();
        let number = i64::from(p.number);
        return vec![MainTextEnd {
            page: if at == 0 { number - 1 } else { number },
            heading,
            heading_page: number,
        }];
    }
    Vec::new()
}

/// Sections and chapters in the `.aux` table of contents that start the back matter:
/// References or Bibliography, or the first appendix (numbered with a capital letter).
fn from_toc(aux: &str, pages: &[PdfPage], running: &HashSet<String>) -> Vec<MainTextEnd> {
    for line in aux.split('\n') {
        let Ok(Some(m)) = TOC_LINE.find(line) else {
            continue;
        };
        let b = line.as_bytes();
        let mut i = m.end();
        while b.get(i) == Some(&b' ') {
            i += 1;
        }
        let Some((title, title_end)) = read_group(line, i) else {
            continue;
        };
        i = title_end;
        while b.get(i) == Some(&b' ') {
            i += 1;
        }
        let Some((page, _)) = read_group(line, i) else {
            continue;
        };
        let page = page.trim_matches(is_js_space);
        if !DIGITS.is_match(page).unwrap_or(false) {
            continue;
        }
        let number = NUMBERLINE
            .captures(title)
            .ok()
            .flatten()
            .and_then(|c| c.get(1))
            .map_or("", |g| g.as_str().trim_matches(is_js_space));
        let heading = plain_title(title);
        if !BACK_MATTER_TITLE.is_match(&heading) && !ONE_CAPITAL.is_match(number).unwrap_or(false) {
            continue;
        }
        let Ok(heading_page) = page.parse::<i64>() else {
            continue;
        };
        let at = usize::try_from(heading_page - 1)
            .ok()
            .and_then(|k| pages.get(k));
        let first = content_lines(at, running).first().copied();
        // Without the PDF text there is no telling whether the heading opens the page:
        // assume it does, so an unclear case is never an error.
        let opens = first.is_none_or(|f| f.to_lowercase().contains(&heading.to_lowercase()));
        return vec![MainTextEnd {
            page: if opens {
                heading_page - 1
            } else {
                heading_page
            },
            heading,
            heading_page,
        }];
    }
    Vec::new()
}

/// A toc title as printed, without `\numberline{…}`, macros or braces.
fn plain_title(tex: &str) -> String {
    let s = NUMBERLINE.replace_all(tex, "");
    let s = MACRO.replace_all(&s, "");
    let s = s.replace(['{', '}'], "");
    let s = SPACES.replace_all(&s, " ");
    s.trim_matches(is_js_space).to_string()
}
