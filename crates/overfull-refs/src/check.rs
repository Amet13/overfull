//! The `references` check (`refs/check.ts`): one Problem per unverified reference, the
//! parse issues and missing keys, the hygiene problems, and the folding of many network
//! failures into one. JavaScript details kept: truthiness of strings, `??` on empty strings,
//! `/…/` patterns spelled with ASCII classes.

#![allow(clippy::too_many_lines, clippy::implicit_hasher)]

use crate::entry::{has_valid_provenance, is_author_provided, is_unproven};
use crate::jsnum::js_string;
use crate::problems::{
    duplicate_problems, inconsistent_venue_problems, location_of, missing_venue_doi_problems,
    published_version_problems, retracted_problems, retraction_unchecked_problems,
    truncated_authors_problems, uncited_problems, unprotected_acronym_problems,
};
use crate::reviewer::reviewer_flagged_problems;
use crate::verdict::{RefResult, source_name};
use fancy_regex::Regex as Fancy;
use overfull_bib::{BibEntry, BibParseIssue};
use overfull_model::{
    CheckId, CheckResult, CheckStatus, Location, Problem, RuleInfo, Severity, status_of,
};
use overfull_venue::{TexFile, cite_locations, strip_comments};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

const UNPROVEN_FIX: &str = "Ask the author for a DOI/arXiv id and add it with `overfull cite`, or remove the \\cite. If you wrote this entry yourself, add `note = {overfull: author-provided}` to it.";

/// The reference rules for `overfull explain` (generated from `refsRules`).
///
/// # Panics
/// Never: the embedded table is checked by the tests.
#[must_use]
pub fn refs_rules() -> Vec<RuleInfo> {
    serde_json::from_str(include_str!("../data/rules.json")).expect("rules.json")
}

fn field_list(r: &RefResult) -> String {
    r.differences
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|d| {
            if d.field == "author" {
                "authors".to_string()
            } else {
                d.field.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn quote_title(title: &str) -> String {
    format!(
        "overfull cite \"{}\"",
        title.replace(['{', '}'], "").replace('"', "'")
    )
}

fn field<'a>(entry: Option<&'a BibEntry>, name: &str) -> Option<&'a str> {
    entry.and_then(|e| e.get(name))
}

fn title_hint(r: &RefResult, entry: Option<&BibEntry>) -> Option<String> {
    let title = field(entry, "title").or_else(|| {
        if r.wrong_work.is_some() {
            None
        } else {
            r.matched.as_ref().map(|m| m.title.as_str())
        }
    });
    title.filter(|t| !t.is_empty()).map(quote_title)
}

/// The `overfull cite …` command that re-adds a reference from real metadata.
#[must_use]
pub fn cite_hint(r: &RefResult, entry: Option<&BibEntry>) -> String {
    if r.wrong_work.is_some() {
        return title_hint(r, entry).unwrap_or_else(|| "overfull cite \"<title>\"".to_string());
    }
    if let Some(doi) = r
        .matched
        .as_ref()
        .and_then(|m| m.doi.as_deref())
        .filter(|d| !d.is_empty())
    {
        return format!("overfull cite {doi}");
    }
    let title = field(entry, "title").or_else(|| r.matched.as_ref().map(|m| m.title.as_str()));
    match title.filter(|t| !t.is_empty()) {
        Some(t) => quote_title(t),
        None => "overfull cite <doi>".to_string(),
    }
}

fn list_text(names: &[String], last_sep: &str) -> String {
    match names {
        [one] => one.clone(),
        _ => format!(
            "{}{last_sep}{}",
            names[..names.len() - 1].join(", "),
            names[names.len() - 1]
        ),
    }
}

fn searched_text(r: &RefResult) -> String {
    let names: Vec<String> = r
        .searched
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|s| source_name(s))
        .collect();
    if names.is_empty() {
        "the indexes".to_string()
    } else {
        list_text(&names, " or ")
    }
}

