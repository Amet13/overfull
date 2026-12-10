//! Turns a parsed log into the `build` and `output` checks: groups error cascades under
//! their root cause and folds warnings that share one cause (a stale bibliography, a
//! pending LaTeX rerun) into a single actionable problem (ported from `log/analyze.ts`).

use crate::explain::{ExplainContext, explain_error};
use crate::parse::parse_log;
use crate::paths::{basename, extension};
use crate::text::{f64_value, re, to_fixed_1, trim, truncate_units};
use crate::types::{LogError, LogWarning, LogWarningKind, ParsedLog};
use overfull_model::{CheckId, CheckResult, CheckStatus, Location, Problem, Severity, status_of};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Debug, Clone, Default)]
pub struct AnalyzeLogOptions {
    /// Absolute project directory; log paths below it become project-relative.
    pub root: Option<String>,
    /// Overfull boxes up to this many points are ignored. Default 10.
    pub overfull_threshold_pt: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogAnalysis {
    pub build: CheckResult,
    pub output: CheckResult,
    pub parsed: ParsedLog,
}

/// Follow-on errors within this many source lines of a root error are folded into it.
const CASCADE_LINES: u32 = 3;
const MAX_EVIDENCE_LINES: usize = 40;
const DEFAULT_OVERFULL_PT: f64 = 10.0;

fn code(text: &str) -> String {
    format!("`{text}`")
}

/// `1 page`, `2 pages`; pass `many` for words whose plural is not word + s.
fn plural(n: usize, one: &str, many: Option<&str>) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!(
            "{n} {}",
            many.map_or_else(|| format!("{one}s"), str::to_string)
        )
    }
}

fn location(file: Option<&str>, line: Option<u32>, page: Option<u32>) -> Option<Location> {
    let file = file.filter(|f| !f.is_empty()).map(str::to_string);
    if file.is_none() && line.is_none() && page.is_none() {
        return None;
    }
    Some(Location {
        file,
        line,
        page,
        ..Location::default()
    })
}

fn evidence(lines: &[&str]) -> String {
    let joined = lines.join("\n");
    let all: Vec<&str> = joined.split('\n').collect();
    if all.len() <= MAX_EVIDENCE_LINES {
        return all.join("\n");
    }
    let mut kept: Vec<String> = all[..MAX_EVIDENCE_LINES]
        .iter()
        .map(|l| (*l).to_string())
        .collect();
    kept.push(format!("… ({} more lines)", all.len() - MAX_EVIDENCE_LINES));
    kept.join("\n")
}

fn problem(rule: &str, check: CheckId, severity: Severity, message: String) -> Problem {
    Problem {
        rule: rule.to_string(),
        check,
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

fn object(value: Value) -> Option<Map<String, Value>> {
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Errors → build (and output) problems

static TERMINATION: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:Emergency stop|==> Fatal error occurred|[{WS}]*==> Fatal error occurred)")
});
static PARAGRAPH_END: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:\.\.\.)?\\(?:par|end|include|clearpage|newpage|cleardoublepage|(?:sub)*section|chapter|part)\b",
    )
});
static AT_END_DOCUMENT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^[{WS}]*(?:\.\.\.)?\\end[{WS}]*\{document\}"));
static INTERNAL_RUNAWAY: LazyLock<Regex> = LazyLock::new(|| re(r"\\__[A-Za-z]"));

/// Errors that only report that the run stopped; they belong to the error before them.
fn is_termination_notice(error: &LogError) -> bool {
    TERMINATION.is_match(trim(&error.message))
}

fn source_before(error: &LogError) -> &str {
    error.source.as_ref().map_or("", |s| s.before.as_str())
}

/// TeX stopped at a paragraph end: an empty source line, `\par`, or a closing `\end{…}`.
fn paragraph_end(error: &LogError) -> bool {
    let before = trim(source_before(error));
    before.is_empty() || PARAGRAPH_END.is_match(before)
}

fn at_end_document(error: &LogError) -> bool {
    AT_END_DOCUMENT.is_match(source_before(error))
}

struct Group {
    root: LogError,
    problem: Problem,
    followers: Vec<LogError>,
}

/// Errors that are typically side effects of an earlier error rather than causes of their own.
const CONSEQUENCE_RULES: [&str; 9] = [
    "missing-dollar",
    "missing-brace",
    "extra-brace",
    "runaway-argument",
    "environment-mismatch",
    "misplaced-alignment-tab",
    "double-script",
    "illegal-parameter-number",
    "tex-error",
];

