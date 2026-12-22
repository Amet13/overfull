//! The whole browser check (`site/src/scripts/pipeline.ts` before the switch): the files a
//! visitor added in, one report out. The lookups of references run in chunks that the page
//! drives (`references_to_check`, `verify_references`), so it can show progress and stop; the
//! chunks' results come back in the input of `check_all`.

use overfull_bib::{BibEntry, cited_keys, parse_bib_with_issues};
use overfull_log::{AnalyzeLogOptions, analyze_log};
use overfull_model::{
    CheckId, CheckResult, CheckStatus, Problem, Report, report_status, status_of,
};
use overfull_pdf::{PdfFacts, pdf_output_problems};
use overfull_refs::check::{RefsCheckOptions, missing_keys, refs_check};
use overfull_refs::http::{Clock, HttpGet};
use overfull_refs::kind::identifiers_of;
use overfull_refs::options::{MemoryCache, RefCache, RefsOptions};
use overfull_refs::verdict::RefResult;
use overfull_refs::verify::verify_entries;
use overfull_report::{merge_duplicate_findings, merge_output};
use overfull_venue::{
    GuessInput, ProfileRef, ReviewRound, TexFile, VenueContext, builtin_profiles_for_style_file,
    document_class_name, guess_venue, resolve_profile, venue_check, venue_profile_data,
};
use serde::{Deserialize, Serialize};
use std::rc::Rc;
use std::sync::LazyLock;

/// The profile menu's first choice: the venue the uploaded sources point to.
const DETECT_PROFILE: &str = "auto";

/// A file the visitor added. `kind` is `log`, `bib`, `aux` or `tex`; a PDF arrives as `facts`.
#[derive(Debug, Deserialize)]
pub struct AddedFile {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInput {
    pub paths: Vec<String>,
    #[serde(default)]
    pub review_rounds: Vec<ReviewRound>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckAllInput {
    /// A profile id or `auto`.
    pub profile: String,
    pub target: String,
    pub files: Vec<AddedFile>,
    /// Kinds of files that were empty and left out (`log` changes a skip reason).
    #[serde(default)]
    pub empty_kinds: Vec<String>,
    /// The PDF's name, its facts, or why it could not be read.
    #[serde(default)]
    pub pdf_name: Option<String>,
    #[serde(default)]
    pub facts: Option<PdfFacts>,
    #[serde(default)]
    pub pdf_error: Option<String>,
    #[serde(default)]
    pub project: Option<ProjectInput>,
    /// Results of the online lookups; absent for an offline run.
    #[serde(default)]
    pub ref_results: Option<Vec<RefResult>>,
    /// How many entries the lookups should have covered (a stopped run has fewer results).
    #[serde(default)]
    pub ref_total: Option<usize>,
    pub now_ms: f64,
}

#[derive(Serialize)]
struct ProfileUsed {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    how: Option<String>,
}

#[derive(Serialize)]
struct CheckAllOutput {
    report: Report,
    profile: ProfileUsed,
}

static COMMENT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?m)(^|[^\\])%[^\n\r\u{2028}\u{2029}]*").expect("static pattern")
});
static STYLE_FILE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i-u)\.(sty|cls)$").expect("static pattern"));
static ADD_ID: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i-u)add (?:a|the) DOI").expect("static pattern"));

fn of_kind<'a>(files: &'a [AddedFile], kind: &str) -> Vec<&'a AddedFile> {
    files.iter().filter(|f| f.kind == kind).collect()
}

/// The profile to run: the menu's choice or, with `auto`, the one the sources point to.
fn choose_profile(
    choice: &str,
    texes: &[&AddedFile],
    names: &[String],
) -> (String, Option<String>) {
    if choice != DETECT_PROFILE {
        return (choice.to_string(), None);
    }
    if texes.is_empty() && !names.iter().any(|n| STYLE_FILE.is_match(n)) {
        return ("generic".to_string(), None);
    }
    let sources: Vec<String> = texes
        .iter()
        .map(|t| COMMENT.replace_all(&t.text, "${1}").into_owned())
        .collect();
    let class = sources.iter().find_map(|s| document_class_name(s));
    let joined = sources.join("\n");
    let g = guess_venue(
        &GuessInput {
            sources: &joined,
            file_names: names,
            document_class: class.as_deref(),
        },
        &builtin_profiles_for_style_file,
    );
    (g.profile, Some(g.how))
}

