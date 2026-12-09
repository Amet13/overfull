//! The page limit and the paper size, ported from `pages.ts`: pages counted up to the end
//! label (or the inferred back matter), floats past the end of the main text, and pages of
//! the wrong size.

use crate::aux_labels::{AuxLabel, parse_aux_labels};
use crate::context::VenueContext;
use crate::jsnum;
use crate::main_end::infer_main_text_end;
use crate::types::{Paper, VenueProfile};
use overfull_model::{CheckId, Location, Problem, Severity};
use overfull_pdf::PdfFacts;
use regex::Regex;
use serde_json::{Map, Number, Value, json};
use std::sync::LazyLock;

const TOLERANCE_MM: f64 = 3.0;

fn pages(n: i64) -> String {
    format!("{n} page{}", if n == 1 { "" } else { "s" })
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn page_number(s: &str) -> Option<i64> {
    if is_digits(s) {
        Some(s.parse::<i64>().unwrap_or(i64::MAX))
    } else {
        None
    }
}

fn page_u32(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn limit_of(profile: &VenueProfile) -> Option<(&Number, Option<&str>)> {
    let limit = profile.page_limit.as_ref()?;
    let end = limit.end_label.as_deref().filter(|l| !l.is_empty());
    Some((limit.max.as_ref()?, end))
}

fn end_label_page(end_label: Option<&str>, ctx: &VenueContext) -> (Option<AuxLabel>, Option<i64>) {
    let (Some(end_label), Some(aux)) = (end_label, ctx.aux.filter(|a| !a.is_empty())) else {
        return (None, None);
    };
    let Some((_, entry)) = parse_aux_labels(aux)
        .into_iter()
        .find(|(name, _)| name == end_label)
    else {
        return (None, None);
    };
    let page = page_number(&entry.page);
    (Some(entry), page)
}

fn main_text_pages(end_label: Option<&str>, ctx: &VenueContext) -> Option<i64> {
    end_label?;
    let (_, page) = end_label_page(end_label, ctx);
    if page.is_some() {
        return page;
    }
    ctx.facts
        .and_then(|f| infer_main_text_end(&f.pages, ctx.aux.unwrap_or("")))
        .map(|e| e.page)
}

/// The page-limit line used in the venue summary: "main text 7 pages, limit 8 (12 in
/// total)", or "12 pages, limit 8" when all pages count.
#[must_use]
pub fn page_limit_text(profile: &VenueProfile, ctx: &VenueContext) -> Option<String> {
    let (max, end_label) = limit_of(profile)?;
    let max = jsnum::text(max.as_f64()?);
    let total = ctx.facts.map(|f| i64::from(f.page_count));
    if let Some(main) = main_text_pages(end_label, ctx) {
        return Some(format!(
            "main text {}, limit {max}{}",
            pages(main),
            total.map_or_else(String::new, |t| format!(" ({t} in total)"))
        ));
    }
    total.map(|t| format!("{}, limit {max}", pages(t)))
}

fn problem(
    rule: &str,
    severity: Severity,
    message: String,
    location: Option<Location>,
    fix: String,
    data: Option<Map<String, Value>>,
) -> Problem {
    Problem {
        rule: rule.into(),
        check: CheckId::Venue,
        severity,
        message,
        location,
        detail: None,
        fix: Some(fix),
        related: None,
        evidence: None,
        data,
    }
}

fn at_page(page: i64) -> Option<Location> {
    Some(Location {
        page: Some(page_u32(page)),
        ..Location::default()
    })
}

fn map(pairs: Vec<(&str, Value)>) -> Option<Map<String, Value>> {
    Some(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// `page-limit-exceeded` for a main text that ends on `page`.
fn main_text_exceeded(
    page: i64,
    max: &Number,
    ctx: &VenueContext,
    detail: String,
    before: &str,
) -> Problem {
    let max_f = max.as_f64().unwrap_or(f64::NAN);
    let over = page as f64 - max_f;
    let total = ctx.facts.map_or_else(String::new, |f| {
        format!(" ({} pages in total)", f.page_count)
    });
    let mut p = problem(
        "page-limit-exceeded",
        Severity::Error,
        format!(
            "The main text is {}; the limit is {}{total}",
            pages(page),
            jsnum::text(max_f)
        ),
        at_page(page),
        format!(
            "Cut {} before {before}, or move material to the appendix",
            if (over - 1.0).abs() == 0.0 {
                "about a page".to_string()
            } else {
                format!("about {} pages", jsnum::text(over))
            }
        ),
        map(vec![
            ("pages", json!(page)),
            ("max", Value::Number(max.clone())),
        ]),
    );
    p.detail = Some(detail);
    p
}

fn without_end_label(
    end_label: &str,
    max: &Number,
    ctx: &VenueContext,
    facts: &PdfFacts,
    entry: Option<&AuxLabel>,
) -> Vec<Problem> {
    let max_f = max.as_f64().unwrap_or(f64::NAN);
    let total = i64::from(facts.page_count);
    let why = entry.map_or_else(
        || format!("\\label{{{end_label}}} not found in the .aux"),
        |e| {
            format!(
                "\\label{{{end_label}}} is on page \"{}\", which is not a page number",
                e.page
            )
        },
    );
    let missing = |message: String| {
        problem(
            "page-limit-label-missing",
            Severity::Warning,
            message,
            None,
            format!(
                "Put `\\label{{{end_label}}}` right after the last line of the main text (before references/appendix) and rebuild"
            ),
            map(vec![("endLabel", json!(end_label))]),
        )
    };
    if let Some(end) = infer_main_text_end(&facts.pages, ctx.aux.unwrap_or("")) {
        let wh = format!("“{}” on page {}", end.heading, end.heading_page);
        let mut out = vec![missing(format!(
            "{why}; counted {} of main text, up to {wh}",
            pages(end.page)
        ))];
        if end.page as f64 > max_f {
            out.push(main_text_exceeded(
                end.page,
                max,
                ctx,
                format!(
                    "No `\\label{{{end_label}}}` in the .aux, so the main text was taken to end before {wh}. Partial pages count as full pages."
                ),
                &wh,
            ));
        }
        return out;
    }
    if total as f64 > max_f {
        return vec![missing(format!(
            "{why}, and Overfull could not tell where the main text ends (no References or appendix heading); the paper is {} in total, the limit for the main text is {}",
            pages(total),
            jsnum::text(max_f)
        ))];
    }
    vec![missing(format!("{why}; counted all pages"))]
}

/// Page-limit problems. Counts all pages, or the main text up to the end label.
#[must_use]
pub fn page_limit_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    let Some((max, end_label)) = limit_of(profile) else {
        return Vec::new();
    };
    let max_f = max.as_f64().unwrap_or(f64::NAN);
    if let Some(end_label) = end_label {
        let (entry, page) = end_label_page(Some(end_label), ctx);
        if let Some(page) = page {
            let mut out = Vec::new();
            if page as f64 > max_f {
                out.push(main_text_exceeded(
                    page,
                    max,
                    ctx,
                    format!(
                        "Counted up to `\\label{{{end_label}}}`. Partial pages count as full pages."
                    ),
                    &format!("`\\label{{{end_label}}}`"),
                ));
            }
            out.extend(floats_after_end(ctx.aux.unwrap_or(""), page, end_label));
            return out;
        }
        // Only say pages were counted when there was a PDF to count them in.
        if let Some(facts) = ctx.facts {
            return without_end_label(end_label, max, ctx, facts, entry.as_ref());
        }
    }
    let Some(facts) = ctx.facts else {
        return vec![problem(
            "page-limit-unchecked",
            Severity::Info,
            format!("Page limit ({}) not checked: no PDF", jsnum::text(max_f)),
            None,
            "Build the PDF first: `overfull build` locally, or an earlier step of your CI workflow"
                .into(),
            None,
        )];
    };
    let total = i64::from(facts.page_count);
    if total as f64 <= max_f {
        return Vec::new();
    }
    vec![problem(
        "page-limit-exceeded",
        Severity::Error,
        format!(
            "The paper is {}; the limit is {} (all pages counted)",
            pages(total),
            jsnum::text(max_f)
        ),
        None,
        format!(
            "Cut {} page(s), or set `venue.pageLimit.endLabel` if references/appendix do not count",
            jsnum::text(total as f64 - max_f)
        ),
        map(vec![
            ("pages", json!(total)),
            ("max", Value::Number(max.clone())),
        ]),
    )]
}

static FLOAT_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u)^(?:fig|figure|tab|table):").expect("regex"));
static FIGURE_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u)^(?:fig|figure):").expect("regex"));
static APPENDIX_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u)^(?:app|appendix)(?-u:\b)|^app(?:endix)?[:._-]|[:._-]app(?:endix)?(?:[:._-]|$)",
    )
    .expect("regex")
});
static APPENDIX_REF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z](?:\.|$)").expect("regex"));