/// A follow-on error is folded into the preceding root when it sits in the same file within
/// `CASCADE_LINES` lines after it and is the same kind of error or a typical side effect.
fn is_follower(error: &LogError, rule: &str, check: CheckId, group: Option<&Group>) -> bool {
    let Some(group) = group else {
        return false;
    };
    if is_termination_notice(error) {
        return true;
    }
    let (root, grouped) = (&group.root, &group.problem);
    // A runaway inside LaTeX's own math grabbing (`\__math_grab_dollar_delim:w`) is the math
    // mode that a missing `$` opened running on, not a forgotten `}` of its own.
    if rule == "runaway-argument"
        && grouped.rule == "missing-dollar"
        && INTERNAL_RUNAWAY.is_match(&error.message)
    {
        return true;
    }
    // An unknown command does not change modes: a later `Missing $` has its own cause.
    if grouped.rule == "undefined-control-sequence" && rule == "missing-dollar" {
        return at_end_document(error);
    }
    if at_end_document(error) && check == grouped.check {
        return true;
    }
    // The `$` TeX inserted opened math mode; it runs to the end of the paragraph, where TeX
    // inserts the closing `$` with a second "Missing $" at the blank line (or \par), often in
    // the parent file after an \input file closed. Same cause, not a new error.
    if rule == "missing-dollar"
        && grouped.rule == "missing-dollar"
        && paragraph_end(error)
        && error.log_line > root.log_line
    {
        return true;
    }
    let (Some(line), Some(root_line)) = (error.line, root.line) else {
        return false;
    };
    if error.file != root.file {
        return false;
    }
    if line == root_line {
        return true;
    }
    if check != grouped.check {
        return false;
    }
    if line < root_line || line - root_line > CASCADE_LINES {
        return false;
    }
    let side_effect = CONSEQUENCE_RULES.contains(&rule)
        || (rule == "undefined-control-sequence" && grouped.rule != rule);
    rule == grouped.rule || side_effect
}

/// Root problems in source order: files in the order the log opened them, then line.
/// Problems without a file keep their place after the located ones (stable sort).
fn by_source_position(groups: Vec<Group>, files: &[String]) -> Vec<Group> {
    let key = |g: &Group| -> (usize, u64) {
        let loc = g.problem.location.as_ref();
        let file = match loc.and_then(|l| l.file.as_ref()) {
            Some(f) => files.iter().rposition(|x| x == f).unwrap_or(files.len()),
            None => files.len() + 1,
        };
        (file, loc.and_then(|l| l.line).map_or(u64::MAX, u64::from))
    };
    let mut keyed: Vec<((usize, u64), Group)> = groups.into_iter().map(|g| (key(&g), g)).collect();
    keyed.sort_by_key(|(k, _)| *k);
    keyed.into_iter().map(|(_, g)| g).collect()
}

fn error_problems(parsed: &ParsedLog, ctx: &ExplainContext) -> Vec<Problem> {
    let mut groups: Vec<Group> = Vec::new();
    for error in &parsed.errors {
        let explanation = explain_error(error, ctx);
        if is_follower(error, &explanation.rule, explanation.check, groups.last()) {
            if let Some(last) = groups.last_mut() {
                last.followers.push(error.clone());
            }
            continue;
        }
        let mut data = explanation.data.unwrap_or_default();
        data.insert("tex".into(), json!(error.message));
        let mut p = problem(
            &explanation.rule,
            explanation.check,
            Severity::Error,
            explanation.message,
        );
        p.location = location(error.file.as_deref(), error.line, None);
        p.detail = explanation.detail;
        p.fix = explanation.fix;
        p.data = Some(data);
        groups.push(Group {
            root: error.clone(),
            problem: p,
            followers: Vec::new(),
        });
    }
    by_source_position(groups, &parsed.files)
        .into_iter()
        .map(
            |Group {
                 root,
                 mut problem,
                 followers,
             }| {
                if !followers.is_empty() {
                    problem.related = u32::try_from(followers.len()).ok();
                }
                // Fatal file errors print their source line only in the follow-up "Emergency stop".
                let lined = followers
                    .iter()
                    .find(|f| f.line.is_some() && f.file == root.file);
                // (\usepackage reads ahead one line, so a missing package would point past its line.)
                if root.line.is_none()
                    && problem.rule != "missing-package"
                    && let (Some(lined_line), Some(loc)) =
                        (lined.and_then(|l| l.line), problem.location.as_mut())
                {
                    loc.line = Some(lined_line);
                }
                let mut raws: Vec<&str> = vec![root.raw.as_str()];
                raws.extend(followers.iter().map(|f| f.raw.as_str()));
                problem.evidence = Some(evidence(&raws));
                problem
            },
        )
        .collect()
}

fn fatal_without_error(parsed: &ParsedLog, problems: &[Problem]) -> Vec<Problem> {
    if problems.iter().any(|p| p.check == CheckId::Build) || !(parsed.fatal || parsed.no_pages) {
        return Vec::new();
    }
    let mut p = problem(
        "tex-error",
        CheckId::Build,
        Severity::Error,
        if parsed.no_pages {
            "The build produced no pages"
        } else {
            "The build stopped before finishing"
        }
        .to_string(),
    );
    p.detail = Some(
        if parsed.no_pages {
            "TeX finished without typesetting anything, so there is no PDF."
        } else {
            "TeX aborted the run; the PDF is missing or incomplete."
        }
        .to_string(),
    );
    p.fix = Some("Check that the document has content between `\\begin{document}` and `\\end{document}`, then read the end of the log.".to_string());
    vec![p]
}

// ---------------------------------------------------------------------------
// Warnings → output problems

struct WarningsByKind<'a>(&'a [LogWarning]);

impl<'a> WarningsByKind<'a> {
    fn get(&self, kind: LogWarningKind) -> Vec<&'a LogWarning> {
        self.0.iter().filter(|w| w.kind == kind).collect()
    }
}

fn data_str<'a>(w: &'a LogWarning, key: &str) -> &'a str {
    w.data.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Groups warnings by a data key, keeping first-seen order.