fn failed_text(r: &RefResult) -> String {
    let names: Vec<String> = r
        .failed
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|s| source_name(s))
        .collect();
    if names.is_empty() {
        "A source".to_string()
    } else {
        list_text(&names, " and ")
    }
}

fn nonempty(s: Option<&String>) -> Option<&str> {
    s.map(String::as_str).filter(|s| !s.is_empty())
}

fn problem(rule: &str, severity: Severity, message: String) -> Problem {
    Problem {
        rule: rule.to_string(),
        check: CheckId::References,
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

#[allow(clippy::unnecessary_wraps)]
fn data(pairs: Vec<(&str, Value)>) -> Option<Map<String, Value>> {
    Some(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn unproven_problem(r: &RefResult, entry: Option<&BibEntry>) -> Problem {
    let mut p = problem(
        "reference-unproven",
        Severity::Error,
        format!(
            "`{}` was not added with `overfull cite` and could not be verified",
            r.key
        ),
    );
    p.location = location_of(Some(r), entry);
    p.detail = Some(format!(
        "Status: {}{}. The entry has no intact `x-overfull = {{cite … <hash>}}` marker (missing, hand-written, or the entry was edited after `overfull cite`) with a DOI, eprint or URL beside it, so nothing shows it came from real metadata.",
        r.status,
        nonempty(r.reason.as_ref()).map_or(String::new(), |x| format!(" ({x})"))
    ));
    p.fix = Some(UNPROVEN_FIX.to_string());
    p.evidence = entry.filter(|e| !e.raw.is_empty()).map(|e| e.raw.clone());
    p.data = data(vec![("key", json!(r.key)), ("status", json!(r.status))]);
    p
}

fn not_reverified_problem(r: &RefResult, entry: Option<&BibEntry>) -> Problem {
    let why = match r.reason.as_deref() {
        Some("offline") => " (offline)".to_string(),
        Some(x) if !x.is_empty() => format!(": {x}"),
        _ => String::new(),
    };
    let mut p = problem(
        "reference-not-reverified",
        Severity::Warning,
        format!(
            "`{}` was added with `overfull cite` but could not be re-verified{why}",
            r.key
        ),
    );
    p.location = location_of(Some(r), entry);
    p.fix = Some("Run the check again with network access; the entry’s DOI or arXiv id lets doi.org or arXiv confirm it.".to_string());
    p.data = data(vec![("key", json!(r.key)), ("status", json!(r.status))]);
    p
}

fn author_provided_problem(r: &RefResult, entry: Option<&BibEntry>) -> Problem {
    let mut p = problem(
        "reference-unverifiable",
        Severity::Info,
        format!(
            "`{}` is marked `overfull: author-provided` and was not verified{}",
            r.key,
            nonempty(r.reason.as_ref()).map_or(String::new(), |x| format!(" ({x})"))
        ),
    );
    p.location = location_of(Some(r), entry);
    p.fix =
        Some("The author vouches for this entry; check it by hand before submission.".to_string());
    p.data = data(vec![
        ("key", json!(r.key)),
        ("status", json!(r.status)),
        ("authorProvided", json!(true)),
    ]);
    p
}

/// One line per source that could not answer, each ending in a full stop.
fn failure_lines(r: &RefResult) -> Option<String> {
    static HOST: LazyLock<Fancy> = LazyLock::new(|| {
        Fancy::new(r"^[A-Za-z0-9.-]+\.[A-Za-z]{2,}(?:: | (?=answered|returned))").expect("host")
    });
    let failures = r.failures.as_deref().filter(|f| !f.is_empty())?;
    Some(
        failures
            .iter()
            .map(|f| {
                let reason = match HOST.find(&f.reason).ok().flatten() {
                    Some(m) => &f.reason[m.end()..],
                    None => &f.reason[..],
                };
                format!("{}: {reason}.", source_name(&f.source))
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Drops a trailing ` (lookup incomplete: …)` note.
fn without_lookup_note(reason: Option<&str>) -> Option<String> {
    let reason = reason?;
    if !reason.ends_with(')') {
        return Some(reason.to_string());
    }
    Some(match reason.find(" (lookup incomplete: ") {
        Some(at) => reason[..at].to_string(),
        None => reason.to_string(),
    })
}

fn others(r: &RefResult, skip: &str) -> Vec<String> {
    r.differences
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|d| d.field != skip)
        .map(|d| format!("{}: bib “{}”, record “{}”", d.field, d.bib, d.record))
        .collect()
}

fn problem_for(
    r: &RefResult,
    entry: Option<&BibEntry>,
    require_provenance: bool,
) -> Option<Problem> {
    if r.status != "verified"
        && r.status != "mismatch"
        && let Some(e) = entry.filter(|e| is_author_provided(e))
    {
        return if matches!(r.reason.as_deref(), Some("offline" | "skipped by author")) {
            None
        } else {
            Some(author_provided_problem(r, Some(e)))
        };
    }
    if require_provenance
        && let Some(e) = entry
        && (r.reason.as_deref() == Some("offline") || r.status == "error")
        && has_valid_provenance(e)
    {
        return Some(not_reverified_problem(r, Some(e)));
    }
    let location = location_of(Some(r), entry);
    let mut d = Map::new();
    d.insert("key".into(), json!(r.key));
    d.insert("status".into(), json!(r.status));
    if let Some(s) = nonempty(r.source.as_ref()) {
        d.insert("source".into(), json!(s));
    }
    if let Some(q) = nonempty(r.query.as_ref()) {
        d.insert("query".into(), json!(q));
    }
    if let Some(x) = &r.differences {
        d.insert("differences".into(), json!(x));
    }
    if let Some(m) = &r.matched {
        d.insert("matched".into(), json!(m));
    }
    let evidence = entry.filter(|e| !e.raw.is_empty()).map(|e| e.raw.clone());
    let make = |rule: &str, severity: Severity, message: String| {
        let mut p = problem(rule, severity, message);
        p.location.clone_from(&location);
        p.data = Some(d.clone());
        p
    };
    match r.status.as_str() {
        "not-found" => {
            let mut p = make(
                "reference-not-found",
                Severity::Error,
                format!("`{}` was not found in {}", r.key, searched_text(r)),
            );
            p.evidence = evidence;
            p.detail = Some(format!(
                "Searched {}: {}. The reference may be mistyped or may not exist; Overfull cannot tell which.",
                searched_text(r),
                r.reason.as_deref().unwrap_or("no similar record")
            ));
            p.fix = Some(format!(
                "Check the DOI and title against the publisher page, or re-add it from real metadata with `{}`. If it is real but unindexed, add `note = {{overfull: skip}}`.",
                cite_hint(r, entry)
            ));
            Some(p)
        }
        "mismatch" => {
            if let Some(w) = r.wrong_work.as_ref().filter(|w| w.field == "eprint") {
                let mut parts = vec![format!(
                    "arXiv has “{}” as {}, not the cited work",
                    w.title, w.id
                )];
                parts.extend(others(r, "eprint"));
                let mut p = make(
                    "reference-arxiv-wrong-work",
                    Severity::Error,
                    format!(
                        "`{}`: the arXiv id {} points to a different paper, “{}”",
                        r.key, w.id, w.title
                    ),
                );
                p.evidence = evidence;
                p.detail = Some(parts.join("; "));
                p.fix = Some(format!(
                    "Find the correct arXiv id for the cited title, or re-add the entry with `{}`. Do not re-add it from this id: that would cite the unrelated paper.",
                    cite_hint(r, entry)
                ));
                return Some(p);
            }
            if let Some(w) = &r.wrong_work {
                let mut parts = vec![format!(
                    "doi.org resolves {} to “{}”, not to the cited work",
                    w.id, w.title
                )];
                parts.extend(others(r, "doi"));
                let mut p = make(
                    "reference-doi-wrong-work",
                    Severity::Error,
                    format!(
                        "`{}`: the DOI {} points to a different paper, “{}”",
                        r.key, w.id, w.title
                    ),
                );
                p.evidence = evidence;
                p.detail = Some(parts.join("; "));
                p.fix = Some(format!(
                    "Find the correct DOI for the cited title on the publisher page, or re-add the entry with `{}`. Do not re-add it from this DOI: that would cite the unrelated paper.",
                    cite_hint(r, entry)
                ));
                return Some(p);
            }
            let diffs: Vec<String> = r
                .differences
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|d| format!("{}: bib “{}”, record “{}”", d.field, d.bib, d.record))
                .collect();
            let fields = field_list(r);
            let plural = if r.differences.as_deref().map(<[_]>::len) == Some(1) {
                "s"
            } else {
                ""
            };
            let index =
                nonempty(r.source.as_ref()).map_or_else(|| "index".to_string(), source_name);
            let mut p = make(
                "reference-metadata-mismatch",
                Severity::Warning,
                format!(
                    "`{}`: {} differ{plural} from the {index} record",
                    r.key,
                    if fields.is_empty() {
                        "metadata"
                    } else {
                        &fields
                    }
                ),
            );
            p.evidence = evidence;
            let mut parts: Vec<String> = Vec::new();
            if let Some(x) = nonempty(r.reason.as_ref()) {
                parts.push(x.to_string());
            }
            parts.extend(diffs);
            p.detail = Some(parts.join("; "));
            let doi = r
                .matched
                .as_ref()
                .and_then(|m| m.doi.as_deref())
                .filter(|d| !d.is_empty())
                .map_or(String::new(), |d| format!(" (doi {d})"));
            p.fix = Some(format!(
                "Compare the entry with the record{doi} and correct it, or replace it with `{}`.",
                cite_hint(r, entry)
            ));
            Some(p)
        }
        "unverifiable" => {
            if let Some(a) = &r.ambiguous {
                let year = a.year.map_or_else(|| "year unknown".to_string(), js_string);
                let mut p = make(
                    "reference-ambiguous",
                    Severity::Warning,
                    format!(
                        "`{}`: the indexes have a work with this title by other authors or from another year (“{}”, {year}) and did not find this entry",
                        r.key, a.title
                    ),
                );
                p.evidence = evidence;
                p.detail = Some("A short or common title is shared by many works, and the search may rank the cited one lower; or the authors or year in the entry are wrong.".to_string());
                p.fix = Some(format!(
                    "Compare the authors and year with the publisher's page. Add the DOI or arXiv id so the entry can be checked exactly, or re-add it with `{}`.",
                    cite_hint(r, entry)
                ));
                return Some(p);
            }
            let why = without_lookup_note(r.reason.as_deref()).filter(|w| !w.is_empty());
            let mut p = make(
                "reference-unverifiable",
                Severity::Info,
                format!(
                    "`{}` could not be checked automatically{}",
                    r.key,
                    why.map_or(String::new(), |w| format!(": {w}"))
                ),
            );
            if let Some(lines) = failure_lines(r) {
                p.detail = Some(format!("The lookup was incomplete. {lines}"));
            }
            p.fix = Some("Check this entry by hand; add a DOI where one exists.".to_string());
            Some(p)
        }
        "error" => {
            if let Some(re) = r.retitled.as_ref().filter(|v| !v.is_null()) {
                let eprint = re.get("eprint").and_then(Value::as_str).unwrap_or("");
                let title = re.get("title").and_then(Value::as_str).unwrap_or("");
                let mut p = make(
                    "reference-lookup-failed",
                    Severity::Warning,
                    format!(
                        "`{}` could not be checked: arXiv:{eprint} is now titled “{title}”, by the same authors",
                        r.key
                    ),
                );
                let asked = if r
                    .failed
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|s| s == "arxiv")
                {
                    "did not answer"
                } else {
                    "was not asked"
                };
                p.detail = Some(format!(
                    "The paper may have been retitled after the version the entry cites. Only arXiv keeps the titles of earlier versions, and it {asked}.{}",
                    failure_lines(r).map_or(String::new(), |l| format!("\n{l}"))
                ));
                p.fix = Some(format!(
                    "Compare the entry's title with the version you cite (https://arxiv.org/abs/{eprint} lists every version), then name that version in `url` or `eprint` (`{eprint}v1`) or update the title."
                ));
                return Some(p);
            }
            let lines = failure_lines(r);
            let mut p = make(
                "reference-lookup-failed",
                Severity::Warning,
                if lines.is_some() {
                    format!(
                        "`{}` could not be checked because {} did not answer",
                        r.key,
                        failed_text(r)
                    )
                } else {
                    format!(
                        "`{}` could not be checked: {}",
                        r.key,
                        r.reason.as_deref().unwrap_or("lookup failed")
                    )
                },
            );
            p.detail = Some(match &lines {
                Some(l) => format!("{l} A network problem is not evidence against the reference."),
                None => "A network problem is not evidence against the reference; it was neither confirmed nor ruled out.".to_string(),
            });
            p.fix = Some(format!(
                "{} could not answer. Add the DOI or arXiv id to the entry (doi.org and arXiv can confirm it even when the title search fails), or re-add it with `overfull cite <doi | arXiv:id>`.",
                failed_text(r)
            ));
            Some(p)
        }
        _ => None,
    }
}

/// Problems for `.bib` syntax issues (rule `bib-parse-error`).
#[must_use]
pub fn bib_issue_problems(issues: &[BibParseIssue], file: Option<&str>) -> Vec<Problem> {
    issues
        .iter()
        .map(|i| {
            let mut p = problem(
                "bib-parse-error",
                if i.message.starts_with("duplicate field")
                    || i.message.starts_with("undefined macro")
                {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                i.message.clone(),
            );
            p.location = Some(Location {
                line: Some(i.line),
                file: file.filter(|f| !f.is_empty()).map(String::from),
                ..Location::default()
            });
            if let Some(k) = &i.key {
                p.data = data(vec![("key", json!(k))]);
            }
            p
        })
        .collect()
}

/// Cited keys read from the sources, for a project that has not been built yet: the common
/// citation commands, without the keys a `\bibitem` defines.
#[must_use]
pub fn source_cited_keys(files: &[TexFile]) -> Vec<String> {
    static CITE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\\(?:(?i:no|auto|text|paren|foot|super|smart|full)cite|[Cc]ite(?:t|p|alt|alp|author|year|yearpar|num)?)",
            r"\*?(?:\s*\[[^\]]*\]){0,2}\s*\{([^{}#\\]*)\}"
        ))
        .expect("cite")
    });
    static BIBITEM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\bibitem(?:\[[^\]]*\])?\{([^{}]*)\}").expect("bibitem"));
    let sources: Vec<String> = files.iter().map(|f| strip_comments(&f.content)).collect();
    let own: std::collections::HashSet<&str> = sources
        .iter()
        .flat_map(|s| BIBITEM.captures_iter(s))
        .map(|c| c.get(1).map_or("", |m| m.as_str()).trim())
        .collect();
    let mut keys: Vec<String> = Vec::new();
    for source in &sources {
        for c in CITE.captures_iter(source) {
            for key in c[1].split(',').map(str::trim) {
                if !key.is_empty()
                    && key != "*"
                    && !own.contains(key)
                    && !keys.iter().any(|k| k == key)
                {
                    keys.push(key.to_string());
                }
            }
        }
    }
    keys
}

/// Cited keys that no `.bib` entry defines (rule `citation-key-missing`).
#[must_use]
pub fn missing_keys(
    cited: &[String],
    entries: &[BibEntry],
    tex_files: Option<&[TexFile]>,
) -> Vec<Problem> {
    // BibTeX looks a key up without its case; biber does not. With no sources to tell them
    // apart, the case counts.
    let bibtex = tex_files.is_some_and(|files| {
        !files.iter().any(|f| {
            let source = strip_comments(&f.content);
            source.contains("\\addbibresource") || source.contains("{biblatex}")
        })
    });
    let fold = |key: &str| {
        if bibtex {
            key.to_lowercase()
        } else {
            key.to_string()
        }
    };
    let defined: std::collections::HashSet<String> = entries.iter().map(|e| fold(&e.key)).collect();
    let missing: Vec<&String> = cited
        .iter()
        .filter(|k| !defined.contains(&fold(k)))
        .collect();
    let mut where_: HashMap<String, Location> = HashMap::new();
    if let Some(files) = tex_files.filter(|f| !f.is_empty()) {
        let keys: Vec<&str> = missing.iter().map(|k| k.as_str()).collect();
        for c in cite_locations(files, Some(&keys)) {
            where_.entry(c.key).or_insert(Location {
                file: Some(c.file),
                line: u32::try_from(c.line).ok(),
                ..Location::default()
            });
        }
    }
    missing
        .iter()
        .map(|key| {
            let mut p = problem(
                "citation-key-missing",
                Severity::Error,
                format!("`{key}` is cited but not defined in any .bib file"),
            );
            p.location = where_.get(key.as_str()).cloned();
            p.fix = Some(format!("Add it with `overfull cite <doi | arXiv:id | \"title\">` (then use the key it prints), fix the key in `\\cite{{{key}}}`, or remove the `\\cite` if the source is not known."));
            p.data = data(vec![("key", json!(key))]);
            p
        })
        .collect()
}

/// The options of `refs_check` (`RefsCheckOptions`).
#[derive(Debug, Clone, Default)]
pub struct RefsCheckOptions {
    pub entries: Option<Vec<BibEntry>>,
    pub issues: Vec<BibParseIssue>,
    pub bib_file: Option<String>,
    pub extra: Vec<Problem>,
    pub require_provenance: bool,
    pub report_uncited: bool,
    pub cited_keys: Option<Vec<String>>,
    /// `(path, text)` of the proofback round files.
    pub review_rounds: Vec<(String, String)>,
    pub tex_files: Vec<TexFile>,
}

fn plural(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn count(stats: &Map<String, Value>, name: &str) -> u64 {
    stats.get(name).and_then(Value::as_u64).unwrap_or(0)
}

fn summary_of(total: usize, stats: &Map<String, Value>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if count(stats, "notFound") > 0 {
        parts.push(format!("{} not found", count(stats, "notFound")));
    }
    let differing = count(stats, "mismatch") - count(stats, "wrongWork");
    if differing > 0 {
        parts.push(format!("{differing} with differing metadata"));
    }
    if count(stats, "wrongWork") > 0 {
        parts.push(format!(
            "{} with an identifier that points to another work",
            count(stats, "wrongWork")
        ));
    }
    if count(stats, "error") > 0 {
        parts.push(format!("{} could not be checked", count(stats, "error")));
    }
    if count(stats, "unverifiable") > 0 {
        parts.push(format!(
            "{} not checkable automatically",
            count(stats, "unverifiable")
        ));
    }
    let head = format!(
        "{} of {} verified",
        count(stats, "verified"),
        plural(total, "reference")
    );
    if parts.is_empty() {
        head
    } else {
        format!("{head} ({})", parts.join(", "))
    }
}

/// Entries whose lookups failed for network reasons before they are folded into one problem.
const COLLAPSE_AT: usize = 3;

fn unreachable_hosts(reason: Option<&str>) -> Vec<String> {
    static HOST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Za-z0-9.-]+\.[A-Za-z]{2,})(?:: (?:network error|timed out)| returned a non-JSON page)").expect("host")
    });
    let text = reason.unwrap_or("");
    let text = text.strip_prefix("lookup incomplete: ").unwrap_or(text);
    text.split("; ")
        .filter_map(|part| HOST.captures(part).map(|c| c[1].to_string()))
        .collect()
}

