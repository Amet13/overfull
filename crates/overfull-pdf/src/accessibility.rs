//! The accessibility check, ported from `pdf/accessibility.ts`: PDF facts and an optional
//! veraPDF result in, a `CheckResult` out.
//!
//! The source scan (`figureAltSourceProblems`, which needs the LaTeX command finder) has no
//! Rust counterpart yet, so its problems come in precomputed through
//! `AccessibilityOptions::source_figure_problems`; when that list is not empty it replaces
//! the per-page figure count, as in the TypeScript.

use crate::js::{collapse_space, lossy, trim};
use crate::rules::vera_pdf_clause_info;
use crate::types::{JsNumber, PdfFacts, VeraPdfResult};
use overfull_model::{CheckId, CheckResult, CheckStatus, Location, Problem, Severity, status_of};
use serde_json::{Map, Value, json};

/// How strict the venue profile is about accessibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CheckLevel {
    #[default]
    Required,
    Recommended,
    Off,
}

/// What the caller knows about veraPDF: not asked (`undefined` in the TypeScript), asked but
/// not available (`null`), or a parsed result.
#[derive(Debug, Clone, Default)]
pub enum VeraPdfInput {
    #[default]
    Unset,
    NotAvailable,
    Result(VeraPdfResult),
}

#[derive(Debug, Clone, Default)]
pub struct VeraPdfNotRun {
    pub could_run: bool,
    pub message: Option<String>,
    pub fix: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AccessibilityOptions {
    pub verapdf: VeraPdfInput,
    pub level: CheckLevel,
    /// `figure-missing-alt` problems found in the LaTeX sources, already at the severity of
    /// `level`. Empty when the sources were not scanned or hold no such figure.
    pub source_figure_problems: Vec<Problem>,
    /// The build failed: veraPDF findings are demoted to info.
    pub build_failed: bool,
    pub vera_pdf_not_run: VeraPdfNotRun,
}

const DOCUMENT_METADATA_LINE: &str =
    "\\DocumentMetadata{lang=en, pdfstandard=ua-2, pdfversion=2.0, tagging=on}";

/// The fix text of `figure-missing-alt`, shared with the source scan.
pub const FIGURE_ALT_FIX: &str = "Describe what the figure shows: `\\includegraphics[alt={...}]{file}`, or `\\begin{tikzpicture}[alt={...}]` for TikZ; use `artifact` instead of `alt` for purely decorative images";

/// A number as JavaScript prints it in a template string.
fn js_num(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else if n == 0.0 {
        "0".into()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

fn plural_n(n: f64, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        js_num(n),
        if (n - 1.0).abs() < f64::EPSILON {
            one
        } else {
            many
        }
    )
}

#[allow(clippy::cast_precision_loss)]
fn plural(n: usize, one: &str) -> String {
    plural_n(n as f64, one, &format!("{one}s"))
}

/// Rule id for a veraPDF clause: `8.2.5.26` becomes `verapdf-8-2-5-26`.
#[must_use]
pub fn vera_pdf_rule_id(clause: &str) -> String {
    let mut slug = String::new();
    let mut gap = false;
    for c in clause.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !slug.is_empty() {
                slug.push('-');
            }
            gap = false;
            slug.push(c);
        } else {
            gap = true;
        }
    }
    if slug.is_empty() {
        "verapdf".into()
    } else {
        format!("verapdf-{slug}")
    }
}

const EXT: [&str; 11] = [
    "pdf", "png", "jpg", "jpeg", "eps", "svg", "gif", "tif", "tiff", "webp", "bmp",
];

/// True when alt text is absent or just an image file name, which LaTeX's tagging code
/// inserts as a placeholder when `alt=` is not given.
#[must_use]
pub fn is_missing_alt(alt: Option<&str>) -> bool {
    let Some(alt) = alt.map(trim).filter(|a| !a.is_empty()) else {
        return true;
    };
    let Some(dot) = alt.rfind('.') else {
        return false;
    };
    let (stem, ext) = (&alt[..dot], &alt[dot + 1..]);
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '\\' | '-'))
        && !ext.is_empty()
        && EXT.iter().any(|e| ext.eq_ignore_ascii_case(e))
}

fn base(rule: &str, severity: Severity, message: String) -> Problem {
    Problem {
        rule: rule.into(),
        check: CheckId::Accessibility,
        severity,
        message,
        location: None,
        detail: None,
        fix: None,
        related: None,
        evidence: None,
        data: None,
    }
}