fn group_by<'a>(warnings: &[&'a LogWarning], key: &str) -> Vec<(String, Vec<&'a LogWarning>)> {
    let mut groups: Vec<(String, Vec<&LogWarning>)> = Vec::new();
    for &w in warnings {
        let value = data_str(w, key);
        match groups.iter_mut().find(|(k, _)| k == value) {
            Some((_, list)) => list.push(w),
            None => groups.push((value.to_string(), vec![w])),
        }
    }
    groups
}

fn occurrences(list: &[&LogWarning]) -> Value {
    Value::Array(
        list.iter()
            .map(|w| {
                let mut o = Map::new();
                if let Some(f) = &w.file {
                    o.insert("file".into(), json!(f));
                }
                if let Some(l) = w.line {
                    o.insert("line".into(), json!(l));
                }
                if let Some(p) = w.page {
                    o.insert("page".into(), json!(p));
                }
                Value::Object(o)
            })
            .collect(),
    )
}

fn raws<'a>(list: &[&'a LogWarning]) -> Vec<&'a str> {
    list.iter().map(|w| w.raw.as_str()).collect()
}

fn undefined_citations(list: &[&LogWarning], not_in_bib: &HashSet<String>) -> Vec<Problem> {
    group_by(list, "key")
        .into_iter()
        .map(|(key, items)| {
            let first = items[0];
            let missing = not_in_bib.contains(&key);
            let mut p = problem(
                "undefined-citation",
                CheckId::Output,
                Severity::Error,
                format!(
                    "Citation {} is undefined{}",
                    code(&key),
                    if items.len() > 1 {
                        format!(" (cited {} times)", items.len())
                    } else {
                        String::new()
                    }
                ),
            );
            p.location = location(first.file.as_deref(), first.line, first.page);
            p.detail = Some(if missing {
                format!("The key {} is not in any loaded .bib file, so the PDF shows it in bold or as [?].", code(&key))
            } else {
                format!("No bibliography entry has the key {}, so the PDF shows it in bold or as [?].", code(&key))
            });
            p.fix = Some(format!("Check the spelling of {} against the .bib file, or add the entry (`overfull cite <doi>` can fetch it), then rebuild; or remove the `\\cite` if the source is not known.", code(&key)));
            p.evidence = Some(evidence(&raws(&items)));
            p.data = object(json!({ "key": key, "count": items.len(), "occurrences": occurrences(&items) }));
            p
        })
        .collect()
}