fn collapse_network_failures(problems: &mut Vec<Problem>, results: &[RefResult]) {
    let mut by_key: HashMap<&str, &RefResult> = HashMap::new();
    for r in results {
        by_key.insert(r.key.as_str(), r);
    }
    let key_of = |p: &Problem| -> String {
        match p.data.as_ref().and_then(|d| d.get("key")) {
            None | Some(Value::Null) => "undefined".to_string(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        }
    };
    let is_network = |p: &Problem| {
        if p.rule != "reference-lookup-failed" && p.rule != "reference-not-reverified" {
            return false;
        }
        by_key.get(key_of(p).as_str()).is_some_and(|r| {
            r.status == "error" && !unreachable_hosts(r.reason.as_deref()).is_empty()
        })
    };
    let network: Vec<usize> = (0..problems.len())
        .filter(|&i| is_network(&problems[i]))
        .collect();
    if network.len() < COLLAPSE_AT {
        return;
    }
    let mut entries: Vec<Value> = Vec::new();
    let mut keys: Vec<Value> = Vec::new();
    let mut evidence: Vec<String> = Vec::new();
    let mut hosts: Vec<String> = Vec::new();
    for &i in &network {
        let p = &problems[i];
        let r = by_key[key_of(p).as_str()];
        let reason = r.reason.clone().unwrap_or_default();
        let mut e = Map::new();
        e.insert("key".into(), json!(r.key));
        e.insert("reason".into(), json!(reason));
        if let Some(loc) = &p.location {
            e.insert("location".into(), json!(loc));
        }
        entries.push(Value::Object(e));
        keys.push(json!(r.key));
        evidence.push(format!("{}: {reason}", r.key));
        for h in unreachable_hosts(Some(&reason)) {
            if !hosts.contains(&h) {
                hosts.push(h);
            }
        }
    }
    let host_text = list_text(&hosts, " and ");
    let mut summary = problem(
        "reference-lookup-failed",
        Severity::Warning,
        format!(
            "Could not reach {host_text}; {} entries were not re-verified. Run again when online.",
            entries.len()
        ),
    );
    summary.detail = Some("A network problem is not evidence against the references; they were neither confirmed nor ruled out.".to_string());
    summary.fix = Some("Run `overfull check` again with network access. Entries with a DOI or arXiv id can be confirmed by doi.org or arXiv even when a title search index is unreachable.".to_string());
    summary.evidence = Some(evidence.join("\n"));
    summary.data = data(vec![
        ("keys", Value::Array(keys)),
        ("hosts", json!(hosts)),
        ("entries", Value::Array(entries)),
    ]);
    let at = network[0];
    let drop: std::collections::HashSet<usize> = network.into_iter().collect();
    let mut kept: Vec<Problem> = problems
        .drain(..)
        .enumerate()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(_, p)| p)
        .collect();
    kept.insert(at, summary);
    *problems = kept;
}