fn parse_bibs(bibs: &[&AddedFile]) -> (Vec<BibEntry>, Vec<overfull_bib::BibParseIssue>) {
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    for b in bibs {
        let parsed = parse_bib_with_issues(&b.text);
        entries.extend(parsed.entries.into_iter().map(|mut e| {
            e.file = Some(b.name.clone());
            e
        }));
        issues.extend(parsed.issues);
    }
    (entries, issues)
}

fn cited_of(auxes: &[&AddedFile]) -> Vec<String> {
    let mut cited: Vec<String> = Vec::new();
    for a in auxes {
        for k in cited_keys(&a.text) {
            if !cited.contains(&k) {
                cited.push(k);
            }
        }
    }
    cited
}

/// The entries the lookups cover: the cited ones, or all when no `.aux` file says which.
fn entries_to_check<'a>(entries: &'a [BibEntry], cited: &[String]) -> Vec<&'a BibEntry> {
    if cited.is_empty() {
        entries.iter().collect()
    } else {
        entries.iter().filter(|e| cited.contains(&e.key)).collect()
    }
}

/// How many entries `verify_references` has to go through for these files.
///
/// # Errors
/// When the input is not a JSON array of files.
pub fn references_to_check(files_json: &str) -> Result<usize, String> {
    let files: Vec<AddedFile> =
        serde_json::from_str(files_json).map_err(|e| format!("bad files: {e}"))?;
    let (entries, _) = parse_bibs(&of_kind(&files, "bib"));
    let cited = cited_of(&of_kind(&files, "aux"));
    Ok(entries_to_check(&entries, &cited).len())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VerifyOptions {
    #[serde(default)]
    sources: Option<Vec<String>>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    mailto: Option<String>,
    #[serde(default)]
    cache: Option<serde_json::Map<String, serde_json::Value>>,
}

/// Looks up `count` of the entries to check, from `start`, and returns `{results, cache}` as
/// JSON: the results, and the answers the cache now holds.
/// `transport` and `clock` are the page's (a synchronous request in a worker).
///
/// # Errors
/// When the input is not valid, or the run was cancelled.
pub fn verify_references(
    files_json: &str,
    start: usize,
    count: usize,
    options_json: &str,
    transport: Box<dyn HttpGet>,
    clock: Rc<dyn Clock>,
) -> Result<String, String> {
    let files: Vec<AddedFile> =
        serde_json::from_str(files_json).map_err(|e| format!("bad files: {e}"))?;
    let opts: VerifyOptions =
        serde_json::from_str(options_json).map_err(|e| format!("bad options: {e}"))?;
    let (entries, _) = parse_bibs(&of_kind(&files, "bib"));
    let cited = cited_of(&of_kind(&files, "aux"));
    let all = entries_to_check(&entries, &cited);
    let end = (start + count).min(all.len());
    let part: Vec<BibEntry> = all
        .get(start..end)
        .unwrap_or_default()
        .iter()
        .map(|e| (*e).clone())
        .collect();
    let cache = Rc::new(MemoryCache::new());
    for (k, v) in opts.cache.unwrap_or_default() {
        RefCache::set(cache.as_ref(), &k, v);
    }
    let refs_opts = RefsOptions {
        sources: opts.sources,
        timeout_ms: opts.timeout_ms,
        mailto: opts.mailto,
        cache: Some(cache.clone()),
        ..RefsOptions::default()
    };
    let results =
        verify_entries(&part, &refs_opts, transport, clock).map_err(|e| format!("{e:?}"))?;
    let answers: serde_json::Map<String, serde_json::Value> = cache
        .keys()
        .into_iter()
        .filter_map(|k| RefCache::get(cache.as_ref(), &k).map(|v| (k, v)))
        .collect();
    serde_json::to_string(&serde_json::json!({ "results": results, "cache": answers }))
        .map_err(|e| e.to_string())
}

/// arXiv and dblp cannot be asked from a page, so "add the DOI" is the wrong advice for an
/// entry that already has one.
fn browser_ref_hints(check: &mut CheckResult, entries: &[BibEntry]) {
    for p in &mut check.problems {
        if p.rule != "reference-lookup-failed" && p.rule != "reference-unverifiable" {
            continue;
        }
        if !p.fix.as_deref().is_some_and(|f| ADD_ID.is_match(f)) {
            continue;
        }
        let key = p
            .data
            .as_ref()
            .and_then(|d| d.get("key"))
            .and_then(|k| k.as_str());
        let Some(entry) = key.and_then(|k| entries.iter().find(|e| e.key == k)) else {
            continue;
        };
        let ids = identifiers_of(entry);
        if ids.arxiv_id.is_some() && ids.doi.is_none() {
            p.fix = Some("The entry already has an arXiv id, but the browser cannot reach arXiv; run `overfull check`, which asks arXiv directly.".into());
        } else if ids.doi.is_some() {
            p.fix = Some("The entry already has a DOI, but the browser could not confirm it; run `overfull check`, which asks more indexes.".into());
        }
    }
}

fn references_check(
    bibs: &[&AddedFile],
    auxes: &[&AddedFile],
    results: Option<&[RefResult]>,
    total: Option<usize>,
) -> Result<CheckResult, String> {
    let (entries, issues) = parse_bibs(bibs);
    let cited = cited_of(auxes);
    if bibs.is_empty() {
        return Ok(CheckResult {
            check: CheckId::References,
            status: CheckStatus::Skipped,
            problems: Vec::new(),
            summary: None,
            skipped_reason: Some(format!(
                "{} cited keys found; add the .bib file to check them",
                cited.len()
            )),
            stats: None,
            omitted: None,
        });
    }
    let extra = if cited.is_empty() {
        Vec::new()
    } else {
        missing_keys(&cited, &entries, None)
    };
    let to_check = entries_to_check(&entries, &cited);
    let make = |results: &[RefResult]| {
        refs_check(
            results,
            &RefsCheckOptions {
                entries: Some(entries.clone()),
                issues: issues.clone(),
                bib_file: bibs.first().map(|b| b.name.clone()),
                extra: extra.clone(),
                ..RefsCheckOptions::default()
            },
        )
    };
    if let Some(results) = results.filter(|_| !to_check.is_empty()) {
        let mut check = make(results);
        browser_ref_hints(&mut check, &entries);
        let total = total.unwrap_or(to_check.len());
        if results.len() < total {
            let tail = check.summary.clone().unwrap_or_default();
            check.summary = Some(
                format!(
                    "Stopped after {} of {total} references. {tail}",
                    results.len()
                )
                .trim()
                .to_string(),
            );
        }
        return Ok(check);
    }
    let owned: Vec<BibEntry> = to_check.iter().map(|e| (*e).clone()).collect();
    let opts = RefsOptions {
        offline: true,
        ..RefsOptions::default()
    };
    let offline = verify_entries(
        &owned,
        &opts,
        Box::new(crate::NoNetwork),
        Rc::new(overfull_refs::http::ManualClock::new(0.0)),
    )
    .map_err(|e| format!("{e:?}"))?;
    let mut check = make(&offline);
    let note = format!(
        "Online verification is off: {} of {} entries parsed, none looked up",
        owned.len(),
        entries.len()
    );
    if check.status == CheckStatus::Skipped
        || offline
            .iter()
            .all(|r| r.reason.as_deref() == Some("offline"))
    {
        check.skipped_reason = Some(note.clone());
        check.summary = Some(note);
        check.status = if check.problems.is_empty() {
            CheckStatus::Skipped
        } else {
            status_of(&check.problems)
        };
    }
    Ok(check)
}

fn put(results: &mut Vec<(CheckId, CheckResult)>, c: CheckResult) {
    results.retain(|(id, _)| *id != c.check);
    results.push((c.check, c));
}

fn with_file(mut p: Problem, file: &str) -> Problem {
    let mut loc = p.location.take().unwrap_or_default();
    if loc.file.is_none() {
        loc.file = Some(file.to_string());
    }
    p.location = Some(loc);
    p
}

fn merge_logs(parts: Vec<(CheckResult, CheckResult)>) -> (CheckResult, CheckResult) {
    if parts.len() == 1 {
        return parts.into_iter().next().expect("one part");
    }
    let n = parts.len();
    let (mut build, mut output) = (Vec::new(), Vec::new());
    for (b, o) in parts {
        build.extend(b.problems);
        output.extend(o.problems);
    }
    let make = |check, problems: Vec<Problem>| CheckResult {
        check,
        status: status_of(&problems),
        problems,
        summary: Some(format!("{n} logs")),
        skipped_reason: None,
        stats: None,
        omitted: None,
    };
    (make(CheckId::Build, build), make(CheckId::Output, output))
}

/// Runs every check the browser can run on the files given and returns
/// `{report, profile}` as JSON.
///
/// # Errors
/// When the input is not valid JSON of the expected shape, or the profile is unknown.
#[allow(clippy::too_many_lines)]
pub fn check_all(input_json: &str) -> Result<String, String> {
    let input: CheckAllInput =
        serde_json::from_str(input_json).map_err(|e| format!("bad input: {e}"))?;
    let logs = of_kind(&input.files, "log");
    let bibs = of_kind(&input.files, "bib");
    let auxes = of_kind(&input.files, "aux");
    let texes = of_kind(&input.files, "tex");
    let names: Vec<String> = input.project.as_ref().map_or_else(
        || input.files.iter().map(|f| f.name.clone()).collect(),
        |p| p.paths.clone(),
    );
    let (chosen, how) = choose_profile(&input.profile, &texes, &names);
    let profile = resolve_profile(ProfileRef::Name(&chosen), venue_profile_data())
        .map_err(|e| e.to_string())?;
    let mut results: Vec<(CheckId, CheckResult)> = Vec::new();

    if !logs.is_empty() {
        let parts = logs
            .iter()
            .map(|l| {
                let a = analyze_log(
                    &l.text,
                    &AnalyzeLogOptions {
                        root: Some(".".to_string()),
                        overfull_threshold_pt: None,
                    },
                );
                (a.build, a.output)
            })
            .collect();
        let (build, output) = merge_logs(parts);
        put(&mut results, build);
        put(&mut results, output);
    }

    if let (Some(facts), Some(name)) = (&input.facts, &input.pdf_name) {
        let out: Vec<Problem> = pdf_output_problems(facts)
            .into_iter()
            .map(|p| with_file(p, name))
            .collect();
        let prev = results
            .iter()
            .find(|(id, _)| *id == CheckId::Output)
            .map(|(_, c)| c.clone());
        let merged = match prev {
            Some(prev) => merge_output(&prev, &out),
            None => CheckResult {
                check: CheckId::Output,
                status: status_of(&out),
                problems: out,
                summary: Some(format!(
                    "{} page{} read",
                    facts.page_count,
                    if facts.page_count == 1 { "" } else { "s" }
                )),
                skipped_reason: None,
                stats: None,
                omitted: None,
            },
        };
        put(&mut results, merged);
        put(&mut results, crate::accessibility_of(facts, &profile));
    }

    if !bibs.is_empty() || !auxes.is_empty() {
        let refs = references_check(&bibs, &auxes, input.ref_results.as_deref(), input.ref_total)?;
        put(&mut results, refs);
    }

    if input.facts.is_some() || !texes.is_empty() || !auxes.is_empty() {
        let aux = auxes
            .iter()
            .map(|a| a.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let tex_files: Vec<TexFile> = texes
            .iter()
            .map(|t| TexFile {
                path: t.name.clone(),
                content: t.text.clone(),
            })
            .collect();
        let log = logs
            .first()
            .map(|l| l.text.as_str())
            .filter(|t| !t.is_empty());
        let ctx = VenueContext {
            facts: input.facts.as_ref(),
            aux: (!auxes.is_empty()).then_some(aux.as_str()),
            tex_files: (!texes.is_empty()).then_some(tex_files.as_slice()),
            log,
            files: input.project.as_ref().map(|p| p.paths.as_slice()),
            review_rounds: input.project.as_ref().map(|p| p.review_rounds.as_slice()),
            ..VenueContext::default()
        };
        put(&mut results, venue_check(&profile, &ctx, input.now_ms));
    }

    let empty_log = input.empty_kinds.iter().any(|k| k == "log");
    let reason = |c: CheckId| -> String {
        match c {
            CheckId::Build => if empty_log && logs.is_empty() {
                "The build log is empty"
            } else {
                "No build log supplied"
            }
            .to_string(),
            CheckId::Output => if input.pdf_error.is_some() {
                "No build log, and the PDF could not be read"
            } else {
                "No build log or PDF supplied"
            }
            .to_string(),
            CheckId::References => "No .bib or .aux file supplied".to_string(),
            CheckId::Accessibility => if input.pdf_error.is_some() {
                "The PDF could not be read"
            } else {
                "No PDF supplied"
            }
            .to_string(),
            CheckId::Venue => "No PDF, .tex or .aux file supplied".to_string(),
            CheckId::Paperlock => String::new(),
        }
    };
    let mut checks: Vec<CheckResult> = CheckId::ALL
        .iter()
        // paperlock runs on the author's machine; the browser has nothing to say about it.
        .filter(|id| **id != CheckId::Paperlock)
        .map(|id| {
            results.iter().find(|(r, _)| r == id).map_or_else(
                || CheckResult {
                    check: *id,
                    status: CheckStatus::Skipped,
                    problems: Vec::new(),
                    summary: None,
                    skipped_reason: Some(reason(*id)),
                    stats: None,
                    omitted: None,
                },
                |(_, c)| c.clone(),
            )
        })
        .collect();
    merge_duplicate_findings(&mut checks);
    let report = Report {
        tool: "overfull".to_string(),
        version: crate::VERSION.to_string(),
        target: Some(input.target),
        assumed: None,
        status: report_status(&checks),
        checks,
    };
    let out = CheckAllOutput {
        report,
        profile: ProfileUsed {
            id: profile.id.clone(),
            name: profile.name.clone(),
            how,
        },
    };
    serde_json::to_string(&out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use overfull_bib::parse_bib;
    use serde_json::json;

    fn problem(key: &str) -> Problem {
        Problem {
            rule: "reference-lookup-failed".into(),
            check: CheckId::References,
            severity: overfull_model::Severity::Warning,
            message: format!("`{key}` could not be checked"),
            location: None,
            detail: None,
            fix: Some("OpenAlex could not answer. Add the DOI or arXiv id to the entry.".into()),
            related: None,
            evidence: None,
            data: json!({ "key": key }).as_object().cloned(),
        }
    }

    #[test]
    fn entries_with_an_identifier_are_pointed_to_the_command_line() {
        let entries = parse_bib(
            "@misc{arx, title = {T}, eprint = {2001.01234}, archiveprefix = {arXiv}}\n\
             @article{withdoi, title = {T}, doi = {10.1000/x}}\n\
             @article{bare, title = {T}}",
        );
        let mut check = CheckResult {
            check: CheckId::References,
            status: CheckStatus::Warn,
            problems: vec![problem("arx"), problem("withdoi"), problem("bare")],
            summary: None,
            skipped_reason: None,
            stats: None,
            omitted: None,
        };
        browser_ref_hints(&mut check, &entries);
        let fix = |i: usize| check.problems[i].fix.clone().unwrap_or_default();
        assert!(fix(0).contains("the browser cannot reach arXiv; run `overfull check`"));
        assert!(fix(1).contains("already has a DOI"));
        assert!(fix(2).contains("Add the DOI"));
    }

    #[allow(clippy::needless_pass_by_value)]
    fn run(profile: &str, files: serde_json::Value) -> serde_json::Value {
        let input = json!({ "profile": profile, "target": "t", "files": files, "nowMs": 0.0 });
        serde_json::from_str(&check_all(&input.to_string()).expect("a report")).expect("json")
    }

    #[test]
    fn the_venue_comes_from_the_sources_when_asked_to_detect_it() {
        let iclr = "\\documentclass{article}\n\\usepackage{iclr2027_conference,times}\n\\begin{document}Text.\\end{document}";
        let out = run(
            "auto",
            json!([{ "name": "main.tex", "kind": "tex", "text": iclr }]),
        );
        assert_eq!(out["profile"]["id"], "iclr-2027");
        let commented = "\\documentclass{article}\n% \\usepackage{iclr2027_conference}\n";
        let out = run(
            "auto",
            json!([{ "name": "main.tex", "kind": "tex", "text": commented }]),
        );
        assert_eq!(out["profile"]["id"], "generic");
        let thesis = "\\documentclass{report}\n\\begin{document}\\chapter{One}\\end{document}";
        let out = run(
            "auto",
            json!([{ "name": "t.tex", "kind": "tex", "text": thesis }]),
        );
        assert_eq!(out["profile"]["id"], "thesis");
        let out = run(
            "thesis",
            json!([{ "name": "main.tex", "kind": "tex", "text": iclr }]),
        );
        assert_eq!(out["profile"]["id"], "thesis");
    }

    #[test]
    fn nothing_supplied_is_skipped_with_a_reason() {
        let out = run("generic", json!([]));
        assert_eq!(out["report"]["status"], "skipped");
        assert_eq!(
            out["report"]["checks"][0]["skippedReason"],
            "No build log supplied"
        );
    }

    #[test]
    fn a_stopped_lookup_says_how_far_it_got() {
        let bib = "@article{a, title = {One}}\n@article{b, title = {Two}}";
        let files = json!([{ "name": "r.bib", "kind": "bib", "text": bib }]);
        let input = json!({
            "profile": "generic", "target": "t", "files": files, "nowMs": 0.0,
            "refResults": [], "refTotal": 2,
        });
        let out: serde_json::Value =
            serde_json::from_str(&check_all(&input.to_string()).expect("report")).expect("json");
        let summary = out["report"]["checks"][2]["summary"]
            .as_str()
            .unwrap_or_default();
        assert!(
            summary.starts_with("Stopped after 0 of 2 references."),
            "{summary}"
        );
    }
}