/// Figures and tables of the main text that LaTeX floated past the end label. Appendix
/// floats are skipped: labels named `app…`/`appendix…`, numbered like `A.1`, or on or
/// after the page of the first appendix label.
fn floats_after_end(aux: &str, end_page: i64, end_label: &str) -> Vec<Problem> {
    let labels = parse_aux_labels(aux);
    let mut appendix_page = f64::INFINITY;
    for (name, l) in &labels {
        if let Some(page) = page_number(&l.page)
            && !FLOAT_LABEL.is_match(name)
            && APPENDIX_LABEL.is_match(name)
        {
            appendix_page = appendix_page.min(page as f64);
        }
    }
    let mut out = Vec::new();
    for (name, l) in &labels {
        if !FLOAT_LABEL.is_match(name) {
            continue;
        }
        let rest = FLOAT_LABEL.replace(name, "");
        if APPENDIX_LABEL.is_match(&rest) || APPENDIX_REF.is_match(&l.reference) {
            continue;
        }
        let Some(page) = page_number(&l.page) else {
            continue;
        };
        if page <= end_page || page as f64 >= appendix_page {
            continue;
        }
        let kind = if FIGURE_LABEL.is_match(name) {
            "Figure"
        } else {
            "Table"
        };
        out.push(problem(
            "float-after-main-end",
            Severity::Warning,
            format!(
                "{kind} {name} floated to page {page}, after the end of the main text (page {end_page}); it may not count toward the page limit but reviewers will see it outside the main text"
            ),
            at_page(page),
            format!(
                "Place the {} earlier (`[t]` or `[htbp]`, or move it closer to where it is first referenced) so it lands before `\\label{{{end_label}}}`, or move it to the appendix on purpose",
                kind.to_lowercase()
            ),
            map(vec![
                ("label", json!(name)),
                ("page", json!(page)),
                ("endPage", json!(end_page)),
                ("endLabel", json!(end_label)),
            ]),
        ));
    }
    out
}