/// Builds the `references` CheckResult.
///
/// # Panics
/// Never in practice (the summary arithmetic is on counts of the same results).
#[must_use]
pub fn refs_check(results: &[RefResult], opts: &RefsCheckOptions) -> CheckResult {
    let mut by_key: HashMap<String, &BibEntry> = HashMap::new();
    for e in opts.entries.as_deref().unwrap_or_default() {
        by_key.insert(e.key.clone(), e);
    }
    let n = |status: &str| results.iter().filter(|r| r.status == status).count();
    let mut stats = Map::new();
    for (name, value) in [
        ("total", results.len()),
        ("verified", n("verified")),
        ("mismatch", n("mismatch")),
        ("notFound", n("not-found")),
        ("unverifiable", n("unverifiable")),
        ("error", n("error")),
    ] {
        stats.insert(name.to_string(), json!(value));
    }
    let wrong_work = results
        .iter()
        .filter(|r| r.status == "mismatch" && r.wrong_work.is_some())
        .count();
    if wrong_work > 0 {
        stats.insert("wrongWork".into(), json!(wrong_work));
    }
    let entries = opts.entries.as_deref();
    let mut problems = bib_issue_problems(&opts.issues, opts.bib_file.as_deref());
    problems.extend(opts.extra.iter().cloned());
    problems.extend(
        results
            .iter()
            .filter_map(|r| problem_for(r, by_key.get(&r.key).copied(), opts.require_provenance)),
    );
    problems.extend(
        results
            .iter()
            .filter(|r| {
                if r.unproven == Some(true) {
                    return true;
                }
                opts.require_provenance
                    && by_key
                        .get(&r.key)
                        .is_some_and(|e| is_unproven(e, &r.status, r.reason.as_deref()))
            })
            .map(|r| unproven_problem(r, by_key.get(&r.key).copied())),
    );
    problems.extend(retracted_problems(results, &by_key));
    problems.extend(retraction_unchecked_problems(results));
    problems.extend(published_version_problems(results, &by_key));
    if let Some(list) = entries {
        problems.extend(duplicate_problems(list));
        problems.extend(truncated_authors_problems(list));
        problems.extend(unprotected_acronym_problems(list));
        problems.extend(inconsistent_venue_problems(list));
        problems.extend(missing_venue_doi_problems(list));
        if !opts.review_rounds.is_empty() {
            problems.extend(reviewer_flagged_problems(
                &opts.review_rounds,
                &opts.tex_files,
                list,
                results,
            ));
        }
        if opts.report_uncited
            && let Some(cited) = &opts.cited_keys
        {
            problems.extend(uncited_problems(list, cited));
        }
    }
    collapse_network_failures(&mut problems, results);
    let unproven = problems
        .iter()
        .filter(|p| p.rule == "reference-unproven")
        .count();
    if unproven > 0 {
        stats.insert("unproven".into(), json!(unproven));
    }
    let offline = |r: &RefResult| r.reason.as_deref() == Some("offline");
    if results.iter().any(offline)
        && results
            .iter()
            .all(|r| offline(r) || r.reason.as_deref() == Some("skipped by author"))
    {
        let blocking: Vec<Problem> = problems
            .iter()
            .filter(|p| p.rule != "reference-unverifiable")
            .cloned()
            .collect();
        let not_checked = format!(
            "{} not checked (offline)",
            plural(results.len(), "reference")
        );
        let missing = blocking
            .iter()
            .filter(|p| p.rule == "citation-key-missing")
            .count();
        let loud = blocking
            .iter()
            .filter(|p| p.severity != Severity::Info)
            .count();
        if loud > 0 {
            let lead = if missing > 0 {
                format!("{} with no .bib entry", plural(missing, "cited key"))
            } else {
                plural(loud, "problem")
            };
            return CheckResult {
                check: CheckId::References,
                status: status_of(&blocking),
                summary: Some(format!("{lead}; {not_checked}")),
                problems: blocking,
                skipped_reason: None,
                stats: Some(stats),
                omitted: None,
            };
        }
        return CheckResult {
            check: CheckId::References,
            status: CheckStatus::Skipped,
            skipped_reason: Some("offline: references were not looked up".to_string()),
            problems: blocking,
            summary: Some(not_checked),
            stats: Some(stats),
            omitted: None,
        };
    }
    CheckResult {
        check: CheckId::References,
        status: status_of(&problems),
        summary: Some(summary_of(results.len(), &stats)),
        problems,
        skipped_reason: None,
        stats: Some(stats),
        omitted: None,
    }
}