fn undefined_references(list: &[&LogWarning]) -> Vec<Problem> {
    group_by(list, "label")
        .into_iter()
        .map(|(label, items)| {
            let first = items[0];
            let mut p = problem(
                "undefined-reference",
                CheckId::Output,
                Severity::Error,
                format!(
                    "Reference to {} is undefined{}",
                    code(&label),
                    if items.len() > 1 {
                        format!(" (used {} times)", items.len())
                    } else {
                        String::new()
                    }
                ),
            );
            p.location = location(first.file.as_deref(), first.line, first.page);
            p.detail = Some(format!(
                "There is no {}, so the PDF shows ?? where it is referenced.",
                code(&format!("\\label{{{label}}}"))
            ));
            p.fix = Some(format!(
                "Add {} after the caption or heading it should point to, or fix the spelling in {}.",
                code(&format!("\\label{{{label}}}")),
                code(&format!("\\ref{{{label}}}"))
            ));
            p.evidence = Some(evidence(&raws(&items)));
            p.data = object(json!({ "label": label, "count": items.len(), "occurrences": occurrences(&items) }));
            p
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bibliography {
    Missing,
    Stale,
}

struct StaleState {
    bibliography: Option<Bibliography>,
    bib_tool: &'static str,
    /// The job name to pass to Biber or BibTeX (the .bbl or PDF name without extension).
    job: String,
    references: bool,
}

/// File name without folder and extension.
fn stem(path: &str) -> String {
    let name = basename(path);
    match name.rfind('.') {
        Some(dot) => name[..dot].to_string(),
        None => name.to_string(),
    }
}

static RERUN_FILE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\bon the file(?:\(s\))?:?[{WS}]+([^{WS},]+)"));

fn is_bbl(w: &LogWarning) -> bool {
    extension(data_str(w, "file")) == "bbl"
}

fn stale_state(parsed: &ParsedLog, w: &WarningsByKind, packages: &HashSet<String>) -> StaleState {
    let bbl = w
        .get(LogWarningKind::NoFile)
        .into_iter()
        .find(|x| is_bbl(x));
    let stale = parsed.rerun_needed.biber || parsed.rerun_needed.bibtex;
    // Biber only when biblatex asks for it, or when biblatex is loaded and did not ask for
    // BibTeX (backend=bibtex); natbib and plain \bibliography projects use BibTeX.
    let biber =
        parsed.rerun_needed.biber || (packages.contains("biblatex") && !parsed.rerun_needed.bibtex);
    let rerun_file = w
        .get(LogWarningKind::RerunBiber)
        .into_iter()
        .chain(w.get(LogWarningKind::RerunBibtex))
        .find_map(|x| RERUN_FILE.captures(&x.message).map(|m| m[1].to_string()));
    let named = match bbl {
        Some(b) => Some(data_str(b, "file").to_string()),
        None => rerun_file.or_else(|| parsed.output_file.as_ref().map(|o| o.name.clone())),
    };
    let job = named.map(|n| stem(&n)).filter(|j| !j.is_empty());
    StaleState {
        bibliography: if bbl.is_some() {
            Some(Bibliography::Missing)
        } else if stale {
            Some(Bibliography::Stale)
        } else {
            None
        },
        bib_tool: if biber { "Biber" } else { "BibTeX" },
        job: job.unwrap_or_else(|| "main".to_string()),
        references: parsed.rerun_needed.latex,
    }
}

fn unique_strings<'a>(items: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .filter(|i| seen.insert(*i))
        .map(str::to_string)
        .collect()
}

fn bibliography_problem(state: &StaleState, citations: &[&LogWarning], raw: &[&str]) -> Problem {
    let keys = unique_strings(citations.iter().map(|c| data_str(c, "key")));
    let tool = state.bib_tool;
    let command = code(&format!(
        "{} {}",
        if tool == "Biber" { "biber" } else { "bibtex" },
        state.job
    ));
    let missing = state.bibliography == Some(Bibliography::Missing);
    let suffix = if keys.is_empty() {
        String::new()
    } else {
        format!(
            " ({} {} as [?])",
            plural(keys.len(), "citation", None),
            if keys.len() == 1 { "shows" } else { "show" }
        )
    };
    let mut p = problem(
        if missing {
            "bibliography-missing"
        } else {
            "bibliography-stale"
        },
        CheckId::Output,
        if missing || !keys.is_empty() {
            Severity::Error
        } else {
            Severity::Warning
        },
        if missing {
            format!("The bibliography has not been built: {tool} was not run{suffix}")
        } else {
            format!("The bibliography is out of date: {tool} needs to run again{suffix}")
        },
    );
    p.detail = Some(if missing {
        "There is no .bbl file yet, so every citation is undefined and the bibliography is empty. This is expected after a single LaTeX run.".to_string()
    } else {
        format!("The citations changed since {tool} last ran.")
    });
    p.fix = Some(format!(
        "Build with `latexmk` (it runs {tool} and LaTeX as often as needed), or run {command} and then LaTeX twice."
    ));
    p.related = (!keys.is_empty()).then(|| u32::try_from(keys.len()).unwrap_or(u32::MAX));
    p.evidence = Some(evidence(raw));
    p.data = object(if keys.is_empty() {
        json!({ "tool": tool })
    } else {
        json!({ "tool": tool, "keys": keys })
    });
    p
}

fn rerun_problem(references: &[&LogWarning], raw: &[&str], labels_changed: bool) -> Problem {
    let labels = unique_strings(references.iter().map(|r| data_str(r, "label")));
    if !labels_changed {
        let mut p = problem(
            "rerun-needed",
            CheckId::Output,
            Severity::Warning,
            "LaTeX needs another run".to_string(),
        );
        p.detail = Some("A package reported that its data changed during this run (for example the PDF bookmarks or table widths), so the PDF is not final until LaTeX runs again.".to_string());
        p.fix = Some(
            "Build with `latexmk`, which reruns LaTeX as needed, or run LaTeX once more."
                .to_string(),
        );
        p.evidence = Some(evidence(raw));
        return p;
    }
    let mut p = problem(
        "rerun-needed",
        CheckId::Output,
        if labels.is_empty() {
            Severity::Warning
        } else {
            Severity::Error
        },
        if labels.is_empty() {
            "Cross-references may be out of date: rerun LaTeX".to_string()
        } else {
            format!(
                "Cross-references are out of date: rerun LaTeX ({} {} as ??)",
                plural(labels.len(), "reference", None),
                if labels.len() == 1 { "shows" } else { "show" }
            )
        },
    );
    p.detail = Some("Labels changed during this run, so page numbers and references in the PDF may be wrong until LaTeX runs again.".to_string());
    p.fix = Some(
        "Build with `latexmk`, which reruns LaTeX until references settle, or run LaTeX once more."
            .to_string(),
    );
    p.related = (!labels.is_empty()).then(|| u32::try_from(labels.len()).unwrap_or(u32::MAX));
    p.evidence = Some(evidence(raw));
    p.data = (!labels.is_empty())
        .then(|| object(json!({ "labels": labels })))
        .flatten();
    p
}

fn duplicate_labels(list: &[&LogWarning]) -> Vec<Problem> {
    group_by(list, "label")
        .into_iter()
        .map(|(label, items)| {
            let first = items[0];
            let mut p = problem(
                "duplicate-label",
                CheckId::Output,
                Severity::Warning,
                format!("Label {} is defined more than once", code(&label)),
            );
            // LaTeX notices duplicates while reading the .aux file, which says nothing about the source.
            p.location = if extension(first.file.as_deref().unwrap_or("")) == "aux" {
                None
            } else {
                location(first.file.as_deref(), first.line, first.page)
            };
            p.detail = Some(format!(
                "References to {} point to whichever definition LaTeX saw last, which may be the wrong one.",
                code(&label)
            ));
            p.fix = Some(format!(
                "Search for {} and give each one a unique name.",
                code(&format!("\\label{{{label}}}"))
            ));
            p.evidence = Some(evidence(&raws(&items)));
            p.data = object(json!({ "label": label }));
            p
        })
        .collect()
}

static BOX_FONT: LazyLock<Regex> =
    LazyLock::new(|| re(r"\\[A-Z0-9]+/[A-Za-z0-9_/.-]+(?:\([0-9]+\))?/[0-9]+(?:\.[0-9]+)?[{WS}]?"));
static EMPTY_BOX: LazyLock<Regex> = LazyLock::new(|| re(r"\[\]"));
static HYPHENATED: LazyLock<Regex> = LazyLock::new(|| re(r"([A-Za-z0-9_])-([A-Za-z0-9_])"));
static WS_RUN: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}]+"));