struct Size {
    w: f64,
    h: f64,
    label: &'static str,
}

const A4: Size = Size {
    w: 210.0,
    h: 297.0,
    label: "A4 (210 × 297 mm)",
};
const LETTER: Size = Size {
    w: 215.9,
    h: 279.4,
    label: "US Letter (8.5 × 11 in)",
};

/// Paper-size mismatch (warning), checked on every page; reports the first offender.
#[must_use]
pub fn paper_size_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    let (Some(want), Some(facts)) = (profile.paper, ctx.facts) else {
        return Vec::new();
    };
    let (target, other, want_name) = match want {
        Paper::Any => return Vec::new(),
        Paper::A4 => (&A4, &LETTER, "a4"),
        Paper::Letter => (&LETTER, &A4, "letter"),
    };
    let off: Vec<_> = facts
        .pages
        .iter()
        .filter(|p| {
            (p.width_mm - target.w).abs() > TOLERANCE_MM
                || (p.height_mm - target.h).abs() > TOLERANCE_MM
        })
        .collect();
    let Some(first) = off.first() else {
        return Vec::new();
    };
    let is_other = (first.width_mm - other.w).abs() <= TOLERANCE_MM
        && (first.height_mm - other.h).abs() <= TOLERANCE_MM;
    let size = if is_other {
        other.label.to_string()
    } else {
        format!(
            "{} × {} mm",
            jsnum::text(first.width_mm),
            jsnum::text(first.height_mm)
        )
    };
    let differ = if off.len() > 1 {
        format!(" ({} pages differ)", off.len())
    } else {
        String::new()
    };
    vec![problem(
        "paper-size-mismatch",
        Severity::Warning,
        format!(
            "Page {} is {size}, venue expects {}{differ}",
            first.number, target.label
        ),
        Some(Location {
            page: Some(first.number),
            ..Location::default()
        }),
        if want == Paper::A4 {
            "Use `\\documentclass[a4paper]{...}` or `\\usepackage[a4paper]{geometry}`".into()
        } else {
            "Use `\\documentclass[letterpaper]{...}` or `\\usepackage[letterpaper]{geometry}`"
                .into()
        },
        map(vec![
            ("expected", json!(want_name)),
            ("widthMm", jsnum::value(first.width_mm)),
            ("heightMm", jsnum::value(first.height_mm)),
            ("pages", json!(off.len())),
        ]),
    )]
}