fn data(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn figure_problems(facts: &PdfFacts, sev: Severity) -> Vec<Problem> {
    let mut by_page: Vec<(u32, usize, usize)> = Vec::new();
    for f in &facts.figures {
        if !is_missing_alt(f.alt.as_deref()) {
            continue;
        }
        let at = if let Some(i) = by_page.iter().position(|e| e.0 == f.page) {
            i
        } else {
            by_page.push((f.page, 0, 0));
            by_page.len() - 1
        };
        by_page[at].1 += 1;
        if f.alt.as_deref().is_some_and(|a| !a.is_empty()) {
            by_page[at].2 += 1;
        }
    }
    by_page
        .into_iter()
        .map(|(page, count, placeholder)| {
            let mut p = base(
                "figure-missing-alt",
                sev,
                format!(
                    "{} without alt text{}",
                    plural(count, "figure"),
                    if placeholder > 0 {
                        " (LaTeX used the file name)"
                    } else {
                        ""
                    }
                ),
            );
            p.location = Some(Location {
                page: Some(page),
                ..Location::default()
            });
            p.fix = Some(format!("On this page: {FIGURE_ALT_FIX}"));
            p.data = Some(data(vec![("count", json!(count))]));
            p
        })
        .collect()
}

fn font_problems(facts: &PdfFacts, sev: Severity) -> Vec<Problem> {
    let mut names: Vec<String> = Vec::new();
    for f in facts.fonts.iter().flatten().filter(|f| !f.embedded) {
        let name = if f.name.is_empty() {
            "(unnamed)"
        } else {
            &f.name
        };
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    let shown = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    let mut p = base(
        "font-not-embedded",
        sev,
        format!(
            "{} not embedded: {shown}{}",
            plural(names.len(), "font"),
            if names.len() > 5 { ", …" } else { "" }
        ),
    );
    p.fix = Some("Embed all fonts: compile with LuaLaTeX and re-export figures (PDF/EPS) with fonts embedded".into());
    p.data = Some(data(vec![("fonts", json!(names))]));
    vec![p]
}

fn pages_text(pages: &[f64]) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let shown = pages
        .iter()
        .take(8)
        .map(|p| js_num(*p))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        " on {} {shown}{}",
        if pages.len() == 1 { "page" } else { "pages" },
        if pages.len() > 8 { ", …" } else { "" }
    )
}

struct Group {
    problem: Problem,
    spec: String,
    clause: String,
    desc: String,
    count: f64,
    tests: Vec<JsNumber>,
    pages: Vec<f64>,
}

fn has_error(v: &VeraPdfResult) -> bool {
    v.error.as_deref().is_some_and(|e| !e.is_empty())
}

/// A veraPDF problem with the count it carries (`data.count`), which grouping reads back.
struct VeraProblem {
    problem: Problem,
    count: f64,
    is_clause: bool,
}