/// Readable text from an overfull box dump such as `[]\OT1/cmr/m/n/10 The con-fig-u-ra-tion`.
fn box_text(raw: &str) -> String {
    let dump: String = raw.split('\n').skip(1).collect();
    let dump = BOX_FONT.replace_all(&dump, "");
    let dump = EMPTY_BOX.replace_all(&dump, " ").replace('$', "");
    let dump = HYPHENATED.replace_all(&dump, "$1$2");
    let dump = WS_RUN.replace_all(&dump, " ");
    truncate_units(trim(&dump), 80).to_string()
}

fn lines_of(w: &LogWarning) -> Option<(u64, u64)> {
    let lines = w.data.get("lines")?.as_array()?;
    Some((lines.first()?.as_u64()?, lines.get(1)?.as_u64()?))
}

/// True when an error was reported inside the paragraph of this box (the box is a side effect).
fn overlaps_error(boxed: &LogWarning, errors: &[LogError]) -> bool {
    let Some((from, to)) = lines_of(boxed) else {
        return false;
    };
    let spans = boxed
        .data
        .get("spansFiles")
        .is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)));
    if spans {
        // "lines 13--1": the paragraph began at line 13 of `fromFile` and ended at line 1 of
        // the current file.
        let from_file = boxed.data.get("fromFile").and_then(Value::as_str);
        return errors.iter().any(|e| {
            let Some(line) = e.line.map(u64::from) else {
                return false;
            };
            e.log_line < boxed.log_line
                && ((e.file == boxed.file && line <= to)
                    || (from_file.is_some() && e.file.as_deref() == from_file && line >= from))
        });
    }
    errors.iter().any(|e| {
        e.file == boxed.file && e.line.is_some_and(|l| (from..=to).contains(&u64::from(l)))
    })
}

fn amount_pt(w: &LogWarning) -> f64 {
    w.data
        .get("amountPt")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

fn overfull_boxes(list: &[&LogWarning], threshold: f64, errors: &[LogError]) -> Vec<Problem> {
    let significant: Vec<&LogWarning> = list
        .iter()
        .copied()
        .filter(|w| amount_pt(w) > threshold && !overlaps_error(w, errors))
        .collect();
    let mut by_file: Vec<(String, Vec<&LogWarning>)> = Vec::new();
    for w in significant {
        let key = w.file.clone().unwrap_or_default();
        match by_file.iter_mut().find(|(k, _)| *k == key) {
            Some((_, group)) => group.push(w),
            None => by_file.push((key, vec![w])),
        }
    }
    by_file
        .into_iter()
        .map(|(_, items)| {
            let mut worst = items[0];
            for &b in &items[1..] {
                if amount_pt(b) > amount_pt(worst) {
                    worst = b;
                }
            }
            let amount = amount_pt(worst);
            let lines = lines_of(worst);
            let vertical = worst.data.get("box").and_then(Value::as_str) == Some("vbox");
            let others = items.len() - 1;
            let text = if vertical { String::new() } else { box_text(&worst.raw) };
            let where_ = match lines {
                Some((a, b)) if a == b => format!("line {a}"),
                Some((a, b)) => format!("lines {a}–{b}"),
                None => String::new(),
            };
            let shown_where = if where_.is_empty() {
                String::new()
            } else {
                format!(" ({where_})")
            };
            let mut p = problem(
                "overfull-box",
                CheckId::Output,
                Severity::Warning,
                if vertical {
                    format!("Content is {}pt too tall for the page{shown_where}", to_fixed_1(amount))
                } else {
                    format!(
                        "Text sticks {}pt into the margin{shown_where}{}",
                        to_fixed_1(amount),
                        if others > 0 {
                            format!(
                                "; {} in this file",
                                plural(others, "more overfull box", Some("more overfull boxes"))
                            )
                        } else {
                            String::new()
                        }
                    )
                },
            );
            p.location = location(worst.file.as_deref(), worst.line, worst.page);
            p.detail = Some(if vertical {
                "A page or box holds more material than fits vertically.".to_string()
            } else {
                format!(
                    "TeX could not break the line without exceeding the text width{}. Long URLs, code, file names and unhyphenated words are the usual cause.",
                    if text.is_empty() { String::new() } else { format!(": {}", code(&text)) }
                )
            });
            p.fix = Some(if vertical {
                "Shrink the float or table, allow it to break across pages, or move material.".to_string()
            } else {
                "Rephrase or allow a break: use `\\url{}`/`\\path{}` for URLs and identifiers, `\\-` to suggest hyphenation, or load `microtype` for finer spacing. Wide tables and figures: scale them to `\\linewidth`.".to_string()
            });
            p.evidence = Some(evidence(&[worst.raw.as_str()]));
            let mut data = Map::new();
            data.insert("amountPt".into(), worst.data.get("amountPt").cloned().unwrap_or(Value::Null));
            if let Some(b) = worst.data.get("box") {
                data.insert("box".into(), b.clone());
            }
            if let Some(l) = worst.data.get("lines") {
                data.insert("lines".into(), l.clone());
            }
            data.insert("others".into(), json!(others));
            data.insert("thresholdPt".into(), f64_value(threshold));
            p.data = Some(data);
            p
        })
        .collect()
}

fn font_substitutions(list: &[&LogWarning]) -> Vec<Problem> {
    let mut groups: Vec<(String, Vec<&LogWarning>)> = Vec::new();
    for &w in list {
        let key = format!("{}→{}", data_str(w, "from"), data_str(w, "to"));
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push(w),
            None => groups.push((key, vec![w])),
        }
    }
    groups
        .into_iter()
        .map(|(_, items)| {
            let first = items[0];
            let from = data_str(first, "from");
            let to = data_str(first, "to");
            let shape = from.split('/').skip(2).collect::<Vec<_>>().join("/");
            let mut p = problem(
                "font-substitution",
                CheckId::Output,
                Severity::Warning,
                format!("Font shape {} is not available; {} was used instead", code(from), code(to)),
            );
            p.location = location(first.file.as_deref(), first.line, first.page);
            p.detail = Some(format!(
                "The font has no {} variant (for example bold small caps), so the PDF shows a different style than the source asks for.",
                code(&shape)
            ));
            p.fix = Some("Use a font family that has this shape (with pdfLaTeX, `\\usepackage[T1]{fontenc}` gives Computer Modern bold small caps), or avoid combining these styles.".to_string());
            p.evidence = Some(evidence(&raws(&items)));
            p.data = object(json!({ "from": from, "to": to, "count": items.len() }));
            p
        })
        .collect()
}

static FONT_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^\[?([^\]:]+)"));

fn missing_glyphs(list: &[&LogWarning]) -> Vec<Problem> {
    let mut by_font: Vec<(String, Vec<&LogWarning>)> = Vec::new();
    for &w in list {
        let font = data_str(w, "font").to_string();
        match by_font.iter_mut().find(|(k, _)| *k == font) {
            Some((_, g)) => g.push(w),
            None => by_font.push((font, vec![w])),
        }
    }
    by_font
        .into_iter()
        .map(|(font, items)| {
            let chars = unique_strings(items.iter().map(|w| data_str(w, "char")));
            let first = items[0];
            let font_name = FONT_NAME
                .captures(&font)
                .map_or(font.as_str(), |m| m.get(1).map_or("", |g| g.as_str()))
                .to_string();
            let mut p = problem(
                "missing-glyph",
                CheckId::Output,
                Severity::Error,
                format!(
                    "{} missing from the font {}: {}",
                    plural(chars.len(), "character", None),
                    code(&font_name),
                    chars.iter().take(12).cloned().collect::<Vec<_>>().join(" ")
                ),
            );
            p.location = location(first.file.as_deref(), first.line, first.page);
            p.detail = Some("The font has no glyph for these characters, so they are silently left out of the PDF.".to_string());
            p.fix = Some("Switch to a font that covers them (for CJK text: `\\usepackage{xeCJK}` or `luatexja`, or `\\setmainfont{Noto Serif CJK SC}`), or use a fallback font for these characters.".to_string());
            let first_five: Vec<&LogWarning> = items.iter().take(5).copied().collect();
            p.evidence = Some(evidence(&raws(&first_five)));
            p.data = object(json!({ "font": font, "chars": chars, "count": items.len() }));
            p
        })
        .collect()
}