fn vera_pdf_problems(v: &VeraPdfResult, sev: Severity) -> Vec<VeraProblem> {
    let one = |problem: Problem| {
        vec![VeraProblem {
            problem,
            count: 1.0,
            is_clause: false,
        }]
    };
    if has_error(v) {
        let mut p = base(
            "verapdf-error",
            Severity::Warning,
            format!(
                "veraPDF could not validate the PDF: {}",
                v.error.as_deref().unwrap_or_default()
            ),
        );
        p.fix = Some("Run `verapdf --flavour ua2 <file.pdf>` by hand to see the full error".into());
        return one(p);
    }
    let mut groups: Vec<Group> = Vec::new();
    for f in &v.failures {
        let rule = vera_pdf_rule_id(&f.clause);
        if let Some(g) = groups.iter_mut().find(|g| g.problem.rule == rule) {
            g.count += f.failed_checks.get();
            if let Some(t) = f.test_number {
                g.tests.push(t);
            }
            for p in f.pages.iter().flatten() {
                if !g.pages.contains(&p.get()) {
                    g.pages.push(p.get());
                }
            }
            if !f.contexts.is_empty() && g.problem.evidence.as_deref().is_none_or(str::is_empty) {
                g.problem.evidence = Some(f.contexts.join("\n"));
            }
            continue;
        }
        let desc = lossy(crate::js::trim_units(&collapse_space(
            &f.description.encode_utf16().collect::<Vec<_>>(),
        )));
        let info = vera_pdf_clause_info(&f.clause);
        let mut problem = base(&rule, sev, String::new());
        problem.detail = Some(match &info {
            Some(i) => format!("{desc}. {}", i.summary),
            None => desc.clone(),
        });
        problem.fix = Some(match &info {
            Some(i) => format!("{} (`overfull explain {rule}`)", i.fix),
            None => "See `overfull explain verapdf`; the clause names the PDF/UA requirement that failed".into(),
        });
        if !f.contexts.is_empty() {
            problem.evidence = Some(f.contexts.join("\n"));
        }
        let mut pages: Vec<f64> = Vec::new();
        for p in f.pages.iter().flatten() {
            if !pages.contains(&p.get()) {
                pages.push(p.get());
            }
        }
        groups.push(Group {
            problem,
            spec: f.specification.clone(),
            clause: f.clause.clone(),
            desc,
            count: f.failed_checks.get(),
            tests: f.test_number.into_iter().collect(),
            pages,
        });
    }
    if !v.compliant && groups.is_empty() {
        let mut p = base(
            "verapdf",
            Severity::Warning,
            "veraPDF reported the file non-compliant but listed no failed rules".into(),
        );
        p.fix = Some("Run `verapdf --flavour ua2 --format text <file.pdf>` by hand to see why validation failed".into());
        p.data = Some(data(vec![("compliant", json!(false))]));
        return one(p);
    }
    groups
        .into_iter()
        .map(|mut g| {
            g.pages
                .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mut p = g.problem;
            p.message = format!(
                "{} §{}: {} ({}{})",
                g.spec,
                g.clause,
                g.desc,
                plural_n(g.count, "failed check", "failed checks"),
                pages_text(&g.pages)
            );
            let mut pairs = vec![
                ("specification", json!(g.spec)),
                ("clause", json!(g.clause)),
                ("count", json!(JsNumber(g.count))),
                ("tests", json!(g.tests)),
            ];
            if let Some(first) = g.pages.first() {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let page = *first as u32;
                p.location = Some(Location {
                    page: Some(page),
                    ..Location::default()
                });
                pairs.push((
                    "pages",
                    json!(g.pages.iter().map(|x| JsNumber(*x)).collect::<Vec<_>>()),
                ));
            }
            p.data = Some(data(pairs));
            let is_clause = p.rule.starts_with("verapdf-") && p.rule != "verapdf-error";
            VeraProblem {
                problem: p,
                count: g.count,
                is_clause,
            }
        })
        .collect()
}