fn pdf_string_tokens(list: &[&LogWarning]) -> Vec<Problem> {
    let Some(first) = list.first() else {
        return Vec::new();
    };
    let tokens = unique_strings(list.iter().map(|w| data_str(w, "token")));
    let mut p = problem(
        "pdf-string-token",
        CheckId::Output,
        Severity::Info,
        format!(
            "Math or commands in a heading were dropped from the PDF bookmarks ({})",
            tokens
                .iter()
                .map(|t| code(t))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    );
    p.location = location(first.file.as_deref(), first.line, first.page);
    p.detail = Some("hyperref turns headings into PDF bookmarks, which are plain text; it removed what it could not convert.".to_string());
    p.fix = Some(
        "Give a plain-text alternative: `\\section{\\texorpdfstring{$\\alpha < 1$}{alpha < 1}}`."
            .to_string(),
    );
    p.related = (list.len() > 1).then(|| u32::try_from(list.len() - 1).unwrap_or(u32::MAX));
    let first_four: Vec<&LogWarning> = list.iter().take(4).copied().collect();
    p.evidence = Some(evidence(&raws(&first_four)));
    p.data = object(json!({ "tokens": tokens }));
    vec![p]
}

fn simple_warnings(w: &WarningsByKind) -> Vec<Problem> {
    let mut problems = Vec::new();
    for float in w.get(LogWarningKind::FloatTooLarge) {
        let mut p = problem(
            "float-too-large",
            CheckId::Output,
            Severity::Warning,
            format!(
                "A figure or table is {}pt taller than the page",
                to_fixed_1(amount_pt(float))
            ),
        );
        p.location = location(float.file.as_deref(), float.line, None);
        p.detail = Some(
            "The float does not fit on a page, so it runs into the bottom margin.".to_string(),
        );
        p.fix = Some("Scale it down (`height=0.8\\textheight`), split a long table (`longtable`), or shrink its font.".to_string());
        p.evidence = Some(float.raw.clone());
        problems.push(p);
    }
    for font in w.get(LogWarningKind::FontFeature) {
        let mut p = problem(
            "font-feature-missing",
            CheckId::Output,
            Severity::Warning,
            format!("fontspec: {}", font.message),
        );
        p.location = location(font.file.as_deref(), font.line, None);
        p.detail = Some("The selected font lacks a requested feature or script, so text may look different than intended.".to_string());
        p.fix = Some("Choose a font that supports the feature/script, or remove the option from `\\setmainfont`.".to_string());
        p.evidence = Some(font.raw.clone());
        problems.push(p);
    }
    problems
}

fn missing_includes(w: &WarningsByKind) -> Vec<Problem> {
    w.get(LogWarningKind::NoFile)
        .into_iter()
        .filter(|x| extension(data_str(x, "file")) == "tex")
        .map(|x| {
            let file = data_str(x, "file");
            let mut p = problem(
                "missing-file",
                CheckId::Output,
                Severity::Error,
                format!("File {} not found; its content is missing from the PDF", code(file)),
            );
            p.location = location(x.file.as_deref(), None, None);
            p.detail = Some("`\\include` skips files it cannot find, so the build continues without that part.".to_string());
            p.fix = Some("Check the path and spelling in `\\include{…}` (relative to the main file, case-sensitive).".to_string());
            p.evidence = Some(x.raw.clone());
            p.data = object(json!({ "file": file }));
            p
        })
        .collect()
}

fn warning_problems(
    parsed: &ParsedLog,
    build_failed: bool,
    threshold: f64,
    packages: &HashSet<String>,
) -> Vec<Problem> {
    use LogWarningKind as K;
    let w = WarningsByKind(&parsed.warnings);
    let state = stale_state(parsed, &w, packages);
    let mut problems: Vec<Problem> = Vec::new();
    let not_in_bib: HashSet<String> = w
        .get(K::BibEntryNotFound)
        .iter()
        .map(|x| data_str(x, "key").to_string())
        .collect();

    let mut citations = w.get(K::UndefinedCitation);
    if state.bibliography.is_some() {
        let raw: Vec<&str> = w
            .get(K::NoFile)
            .into_iter()
            .chain(w.get(K::RerunBiber))
            .chain(w.get(K::RerunBibtex))
            .filter(|x| x.kind != K::NoFile || is_bbl(x))
            .map(|x| x.raw.as_str())
            .collect();
        // With a failed build latexmk stops before running Biber/BibTeX; the error is the root cause.
        if !build_failed {
            problems.push(bibliography_problem(&state, &citations, &raw));
        }
        citations.retain(|c| not_in_bib.contains(data_str(c, "key")));
    }
    problems.extend(undefined_citations(&citations, &not_in_bib));

    let mut references = w.get(K::UndefinedReference);
    // Undefined references are folded into the rerun only when labels changed in this run; a
    // rerun for other reasons (bookmarks, table widths) does not define missing labels.
    let labels_changed = state.references && !w.get(K::LabelsChanged).is_empty();
    if state.references {
        let raw: Vec<&str> = w
            .get(K::LabelsChanged)
            .into_iter()
            .chain(w.get(K::RerunLatex))
            .map(|x| x.raw.as_str())
            .collect();
        if !build_failed {
            let folded: &[&LogWarning] = if labels_changed { &references } else { &[] };
            problems.push(rerun_problem(folded, &raw, labels_changed));
        }
        // Intentional: with a failed build these undefined references are dropped, not
        // reported. latexmk stopped early, so they are usually forward references that
        // resolve on the next successful run; reporting them would push the author (or an
        // agent) to "fix" things that are not broken instead of fixing the first error first.
        if labels_changed || build_failed {
            references.clear();
        }
    }
    problems.extend(undefined_references(&references));

    let any_undefined =
        !w.get(K::UndefinedCitation).is_empty() || !w.get(K::UndefinedReference).is_empty();
    if let Some(summary) = w.get(K::UndefinedReferencesSummary).first()
        && !any_undefined
        && state.bibliography.is_none()
        && !labels_changed
    {
        let mut p = problem(
            "undefined-reference",
            CheckId::Output,
            Severity::Error,
            "Some references or citations are undefined".to_string(),
        );
        p.detail = Some("LaTeX reported undefined references without naming them.".to_string());
        p.fix = Some("Rebuild with `latexmk`; if the warning stays, check `\\ref`/`\\cite` keys against labels and the .bib file.".to_string());
        p.evidence = Some(summary.raw.clone());
        problems.push(p);
    }

    if state.bibliography.is_none() {
        for empty in w.get(K::EmptyBibliography) {
            let mut p = problem(
                "empty-bibliography",
                CheckId::Output,
                Severity::Warning,
                "The bibliography is empty".to_string(),
            );
            p.location = location(empty.file.as_deref(), empty.line, None);
            p.detail = Some("`\\printbibliography` printed nothing: there are no citations, or no cited key was found in the .bib files.".to_string());
            p.fix = Some("Cite sources with `\\cite{…}`, check `\\addbibresource{…}` points at the right .bib file, or use `\\nocite{*}` to list everything.".to_string());
            p.evidence = Some(empty.raw.clone());
            problems.push(p);
        }
    }

    problems.extend(duplicate_labels(&w.get(K::DuplicateLabel)));
    problems.extend(overfull_boxes(
        &w.get(K::Overfull),
        threshold,
        &parsed.errors,
    ));
    problems.extend(font_substitutions(&w.get(K::FontSubstitution)));
    // Characters "missing" from nullfont only follow an earlier font error.
    let glyphs: Vec<&LogWarning> = w
        .get(K::MissingGlyph)
        .into_iter()
        .filter(|x| !(build_failed && data_str(x, "font") == "nullfont"))
        .collect();
    problems.extend(missing_glyphs(&glyphs));
    problems.extend(pdf_string_tokens(&w.get(K::PdfStringToken)));
    problems.extend(simple_warnings(&w));
    problems.extend(missing_includes(&w));
    problems
}

// ---------------------------------------------------------------------------

fn packages_of(parsed: &ParsedLog) -> HashSet<String> {
    parsed
        .files
        .iter()
        .filter(|f| extension(f) == "sty")
        .map(|f| {
            let name = f.rsplit('/').next().unwrap_or(f);
            name.strip_suffix(".sty").unwrap_or(name).to_string()
        })
        .collect()
}

fn build_summary(problems: &[Problem], parsed: &ParsedLog) -> String {
    let errors = problems
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .count();
    let pdf = parsed.output_file.as_ref().map_or_else(
        || "no PDF produced".to_string(),
        |o| format!("{}, {}", o.name, plural(o.pages as usize, "page", None)),
    );
    if errors == 0 {
        format!("Build succeeded ({pdf})")
    } else {
        format!("{} ({pdf})", plural(errors, "error", None))
    }
}

/// One-line summary of the output check (log and PDF findings).
pub fn output_summary(problems: &[Problem]) -> String {
    if problems.is_empty() {
        return "No problems found in the output".to_string();
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for p in problems {
        match counts.iter_mut().find(|(r, _)| *r == p.rule) {
            Some((_, n)) => *n += 1,
            None => counts.push((&p.rule, 1)),
        }
    }
    counts
        .iter()
        .map(|(rule, n)| format!("{n} × {rule}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn skipped(check: CheckId, reason: &str) -> CheckResult {
    CheckResult {
        check,
        status: CheckStatus::Skipped,
        problems: Vec::new(),
        summary: None,
        skipped_reason: Some(reason.to_string()),
        stats: None,
        omitted: None,
    }
}

/// Parses a log and produces the `build` and `output` checks.
pub fn analyze_log(text: &str, opts: &AnalyzeLogOptions) -> LogAnalysis {
    let parsed = parse_log(text, opts.root.as_deref());
    if trim(text).is_empty() {
        return LogAnalysis {
            build: skipped(CheckId::Build, "The log file is empty"),
            output: skipped(CheckId::Output, "The log file is empty"),
            parsed,
        };
    }
    let threshold = opts.overfull_threshold_pt.unwrap_or(DEFAULT_OVERFULL_PT);
    let packages = packages_of(&parsed);
    let ctx = ExplainContext {
        packages: packages.clone(),
    };
    let from_errors = error_problems(&parsed, &ctx);
    let fatal = fatal_without_error(&parsed, &from_errors);
    let (from_build, from_output): (Vec<Problem>, Vec<Problem>) = from_errors
        .into_iter()
        .partition(|p| p.check == CheckId::Build);
    let build_problems: Vec<Problem> = from_build.into_iter().chain(fatal).collect();
    let build_failed = !build_problems.is_empty();
    let output_problems: Vec<Problem> = from_output
        .into_iter()
        .chain(warning_problems(
            &parsed,
            build_failed,
            threshold,
            &packages,
        ))
        .collect();

    let mut build_stats = Map::new();
    build_stats.insert("errors".into(), json!(build_problems.len()));
    build_stats.insert("texErrors".into(), json!(parsed.errors.len()));
    build_stats.insert("warnings".into(), json!(parsed.warnings.len()));
    if let Some(o) = &parsed.output_file {
        build_stats.insert("pages".into(), json!(o.pages));
    }
    let build = CheckResult {
        check: CheckId::Build,
        status: status_of(&build_problems),
        summary: Some(build_summary(&build_problems, &parsed)),
        problems: build_problems,
        skipped_reason: None,
        stats: Some(build_stats),
        omitted: None,
    };
    let count = |severity: Severity| {
        output_problems
            .iter()
            .filter(|p| p.severity == severity)
            .count()
    };
    let mut output_stats = Map::new();
    output_stats.insert("errors".into(), json!(count(Severity::Error)));
    output_stats.insert("warnings".into(), json!(count(Severity::Warning)));
    let output = CheckResult {
        check: CheckId::Output,
        status: status_of(&output_problems),
        summary: Some(output_summary(&output_problems)),
        problems: output_problems,
        skipped_reason: None,
        stats: Some(output_stats),
        omitted: None,
    };
    LogAnalysis {
        build,
        output,
        parsed,
    }
}