/// Root-cause grouping: an untagged PDF fails most veraPDF clauses for that one reason, so
/// the clause failures are folded into `pdf-not-tagged`. A failed build demotes them to
/// info instead.
fn group_vera_pdf(
    problems: &mut [Problem],
    vera: Vec<VeraProblem>,
    build_failed: bool,
) -> Vec<Problem> {
    let clauses: Vec<&VeraProblem> = vera.iter().filter(|p| p.is_clause).collect();
    let untagged = problems.iter_mut().find(|p| p.rule == "pdf-not-tagged");
    if let (Some(untagged), false) = (untagged, clauses.is_empty()) {
        let failed_checks: f64 = clauses.iter().map(|p| p.count).sum();
        untagged.related =
            Some(untagged.related.unwrap_or(0) + u32::try_from(clauses.len()).unwrap_or(u32::MAX));
        untagged.message = format!(
            "{}; this also causes {} ({})",
            untagged.message,
            plural(clauses.len(), "veraPDF failure"),
            plural_n(failed_checks, "failed check", "failed checks")
        );
        untagged.evidence = Some(
            clauses
                .iter()
                .map(|p| p.problem.message.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let list: Vec<Value> = clauses
            .iter()
            .map(|p| {
                let mut m = Map::new();
                m.insert("rule".into(), json!(p.problem.rule));
                for (k, v) in p.problem.data.iter().flatten() {
                    m.insert(k.clone(), v.clone());
                }
                Value::Object(m)
            })
            .collect();
        untagged
            .data
            .get_or_insert_with(Map::new)
            .insert("verapdf".into(), Value::Array(list));
        return vera
            .into_iter()
            .filter(|p| !p.is_clause)
            .map(|p| p.problem)
            .collect();
    }
    vera.into_iter()
        .map(|mut p| {
            if build_failed && p.is_clause {
                p.problem.severity = Severity::Info;
                p.problem.message = format!(
                    "{} — fix build errors first; a broken build produces these",
                    p.problem.message
                );
                p.problem.fix = Some(
                    format!(
                        "Fix build errors first; a broken build produces these. {}",
                        p.problem.fix.as_deref().unwrap_or("")
                    )
                    .trim()
                    .to_string(),
                );
            }
            p.problem
        })
        .collect()
}

/// Accessibility check from PDF facts (and veraPDF, when available). `Required` gives
/// errors, `Recommended` warnings, `Off` skips the check.
#[must_use]
pub fn accessibility_check(facts: &PdfFacts, opts: &AccessibilityOptions) -> CheckResult {
    if opts.level == CheckLevel::Off {
        return CheckResult {
            check: CheckId::Accessibility,
            status: CheckStatus::Skipped,
            problems: Vec::new(),
            summary: None,
            skipped_reason: Some("Accessibility is off for this venue profile".into()),
            stats: None,
            omitted: None,
        };
    }
    let required = opts.level == CheckLevel::Required;
    let sev = if required {
        Severity::Error
    } else {
        Severity::Warning
    };
    let mut problems: Vec<Problem> = Vec::new();
    if !facts.tagged {
        let mut p = base(
            "pdf-not-tagged",
            sev,
            "PDF is not tagged (no structure for screen readers)".into(),
        );
        p.fix = Some(format!(
            "Add `{DOCUMENT_METADATA_LINE}` as the first line of main.tex and build with LuaLaTeX"
        ));
        problems.push(p);
    }
    if facts.language.as_deref().is_none_or(str::is_empty) {
        let mut p = base(
            "pdf-missing-language",
            sev,
            "Document language is not set".into(),
        );
        p.fix = Some("Set `lang=en-US` (or your language) in `\\DocumentMetadata{...}`".into());
        problems.push(p);
    }
    match facts.title.as_deref().filter(|t| !t.is_empty()) {
        None => {
            let mut p = base(
                "pdf-missing-title",
                sev,
                "PDF has no title in its metadata".into(),
            );
            p.fix = Some("Set `\\hypersetup{pdftitle={...}, pdfdisplaydoctitle=true}`".into());
            problems.push(p);
        }
        Some(title) if facts.display_doc_title == Some(false) => {
            let mut p = base(
                "pdf-missing-title",
                sev,
                "Viewers will show the file name instead of the title (DisplayDocTitle is off)"
                    .into(),
            );
            p.fix = Some("Set `\\hypersetup{pdfdisplaydoctitle=true}`".into());
            p.data = Some(data(vec![("title", json!(title))]));
            problems.push(p);
        }
        Some(_) => {}
    }
    if opts.source_figure_problems.is_empty() {
        problems.extend(figure_problems(facts, sev));
    } else {
        problems.extend(opts.source_figure_problems.iter().cloned());
    }
    problems.extend(font_problems(facts, sev));
    if facts.pdfua.is_none() {
        let mut p = base(
            "pdfua-not-claimed",
            Severity::Info,
            "PDF does not claim PDF/UA conformance".into(),
        );
        p.fix = Some("Add `pdfstandard=ua-2` to `\\DocumentMetadata{...}`".into());
        problems.push(p);
    }
    match &opts.verapdf {
        VeraPdfInput::NotAvailable => {
            let nr = &opts.vera_pdf_not_run;
            let mut p = base(
                "verapdf-not-run",
                if required && nr.could_run {
                    Severity::Warning
                } else {
                    Severity::Info
                },
                nr.message
                    .clone()
                    .unwrap_or_else(|| "veraPDF not found, full PDF/UA validation skipped".into()),
            );
            p.fix = Some(nr.fix.clone().unwrap_or_else(|| "Install veraPDF (https://verapdf.org) and put `verapdf` on PATH, or run `overfull check --engine docker` (uses the Overfull image), or run the check inside the Overfull Docker image".into()));
            problems.push(p);
        }
        VeraPdfInput::Result(v) => {
            let grouped =
                group_vera_pdf(&mut problems, vera_pdf_problems(v, sev), opts.build_failed);
            problems.extend(grouped);
        }
        VeraPdfInput::Unset => {}
    }
    let counted = problems
        .iter()
        .filter(|p| p.severity != Severity::Info)
        .count();
    let with_alt = facts
        .figures
        .iter()
        .filter(|f| !is_missing_alt(f.alt.as_deref()))
        .count();
    let mut stats = Map::new();
    stats.insert("figures".into(), json!(facts.figures.len()));
    stats.insert("figuresWithAlt".into(), json!(with_alt));
    let result = match &opts.verapdf {
        VeraPdfInput::Result(v) if !has_error(v) => Some(v),
        _ => None,
    };
    if let Some(v) = result {
        stats.insert("verapdfFailedRules".into(), json!(v.failures.len()));
    }
    let summary = if counted == 0 {
        if result.is_some_and(|v| v.compliant) {
            "Tagged, PDF/UA valid (veraPDF)".to_string()
        } else {
            "Tagged, language and title set".to_string()
        }
    } else {
        plural(counted, "accessibility problem")
    };
    CheckResult {
        check: CheckId::Accessibility,
        status: status_of(&problems),
        problems,
        summary: Some(summary),
        skipped_reason: None,
        stats: Some(stats),
        omitted: None,
    }
}
