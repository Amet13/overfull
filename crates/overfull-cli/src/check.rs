//! `check.ts`: the orchestrator that runs the build log, PDF output facts, references,
//! accessibility and venue checks on a project and returns the report.

use crate::adopt::detect_venue;
use crate::cache::{
    FileCache, MemoryCache, RefCache as CliRefCache, refs_cache_mode, refs_cache_path,
    symlink_on_path,
};
use crate::config::{CHECK_IDS, Config, DEFAULT_IMAGE, load_config, require_main};
use crate::git_remote::{git_remote_owners, git_user_names};
use crate::io::CliError;
use crate::jspath::{basename, dirname, join, relative, resolve};
use crate::pdf_read::read_pdf_facts;
use crate::project::{
    MAX_ENTRIES, Skipped, list_files, list_project_files, read_aux, read_if_exists, read_images,
    read_tex_files, require_regular_file,
};
use crate::safety::{inside_root, inside_root_or_none, is_ci, safe_image};
use crate::supplement::read_supplement;
use crate::tools::{
    Env, WhichOptions, docker_available, docker_image_present, which as which_tool,
};
use crate::verapdf::{DockerTools, run_vera_pdf};
use overfull_bib::{BibEntry, cited_keys, cites_all, parse_bib_with_issues};
use overfull_fix::{locate_query, page_only_problems};
use overfull_log::bibliography::bbl_keys;
use overfull_log::{AnalyzeLogOptions, BibliographySources, analyze_log, attribute_bibliography};
use overfull_model::{
    Assumed, CheckId, CheckResult, CheckStatus, Location, Problem, Report, ReportStatus, Severity,
    report_status, status_of,
};
use overfull_pack::{SupplementOptions, supplement_problems};
use overfull_pdf::{
    AccessibilityOptions, CheckLevel, FigureSeverity, ImageOptions, PdfFacts, VeraPdfInput,
    VeraPdfNotRun, accessibility_check, measured_pdf_problems, pdf_output_problems,
};
use overfull_refs::{
    RefResult, RefsCheckOptions, RefsOptions, bib_issue_problems, missing_keys, refs_check,
    source_cited_keys, verify_entries_parallel,
};
use overfull_report::{merge_duplicate_findings, merge_output, sort_problems};
use overfull_venue::{
    Bbl, ImageFile, Level, MAX_ROUND_BYTES, ProfileData, ProfileError, ProfileRef, ReviewRecords,
    ReviewRound, TexFile, VenueContext, VenueProfile, figure_alt_source_problems, has_venue_rules,
    is_review_round_file, resolve_profile, venue_check, venue_profile_data,
};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

/// What `check` is asked to do (`CheckOptions`).
#[derive(Default)]
#[allow(missing_debug_implementations, clippy::struct_excessive_bools)]
pub struct CheckOptions {
    /// Project directory.
    pub cwd: String,
    /// Path to overfull.yml.
    pub config: Option<String>,
    pub checks: Option<Vec<String>>,
    pub profile: Option<String>,
    pub main: Option<String>,
    pub pdf: Option<String>,
    pub log: Option<String>,
    pub aux: Option<String>,
    pub synctex: Option<String>,
    pub bib: Option<Vec<String>>,
    pub offline: bool,
    pub mailto: Option<String>,
    /// Run veraPDF when installed.
    pub no_verapdf: bool,
    /// Do not cache reference lookups.
    pub no_cache: bool,
    pub project_cache: bool,
    pub refresh: bool,
    pub supplement: Option<String>,
    pub supplement_max_mb: Option<f64>,
    pub supplement_authors: Option<Vec<String>>,
    /// Reference answers kept between runs (`check --watch`), by entry text.
    pub refs_memo: Option<Rc<RefCell<HashMap<String, RefResult>>>>,
    pub progress: Option<Rc<dyn Fn(usize, usize)>>,
    /// `auto` (default), `local` or `docker`.
    pub engine: Option<String>,
    pub image: Option<String>,
    pub env: Env,
    /// The GitHub Action never runs veraPDF itself, so its advice differs.
    pub runner_action: bool,
    /// Do not try to map page-only findings to the source (`locator: null`).
    pub no_locator: bool,
}

pub(crate) fn problem(rule: &str, check: CheckId, severity: Severity, message: String) -> Problem {
    Problem {
        rule: rule.into(),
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

pub(crate) fn skipped(check: CheckId, reason: String) -> CheckResult {
    CheckResult {
        check,
        status: CheckStatus::Skipped,
        problems: Vec::new(),
        summary: None,
        skipped_reason: Some(reason),
        stats: None,
        omitted: None,
    }
}

fn check_id(name: &str) -> Option<CheckId> {
    CheckId::ALL.into_iter().find(|c| {
        serde_json::to_value(c)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .as_deref()
            == Some(name)
    })
}

struct Sources {
    files: Vec<String>,
    truncated: bool,
    tex_files: Vec<TexFile>,
    skipped: Vec<Skipped>,
}

struct Inputs {
    config: Config,
    root: String,
    log_path: String,
    pdf_path: String,
    log: Option<String>,
    aux: Option<String>,
    bcf: Option<String>,
    facts: Option<PdfFacts>,
    facts_error: Option<String>,
    docker: Option<DockerTools>,
    ci: bool,
    sources: Option<Sources>,
}

impl Inputs {
    fn sources(&mut self) -> &Sources {
        if self.sources.is_none() {
            let listed = list_project_files(&self.root, MAX_ENTRIES);
            let mut skipped = Vec::new();
            let tex_files = read_tex_files(&self.root, &listed.files, &mut skipped);
            self.sources = Some(Sources {
                files: listed.files,
                truncated: listed.truncated,
                tex_files,
                skipped,
            });
        }
        self.sources.as_ref().expect("just set")
    }
}

/// A project-relative display path with forward slashes.
fn rel(root: &str, abs: &str) -> String {
    let r = relative(root, abs).replace('\\', "/");
    if r.is_empty() { ".".into() } else { r }
}

fn missing_input_error(what: &str, given: &str, config: &Config) -> CliError {
    let label = match what {
        "pdf" => "PDF",
        "log" => "Log file",
        "aux" => "Aux file",
        _ => "Bibliography file",
    };
    let hint = if what == "bib" {
        " Check the path (relative to the project directory).".to_string()
    } else {
        let dir = if what == "pdf" {
            &config.build.out_dir
        } else {
            &config.build.aux_dir
        };
        let expected = join(dir, &format!("{}.{what}", config.jobname)).replace('\\', "/");
        format!(
            " The jobname is \"{}\" (from {}), so the build writes {expected}. Check the path and the jobname (`jobname:` in overfull.yml, `$jobname` in .latexmkrc), or build the document before this step.",
            config.jobname, config.jobname_source
        )
    };
    CliError::Usage(format!(
        "{label} not found: {given} (given as `{what}`).{hint}"
    ))
}

/// The image `check` may run veraPDF/pdffonts in: `--image`, else $OVERFULL_IMAGE, else the
/// default. Never `build.image` from overfull.yml.
pub fn check_image(image: Option<&str>, env: &Env) -> Result<String, CliError> {
    if let Some(i) = image.filter(|i| !i.is_empty()) {
        return safe_image(i, "--image");
    }
    if let Some(i) = env.get("OVERFULL_IMAGE").filter(|i| !i.is_empty()) {
        return safe_image(i, "OVERFULL_IMAGE");
    }
    Ok(DEFAULT_IMAGE.to_string())
}

fn docker_tools(opts: &CheckOptions, config: &Config) -> Result<Option<DockerTools>, CliError> {
    let engine = opts.engine.as_deref().unwrap_or("auto");
    if engine == "local" {
        return Ok(None);
    }
    let batch = WhichOptions {
        platform: None,
        allow_batch: true,
    };
    if which_tool("verapdf", &opts.env, batch).is_some()
        && which_tool("pdffonts", &opts.env, WhichOptions::default()).is_some()
    {
        return Ok(None);
    }
    if !docker_available(&opts.env) {
        return Ok(None);
    }
    let image = check_image(opts.image.as_deref(), &opts.env)?;
    if engine == "auto" && !docker_image_present(&image) {
        return Ok(None);
    }
    Ok(Some(DockerTools {
        image,
        root: config.root.clone(),
    }))
}

pub(crate) fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

fn gather(opts: &CheckOptions, config: Config, need_pdf: bool) -> Result<Inputs, CliError> {
    let root = config.root.clone();
    let out = config.build.out_dir.clone();
    let aux = config.build.aux_dir.clone();
    // Paths from options (CLI flags, Action inputs) must stay inside the project.
    let log_abs = match &opts.log {
        Some(l) => inside_root(&root, l, "Log file")?,
        None => inside_root(
            &root,
            &join(&aux, &format!("{}.log", config.jobname)),
            "Log file",
        )?,
    };
    let pdf_abs = match &opts.pdf {
        Some(p) => inside_root(&root, p, "PDF")?,
        None => inside_root(
            &root,
            &join(&out, &format!("{}.pdf", config.jobname)),
            "PDF",
        )?,
    };
    if let Some(p) = &opts.pdf
        && need_pdf
        && !exists(&pdf_abs)
    {
        return Err(missing_input_error("pdf", p, &config));
    }
    if let Some(l) = &opts.log
        && !exists(&log_abs)
    {
        return Err(missing_input_error("log", l, &config));
    }
    if let Some(a) = &opts.aux
        && !exists(&inside_root(&root, a, "Aux file")?)
    {
        return Err(missing_input_error("aux", a, &config));
    }
    for b in opts.bib.iter().flatten() {
        if !exists(&inside_root(&root, b, "Bibliography file")?) {
            return Err(missing_input_error("bib", b, &config));
        }
    }
    let mut inputs = Inputs {
        log_path: rel(&root, &log_abs),
        pdf_path: rel(&root, &pdf_abs),
        ci: is_ci(&opts.env),
        root: root.clone(),
        log: None,
        aux: None,
        bcf: None,
        facts: None,
        facts_error: None,
        docker: None,
        sources: None,
        config,
    };
    inputs.log = read_if_exists(&log_abs)?;
    inputs.aux = match &opts.aux {
        Some(a) => read_if_exists(&inside_root(&root, a, "Aux file")?)?,
        None => read_aux(&root, &inputs.config.jobname, &aux)?,
    };
    let bcf = inside_root(
        &root,
        &join(&aux, &format!("{}.bcf", inputs.config.jobname)),
        "Bcf file",
    )?;
    inputs.bcf = read_if_exists(&bcf)?;
    if need_pdf && exists(&pdf_abs) {
        require_regular_file(&pdf_abs)?;
        let selected = opts.checks.as_ref().unwrap_or(&inputs.config.checks);
        if !opts.no_verapdf && selected.iter().any(|c| c == "accessibility") {
            inputs.docker = docker_tools(opts, &inputs.config)?;
        }
        match read_pdf_facts(&pdf_abs, &opts.env, inputs.docker.as_ref()) {
            Ok(f) => inputs.facts = Some(f),
            Err(e) => inputs.facts_error = Some(e),
        }
    }
    Ok(inputs)
}

fn missing_reason(inp: &Inputs, path: &str) -> String {
    if inp.ci {
        format!(
            "No {path} \u{2014} build the document in an earlier workflow step, or set `pdf:`/`log:`"
        )
    } else {
        format!("No {path} \u{2014} run `overfull build` first")
    }
}

fn missing_pdf_reason(inp: &Inputs) -> String {
    if let Some(e) = &inp.facts_error {
        return format!("Could not read {}: {e}", inp.pdf_path);
    }
    missing_reason(inp, &inp.pdf_path)
}

/// Points errors from typeset bibliography entries at the .bib entry. Reads `<jobname>.bbl` and
/// the configured .bib files.
#[must_use]
pub fn bibliography_sources(
    config: &Config,
    bib: &[String],
    tex_files: Option<Vec<TexFile>>,
) -> BibliographySources {
    let root = &config.root;
    let bbl_rel =
        join(&config.build.aux_dir, &format!("{}.bbl", config.jobname)).replace('\\', "/");
    let bbl_text =
        inside_root_or_none(root, &bbl_rel).and_then(|p| read_if_exists(&p).ok().flatten());
    let tex = tex_files.unwrap_or_else(|| {
        let mut skipped = Vec::new();
        read_tex_files(root, &list_files(root), &mut skipped)
    });
    let mut bibs = Vec::new();
    if bbl_text.is_some() {
        for file in bib {
            if let Some(abs) = inside_root_or_none(root, file)
                && let Ok(Some(text)) = read_if_exists(&abs)
            {
                bibs.push((file.clone(), text));
            }
        }
    }
    BibliographySources {
        bbl: bbl_text.map(|t| {
            (
                bbl_rel.strip_prefix("./").unwrap_or(&bbl_rel).to_string(),
                t,
            )
        }),
        bibs,
        tex_files: Some(
            tex.into_iter()
                .map(|t| overfull_log::TexFile {
                    path: t.path,
                    content: t.content,
                })
                .collect(),
        ),
    }
}

fn image_options(profile: &VenueProfile) -> ImageOptions {
    let f = profile.figures.as_ref();
    ImageOptions {
        min_dpi: f
            .and_then(|f| f.min_dpi.as_ref())
            .and_then(serde_json::Number::as_f64),
        min_text_pt: f
            .and_then(|f| f.min_text_pt.as_ref())
            .and_then(serde_json::Number::as_f64),
        severity: f.and_then(|f| f.severity).map(|s| match s {
            overfull_venue::Leftovers::Warn => FigureSeverity::Warn,
            overfull_venue::Leftovers::Error => FigureSeverity::Error,
            overfull_venue::Leftovers::Off => FigureSeverity::Off,
        }),
    }
}

fn build_and_output(inp: &mut Inputs, wanted: &[CheckId]) -> Vec<CheckResult> {
    let mut out = Vec::new();
    let Some(log) = inp.log.clone() else {
        let reason = missing_reason(inp, &inp.log_path);
        if wanted.contains(&CheckId::Build) {
            out.push(skipped(CheckId::Build, reason.clone()));
        }
        if wanted.contains(&CheckId::Output) {
            if let Some(facts) = &inp.facts {
                let mut problems = pdf_output_problems(facts);
                problems.extend(measured_pdf_problems(
                    facts,
                    &image_options(&inp.config.profile),
                ));
                out.push(CheckResult {
                    check: CheckId::Output,
                    status: status_of(&problems),
                    summary: Some(if problems.is_empty() {
                        "No \"??\" or \"[?]\" in the PDF (no log)".to_string()
                    } else {
                        format!("{} problem(s) in the PDF text (no log)", problems.len())
                    }),
                    problems,
                    skipped_reason: None,
                    stats: None,
                    omitted: None,
                });
            } else {
                out.push(skipped(CheckId::Output, reason));
            }
        }
        return out;
    };
    let analyzed = analyze_log(
        &log,
        &AnalyzeLogOptions {
            root: Some(inp.root.clone()),
            overfull_threshold_pt: None,
        },
    );
    let tex = inp.sources().tex_files.clone();
    let src = bibliography_sources(&inp.config, &inp.config.bib.clone(), Some(tex));
    let mut build = analyzed.build;
    build.problems = attribute_bibliography(build.problems, &src);
    let mut output = analyzed.output;
    output.problems = attribute_bibliography(output.problems, &src);
    if wanted.contains(&CheckId::Build) {
        out.push(build);
    }
    if wanted.contains(&CheckId::Output) {
        out.push(match &inp.facts {
            Some(facts) => {
                let mut pdf = pdf_output_problems(facts);
                pdf.extend(measured_pdf_problems(
                    facts,
                    &image_options(&inp.config.profile),
                ));
                merge_output(&output, &pdf)
            }
            None => output,
        });
    }
    out
}

/// `refs-no-contact`: in CI, lookups with no contact e-mail and no OpenAlex key go to
/// CrossRef's public pool, which rate-limits shared runners.
fn no_contact_note(
    env: &Env,
    opts: &CheckOptions,
    contacts: &[Option<&str>],
    entries: usize,
) -> Vec<Problem> {
    if !is_ci(env)
        || opts.offline
        || contacts.iter().any(|c| c.is_some_and(|c| !c.is_empty()))
        || entries == 0
    {
        return Vec::new();
    }
    let mut p = problem(
        "refs-no-contact",
        CheckId::References,
        Severity::Info,
        "Reference lookups ran without a contact e-mail: in CI they are slower, and CrossRef may refuse some (HTTP 429)".into(),
    );
    p.fix = Some("Set OVERFULL_MAILTO from a repository variable, `mailto:` on the Action, or `references.mailto` in overfull.yml".into());
    vec![p]
}

/// The cache the lookups use: a [`CliRefCache`] shared with the lookup code.
struct SharedCache(Rc<RefCell<Box<dyn CliRefCache>>>);

impl overfull_refs::RefCache for SharedCache {
    fn get(&self, key: &str) -> Option<Value> {
        self.0.borrow().get(key)
    }
    fn set(&self, key: &str, value: Value) {
        self.0.borrow_mut().set(key, value);
    }
}

/// The proofback round files, for review-records-in-source (only where the rule runs).
fn review_rounds(config: &Config, files: &[String], always: bool) -> Vec<ReviewRound> {
    let p = &config.profile;
    if !always
        && (p.review_records == Some(ReviewRecords::Ignore)
            || !(p.arxiv == Some(true) || p.anonymous == Some(true)))
    {
        return Vec::new();
    }
    let mut rounds = Vec::new();
    for path in files.iter().filter(|f| is_review_round_file(f)).take(50) {
        let Some(abs) = inside_root_or_none(&config.root, path) else {
            continue;
        };
        match std::fs::metadata(&abs) {
            Ok(m) if usize::try_from(m.len()).is_ok_and(|n| n <= MAX_ROUND_BYTES) => {}
            _ => continue,
        }
        if let Ok(Some(text)) = read_if_exists(&abs) {
            rounds.push(ReviewRound {
                path: path.clone(),
                text,
            });
        }
    }
    rounds
}

struct BibRead {
    entries: Vec<BibEntry>,
    parse_problems: Vec<Problem>,
    missing_files: Vec<String>,
    outside: Vec<String>,
}

fn read_bibs(opts: &CheckOptions, inp: &Inputs, bib_files: &[String]) -> Result<BibRead, CliError> {
    let config = &inp.config;
    let root = &inp.root;
    let mut read = BibRead {
        entries: Vec::new(),
        parse_problems: Vec::new(),
        missing_files: Vec::new(),
        outside: Vec::new(),
    };
    // Paths the user gave (--bib, `bib:`) must be inside the project; paths found inside the
    // main file are only skipped, with a note, when they are not.
    let discovered = opts.bib.is_none() && config.bib_discovered;
    for file in bib_files {
        let abs = if discovered {
            inside_root_or_none(root, file)
        } else {
            Some(inside_root(root, file, "Bibliography file")?)
        };
        let Some(abs) = abs else {
            read.outside.push(file.clone());
            continue;
        };
        let Some(text) = read_if_exists(&abs)? else {
            read.missing_files.push(file.clone());
            continue;
        };
        let parsed = parse_bib_with_issues(&text);
        for mut e in parsed.entries {
            e.file = Some(file.clone());
            read.entries.push(e);
        }
        read.parse_problems
            .extend(bib_issue_problems(&parsed.issues, Some(file)));
    }
    Ok(read)
}

/// Entries looked up at once: enough to keep every index busy.
const REFS_WORKERS: usize = 8;

/// A line on stderr every few seconds of a slow reference check.
fn slow_progress() -> Rc<dyn Fn(usize, usize)> {
    let last = std::cell::Cell::new(std::time::Instant::now());
    Rc::new(move |done, total| {
        if last.get().elapsed().as_secs() >= 5 {
            last.set(std::time::Instant::now());
            eprintln!("checked {done} of {total} references");
        }
    })
}

fn memo_key(e: &BibEntry) -> String {
    json!([e.file.clone().unwrap_or_default(), e.raw]).to_string()
}

/// An answer worth keeping for the next run: not offline, not a failed or partial lookup.
fn keepable(r: &RefResult) -> bool {
    r.reason.as_deref() != Some("offline")
        && r.status != "error"
        && (r.status != "unverifiable" || r.reason.as_deref() == Some("skipped by author"))
}

fn verify_with_memo(
    entries: &[BibEntry],
    opts: &RefsOptions,
    memo: Option<&Rc<RefCell<HashMap<String, RefResult>>>>,
) -> Result<Vec<RefResult>, CliError> {
    let run = |es: &[BibEntry]| -> Result<Vec<RefResult>, CliError> {
        verify_entries_parallel(
            es,
            opts,
            &|| Box::new(overfull_refs::ureq_client::UreqHttp::new()),
            REFS_WORKERS,
        )
        .map_err(|e| CliError::Internal(format!("{e:?}")))
    };
    let Some(memo) = memo else {
        return run(entries);
    };
    let todo: Vec<BibEntry> = entries
        .iter()
        .filter(|e| !memo.borrow().contains_key(&memo_key(e)))
        .cloned()
        .collect();
    let fresh = if todo.is_empty() {
        Vec::new()
    } else {
        run(&todo)?
    };
    for (e, r) in todo.iter().zip(&fresh) {
        if keepable(r) {
            memo.borrow_mut().insert(memo_key(e), r.clone());
        }
    }
    let mut next = 0;
    let mut out = Vec::new();
    for e in entries {
        if next < todo.len()
            && todo[next].key == e.key
            && todo[next].raw == e.raw
            && todo[next].file == e.file
            && todo[next].line == e.line
        {
            out.push(fresh[next].clone());
            next += 1;
            continue;
        }
        let mut kept = memo.borrow().get(&memo_key(e)).cloned().expect("memoized");
        kept.location = if e.line > 0 {
            let mut l = Map::new();
            l.insert("line".into(), json!(e.line));
            if let Some(f) = e.file.as_ref().filter(|f| !f.is_empty()) {
                l.insert("file".into(), json!(f));
            }
            Some(Value::Object(l))
        } else {
            None
        };
        out.push(kept);
    }
    Ok(out)
}

fn references(inp: &mut Inputs, opts: &CheckOptions) -> Result<CheckResult, CliError> {
    let root = inp.root.clone();
    let bib_files = opts.bib.clone().unwrap_or_else(|| inp.config.bib.clone());
    if bib_files.is_empty() {
        return Ok(skipped(
            CheckId::References,
            "No .bib file found (set `bib:` in overfull.yml)".into(),
        ));
    }
    let read = read_bibs(opts, inp, &bib_files)?;
    let outside_problems: Vec<Problem> = read
        .outside
        .iter()
        .map(|f| {
            let mut p = problem(
                "bib-outside-project",
                CheckId::References,
                Severity::Warning,
                format!("References in {f} were not checked: it is outside the project directory"),
            );
            p.fix = Some("Pass it explicitly with `--bib` from a directory that contains it, or move it into the project.".into());
            p.data = Some(Map::from_iter([("file".to_string(), json!(f))]));
            p
        })
        .collect();
    if read.missing_files.len() + read.outside.len() == bib_files.len() {
        if read.outside.is_empty() {
            return Ok(skipped(
                CheckId::References,
                format!(
                    "Bibliography not found: looked for {} in the project. The references check needs the .bib file (`pack` alone uses a prebuilt .bbl); name it with `--bib` or `bib:` in overfull.yml",
                    read.missing_files.join(", ")
                ),
            ));
        }
        return Ok(CheckResult {
            check: CheckId::References,
            status: CheckStatus::Warn,
            problems: outside_problems,
            summary: Some(format!(
                "No bibliography inside the project was checked{}",
                if read.missing_files.is_empty() {
                    String::new()
                } else {
                    format!(" (not found: {})", read.missing_files.join(", "))
                }
            )),
            skipped_reason: None,
            stats: None,
            omitted: None,
        });
    }
    // Read .aux and .bcf separately: each has its own syntax.
    let sources: Vec<String> = [inp.aux.clone(), inp.bcf.clone()]
        .into_iter()
        .flatten()
        .filter(|t| !t.is_empty())
        .collect();
    // \nocite{*}: every entry is cited, so every entry is verified.
    let cite_all = sources.iter().any(|t| cites_all(t));
    let mut cited: Vec<String> = Vec::new();
    for t in &sources {
        for k in cited_keys(t) {
            if !cited.contains(&k) {
                cited.push(k);
            }
        }
    }
    // A build that stopped early leaves an .aux without the later citations, or with none:
    // that must not count as "nothing is cited", so every entry is checked.
    let stopped = inp
        .log
        .as_deref()
        .is_some_and(|l| l.contains("==> Fatal error occurred"));
    let keys = ((cite_all || !cited.is_empty()) && !stopped).then_some(cited);
    let to_verify: Vec<BibEntry> = match &keys {
        Some(k) if !cite_all => read
            .entries
            .iter()
            .filter(|e| k.iter().any(|c| c.eq_ignore_ascii_case(&e.key)))
            .cloned()
            .collect(),
        _ => read.entries.clone(),
    };
    let mut extra: Vec<Problem> = outside_problems;
    extra.extend(read.parse_problems.clone());
    if let Some(k) = &keys {
        let tex = inp.sources().tex_files.clone();
        let mut k = k.clone();
        // A key the .bbl defines may come from a .bib file that was not read.
        if !(read.missing_files.is_empty() && read.outside.is_empty())
            && let Some((_, bbl)) = bibliography_sources(&inp.config, &[], Some(Vec::new())).bbl
        {
            let typeset: std::collections::HashSet<String> = bbl_keys(&bbl).into_iter().collect();
            k.retain(|key| !typeset.contains(key));
        }
        extra.extend(missing_keys(&k, &read.entries, Some(&tex)));
    } else if read.missing_files.is_empty() && read.outside.is_empty() {
        // Not built yet: read the citations from the sources. A source file that the paper
        // does not use may cite anything, so these are warnings.
        let tex = inp.sources().tex_files.clone();
        let cited = source_cited_keys(&tex);
        extra.extend(
            missing_keys(&cited, &read.entries, Some(&tex))
                .into_iter()
                .map(|mut p| {
                    p.severity = Severity::Warning;
                    p
                }),
        );
    }
    for f in &read.missing_files {
        let mut p = problem(
            "bib-file-missing",
            CheckId::References,
            Severity::Error,
            format!("Bibliography file not found: {f}"),
        );
        p.fix = Some("Fix the path in `bib:` (overfull.yml) or in `\\addbibresource`".into());
        extra.push(p);
    }
    let env = &opts.env;
    let mut cache: Option<Rc<RefCell<Box<dyn CliRefCache>>>> = None;
    if !opts.no_cache {
        let mode = refs_cache_mode(opts.project_cache, env);
        let path = refs_cache_path(&root, mode, env);
        let project = mode == "project";
        if inp.config.references.cache == "project" && !project {
            let mut p = problem(
                "refs-cache-ignored",
                CheckId::References,
                Severity::Info,
                "Ignored `references.cache: project` in overfull.yml: a project cannot choose to trust its own cache".into(),
            );
            p.fix = Some("Use `--project-cache` or set OVERFULL_REFS_CACHE=project in your environment if you want the cache in .overfull/.".into());
            extra.push(p);
        }
        let link = if project {
            symlink_on_path(&root, &path)
        } else {
            None
        };
        let memory = || -> Rc<RefCell<Box<dyn CliRefCache>>> {
            Rc::new(RefCell::new(Box::new(MemoryCache::default())))
        };
        if project && is_ci(env) {
            // A project-located cache is repository content: in CI it must never mark
            // references as verified.
            cache = Some(memory());
            if exists(&path) || link.is_some() {
                let mut p = problem(
                    "refs-cache-ignored",
                    CheckId::References,
                    Severity::Info,
                    format!(
                        "Ignored {}: in CI a reference cache inside the project is not trusted",
                        rel(&root, &path)
                    ),
                );
                p.fix = Some(
                    "Nothing to do in CI. Keep `.overfull/` out of git (add it to .gitignore)."
                        .into(),
                );
                extra.push(p);
            }
        } else if let Some(link) = link {
            cache = Some(memory());
            let mut p = problem(
                "refs-cache-ignored",
                CheckId::References,
                Severity::Info,
                format!(
                    "Ignored {}: {} is a symlink, so the cache may be a file from the repository",
                    rel(&root, &path),
                    rel(&root, &link)
                ),
            );
            p.fix = Some("Replace the symlink with a real directory, or drop `--project-cache` / OVERFULL_REFS_CACHE=project.".into());
            extra.push(p);
        } else {
            cache = Some(Rc::new(RefCell::new(Box::new(FileCache::new(&path)))));
        }
    }
    let mailto = opts
        .mailto
        .clone()
        .or_else(|| inp.config.references.mailto.clone())
        .or_else(|| env.get("OVERFULL_MAILTO").cloned());
    let openalex_key = env.get("OPENALEX_API_KEY").cloned();
    let semantic_key = env.get("SEMANTIC_SCHOLAR_API_KEY").cloned();
    extra.extend(no_contact_note(
        env,
        opts,
        &[mailto.as_deref(), openalex_key.as_deref()],
        to_verify.len(),
    ));
    let nonempty = |v: Option<String>| v.filter(|s| !s.is_empty());
    let refs_options = RefsOptions {
        mailto: nonempty(mailto),
        openalex_key: nonempty(openalex_key),
        semantic_scholar_key: nonempty(semantic_key),
        cache: cache
            .as_ref()
            .map(|c| Rc::new(SharedCache(Rc::clone(c))) as Rc<dyn overfull_refs::RefCache>),
        refresh: opts.refresh,
        on_progress: opts.progress.clone().or_else(|| Some(slow_progress())),
        offline: opts.offline,
        ignore: inp.config.references.ignore.clone(),
        require_provenance: inp.config.references.require_cite,
        // The CLI asks CrossRef about retractions; the core library leaves it off by default.
        check_retractions: true,
        ..RefsOptions::default()
    };
    let results = verify_with_memo(&to_verify, &refs_options, opts.refs_memo.as_ref())?;
    if let Some(c) = &cache {
        c.borrow_mut().save();
    }
    let rounds = review_rounds_for(inp);
    let mut check_opts = RefsCheckOptions {
        entries: Some(to_verify),
        extra,
        require_provenance: inp.config.references.require_cite,
        ..RefsCheckOptions::default()
    };
    if let Some((r, t)) = rounds {
        check_opts.review_rounds = r.into_iter().map(|r| (r.path, r.text)).collect();
        check_opts.tex_files = t;
    }
    if inp.config.references.report_uncited
        && let Some(k) = &keys
        && !cite_all
    {
        check_opts.report_uncited = true;
        check_opts.cited_keys = Some(k.clone());
    }
    let mut result = refs_check(&results, &check_opts);
    if keys.is_none() {
        result.summary = Some(
            format!(
                "{} \u{2014} all entries checked (no finished build to tell which are cited)",
                result.summary.clone().unwrap_or_default()
            )
            .trim()
            .to_string(),
        );
    }
    if result.status == CheckStatus::Skipped
        && result.problems.iter().any(|p| p.severity != Severity::Info)
    {
        // Offline: lookups skipped, but missing keys and parse errors still count.
        result.status = status_of(&result.problems);
    }
    Ok(result)
}

/// The round files and sources for `reviewer-flagged-reference`; none when there is no
/// `.proofback/`.
fn review_rounds_for(inp: &mut Inputs) -> Option<(Vec<ReviewRound>, Vec<TexFile>)> {
    let (files, tex) = {
        let s = inp.sources();
        (s.files.clone(), s.tex_files.clone())
    };
    let rounds = review_rounds(&inp.config, &files, true);
    if rounds.is_empty() {
        None
    } else {
        Some((rounds, tex))
    }
}

fn build_failed(inp: &Inputs, results: &[CheckResult]) -> bool {
    if let Some(b) = results.iter().find(|r| r.check == CheckId::Build) {
        return b.status == CheckStatus::Fail;
    }
    inp.log.as_ref().is_some_and(|log| {
        analyze_log(
            log,
            &AnalyzeLogOptions {
                root: Some(inp.root.clone()),
                overfull_threshold_pt: None,
            },
        )
        .build
        .status
            == CheckStatus::Fail
    })
}

fn verapdf_not_run(opts: &CheckOptions) -> VeraPdfNotRun {
    if opts.runner_action {
        return VeraPdfNotRun {
            could_run: false,
            message: Some("veraPDF did not run in this step".into()),
            fix: Some("Full PDF/UA validation needs veraPDF; run the template workflow (Docker) or install veraPDF on the runner".into()),
        };
    }
    VeraPdfNotRun {
        could_run: opts.engine.as_deref() != Some("local") && docker_available(&opts.env),
        message: None,
        fix: None,
    }
}

fn accessibility(inp: &mut Inputs, opts: &CheckOptions, results: &[CheckResult]) -> CheckResult {
    let level = match inp.config.profile.accessibility {
        Some(Level::Required) | None => CheckLevel::Required,
        Some(Level::Recommended) => CheckLevel::Recommended,
        Some(Level::Off) => CheckLevel::Off,
    };
    // `accessibility ?? 'recommended'` in the TypeScript.
    let level = if inp.config.profile.accessibility.is_none() {
        CheckLevel::Recommended
    } else {
        level
    };
    if level == CheckLevel::Off {
        return skipped(
            CheckId::Accessibility,
            format!("Accessibility is off for profile {}", inp.config.profile.id),
        );
    }
    let Some(facts) = inp.facts.clone() else {
        return skipped(CheckId::Accessibility, missing_pdf_reason(inp));
    };
    let mut verapdf = VeraPdfInput::Unset;
    if !opts.no_verapdf {
        verapdf = match run_vera_pdf(
            &join(&inp.root, &inp.pdf_path),
            &opts.env,
            facts.pdfua,
            inp.docker.as_ref(),
        ) {
            Some(r) => VeraPdfInput::Result(r),
            None => VeraPdfInput::NotAvailable,
        };
    }
    let sev = if level == CheckLevel::Required {
        Severity::Error
    } else {
        Severity::Warning
    };
    let tex = inp.sources().tex_files.clone();
    let source_figure_problems = if tex.is_empty() {
        Vec::new()
    } else {
        figure_alt_source_problems(&tex, sev)
    };
    let not_run = matches!(verapdf, VeraPdfInput::NotAvailable).then(|| verapdf_not_run(opts));
    accessibility_check(
        &facts,
        &AccessibilityOptions {
            verapdf,
            level,
            source_figure_problems,
            build_failed: build_failed(inp, results),
            vera_pdf_not_run: not_run.unwrap_or_default(),
        },
    )
}

/// `<main>.bbl` for the arXiv checks (its biblatex format line), when the project has it.
fn arxiv_bbl(config: &Config, files: &[String]) -> Option<(String, String)> {
    if config.profile.arxiv != Some(true) {
        return None;
    }
    let re = regex::Regex::new(r"(?i)\.tex$").expect("static pattern");
    let path = re.replace(&config.main, ".bbl").into_owned();
    if !files.contains(&path) {
        return None;
    }
    let abs = inside_root_or_none(&config.root, &path)?;
    let text = read_if_exists(&abs).ok().flatten()?;
    Some((path, text))
}

fn now_ms() -> f64 {
    #[allow(clippy::cast_precision_loss)]
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

fn venue(inp: &mut Inputs) -> CheckResult {
    let config_main = inp.config.main.clone();
    // Without the PDF and without the main file there is no document to judge: .tex files
    // lying around (a folder of templates, a parent directory) are not this project.
    if inp.facts.is_none() && !exists(&join(&inp.root, &config_main)) {
        return skipped(CheckId::Venue, missing_pdf_reason(inp));
    }
    let (files, truncated, tex_files, skipped_files) = {
        let s = inp.sources();
        (
            s.files.clone(),
            s.truncated,
            s.tex_files.clone(),
            s.skipped.clone(),
        )
    };
    let config = &inp.config;
    let bbl = arxiv_bbl(config, &files);
    let rounds = review_rounds(config, &files, false);
    let anonymous = config.profile.anonymous == Some(true);
    let (owners, names, images): (Vec<String>, Vec<String>, Vec<ImageFile>) = if anonymous {
        (
            git_remote_owners(&config.root),
            git_user_names(&config.root),
            read_images(&config.root, &files, &inp.pdf_path),
        )
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let ctx = VenueContext {
        facts: inp.facts.as_ref(),
        aux: inp.aux.as_deref(),
        log: inp.log.as_deref(),
        tex_files: Some(&tex_files),
        files: Some(&files),
        main: Some(&config_main),
        bbl: bbl.as_ref().map(|(p, t)| Bbl { path: p, text: t }),
        review_rounds: (!rounds.is_empty()).then_some(rounds.as_slice()),
        repo_owners: anonymous.then_some(owners.as_slice()),
        git_user_names: anonymous.then_some(names.as_slice()),
        images: anonymous.then_some(images.as_slice()),
    };
    let mut result = venue_check(&config.profile, &ctx, now_ms());
    // A profile without venue rules says so; building the PDF would not change that.
    if result.status == CheckStatus::Skipped
        && inp.facts.is_none()
        && has_venue_rules(&config.profile)
    {
        return skipped(CheckId::Venue, missing_pdf_reason(inp));
    }
    for f in &skipped_files {
        let mut p = problem(
            "tex-file-skipped",
            CheckId::Venue,
            Severity::Info,
            format!("{} was not read: {}", f.path, f.reason),
        );
        p.location = Some(Location {
            file: Some(f.path.clone()),
            ..Location::default()
        });
        result.problems.push(p);
    }
    if truncated {
        result.problems.push(truncated_problem());
        result.status = status_of(&result.problems);
    }
    result
}

/// The project walk stopped early: say so, never pass on a partial read in silence.
fn truncated_problem() -> Problem {
    let mut p = problem(
        "project-files-truncated",
        CheckId::Venue,
        Severity::Warning,
        format!(
            "The project folder has more than {MAX_ENTRIES} files and folders; Overfull read the ones nearest the top, so sources deeper down may not be checked"
        ),
    );
    p.fix = Some("Move data sets, environments and build output out of the project folder, or run Overfull in the folder that holds the paper".into());
    p
}

/// Adds the supplement findings to the venue result (creating it when the venue check did not
/// run).
fn add_supplement(results: &mut Vec<CheckResult>, root: &str, opts: &CheckOptions) {
    let path = resolve(&opts.cwd, opts.supplement.as_deref().unwrap_or_default());
    let problems = match read_supplement(&path) {
        Err(p) => vec![*p],
        Ok(entries) => {
            let mut authors = opts.supplement_authors.clone().unwrap_or_default();
            authors.extend(git_user_names(root));
            supplement_problems(
                &entries,
                &SupplementOptions {
                    max_bytes: opts.supplement_max_mb.map(|mb| mb * 1_000_000.0),
                    authors: Some(authors),
                },
            )
        }
    };
    let at = if let Some(i) = results.iter().position(|r| r.check == CheckId::Venue) {
        i
    } else {
        results.push(CheckResult {
            check: CheckId::Venue,
            status: CheckStatus::Pass,
            problems: Vec::new(),
            summary: None,
            skipped_reason: None,
            stats: None,
            omitted: None,
        });
        results.len() - 1
    };
    let r = &mut results[at];
    if r.status == CheckStatus::Skipped {
        r.skipped_reason = None;
        r.status = CheckStatus::Pass;
    }
    r.problems.extend(problems);
    r.status = status_of(&r.problems);
}

/// Gives page-only PDF findings a source file and line through the locator when a SyncTeX file
/// and the locator are there. The Rust binary has no locator (proofback is a Node package), so
/// the results stay as they are, with one info note (`pdf-source-unlocated`) that names what
/// was missing.
fn locate_sources(inp: &mut Inputs, results: &mut [CheckResult], opts: &CheckOptions) {
    let report = Report {
        tool: String::new(),
        version: String::new(),
        target: None,
        assumed: None,
        status: ReportStatus::Pass,
        checks: results.to_vec(),
    };
    let asked: Vec<(usize, usize)> = page_only_problems(&report)
        .into_iter()
        .filter(|(c, i)| locate_query(&report.checks[*c].problems[*i]).is_some())
        .collect();
    if asked.is_empty() {
        return;
    }
    let n = asked.len();
    let pdf_dir = dirname(&inp.pdf_path);
    let base = basename(&inp.pdf_path);
    let jobname = regex::Regex::new(r"(?i)\.pdf$")
        .expect("static pattern")
        .replace(&base, "")
        .into_owned();
    let synctex_rel = match &opts.synctex {
        Some(s) => relative(&inp.root, &resolve(&opts.cwd, s)).replace('\\', "/"),
        None => join(&pdf_dir, &format!("{jobname}.synctex.gz")),
    };
    let mut note = |missing: &str, why: &str| {
        let host = results
            .iter()
            .position(|r| r.check == CheckId::Output)
            .unwrap_or(asked[0].0);
        let mut p = problem(
            "pdf-source-unlocated",
            results[host].check,
            Severity::Info,
            format!(
                "{n} PDF finding{} a page only: {missing}",
                if n == 1 { " has" } else { "s have" }
            ),
        );
        p.fix = Some(why.to_string());
        p.data = Some(Map::from_iter([("missing".to_string(), json!(missing))]));
        results[host].problems.push(p);
    };
    let synctex_abs = inside_root_or_none(&inp.root, &synctex_rel);
    match synctex_abs {
        Some(a) if exists(&a) => {}
        _ => {
            note(
                &format!("no SyncTeX file ({synctex_rel})"),
                "Build with `overfull build` (it passes `-synctex=1`), or pass `--synctex <file>`.",
            );
            return;
        }
    }
    let readable = std::fs::read(join(&inp.root, &inp.pdf_path)).is_ok()
        && inside_root_or_none(&inp.root, &synctex_rel).is_some_and(|a| std::fs::read(a).is_ok());
    if !readable {
        note(
            "the locator failed",
            "The findings keep their page. Report this with the PDF and SyncTeX file if it repeats.",
        );
        return;
    }
    // Sources are read as the TypeScript does before it asks for the locator.
    let _ = inp.sources();
    match crate::locator::load_proofback() {
        None => note(
            "proofback is not installed",
            "Install proofback (https://github.com/Amet13/proofback) next to overfull; it maps a PDF position to the source with the SyncTeX file.",
        ),
        Some(_) => note(
            "the locator failed",
            "The findings keep their page. Report this with the PDF and SyncTeX file if it repeats.",
        ),
    }
}

/// Without overfull.yml, the venue profile `init --here` would choose. Returns how it was
/// chosen, for the report.
fn assume_venue(config: &mut Config) -> Result<String, CliError> {
    let (profile, how) = detect_venue(&config.root, &config.main);
    if profile != config.profile.id {
        config.profile = resolve_with(&config.venue, &profile)?;
        config.checks = config
            .profile
            .checks
            .clone()
            .unwrap_or_else(|| CHECK_IDS.iter().map(|c| (*c).to_string()).collect());
    }
    Ok(how)
}

fn resolve_with(venue: &Map<String, Value>, extends: &str) -> Result<VenueProfile, CliError> {
    let mut data = venue.clone();
    data.insert("extends".into(), Value::String(extends.to_string()));
    let data: ProfileData = serde_json::from_value(Value::Object(data))
        .map_err(|e| CliError::Internal(e.to_string()))?;
    resolve_profile(ProfileRef::Inline(&data), venue_profile_data()).map_err(|e| match e {
        ProfileError::Unknown { message, .. } => CliError::Usage(message),
        other @ ProfileError::Cycle { .. } => CliError::Usage(other.to_string()),
    })
}

/// Runs the selected checks on a project and returns the Report.
pub fn run_check(opts: &CheckOptions) -> Result<Report, CliError> {
    let cwd = &opts.cwd;
    let mut config = load_config(cwd, opts.config.as_deref(), &opts.env, opts.main.as_deref())?;
    if let Some(p) = &opts.profile {
        config.profile = resolve_with(&config.venue, p)?;
    }
    let profile_how = if config.file.is_some() || opts.profile.is_some() {
        None
    } else {
        Some(assume_venue(&mut config)?)
    };
    let selected: Vec<String> = opts.checks.clone().unwrap_or_else(|| config.checks.clone());
    let wanted: Vec<CheckId> = selected.iter().filter_map(|c| check_id(c)).collect();
    // A references-only run reads .bib files and does not need to know the main file.
    if selected.iter().any(|c| c != "references") {
        require_main(&config)?;
    }
    let need_pdf = wanted
        .iter()
        .any(|c| matches!(c, CheckId::Output | CheckId::Accessibility | CheckId::Venue));
    let mut inp = gather(opts, config, need_pdf)?;
    let mut results = build_and_output(&mut inp, &wanted);
    if wanted.contains(&CheckId::References) {
        let r = references(&mut inp, opts)?;
        results.push(r);
    }
    if wanted.contains(&CheckId::Accessibility) {
        let r = accessibility(&mut inp, opts, &results);
        results.push(r);
    }
    if wanted.contains(&CheckId::Venue) {
        results.push(venue(&mut inp));
    }
    // Without a list of checks from the author, a project that uses paperlock gets it too.
    let by_default = opts.checks.is_none() && !inp.config.checks_listed;
    if by_default || wanted.contains(&CheckId::Paperlock) {
        let env = if opts.env.is_empty() {
            crate::tools::process_env()
        } else {
            opts.env.clone()
        };
        let asked = opts
            .checks
            .as_ref()
            .is_some_and(|c| c.iter().any(|c| c == "paperlock"));
        results.extend(crate::paperlock::check(
            &inp.root,
            &inp.config.main,
            &env,
            asked,
        ));
    }
    if opts.supplement.is_some() {
        add_supplement(&mut results, &inp.root, opts);
    }
    results.sort_by_key(|r| CheckId::ALL.iter().position(|c| *c == r.check));
    merge_duplicate_findings(&mut results);
    if !opts.no_locator {
        locate_sources(&mut inp, &mut results, opts);
    }
    for r in &mut results {
        r.problems = sort_problems(&r.problems).into_iter().cloned().collect();
    }
    let config = &inp.config;
    let target = if exists(&join(&config.root, &inp.pdf_path)) {
        inp.pdf_path.clone()
    } else {
        config.main.clone()
    };
    let assumed = config.file.is_none().then(|| Assumed {
        main: config.main.clone(),
        main_source: config.main_source.clone(),
        jobname: config.jobname.clone(),
        profile: config.profile.id.clone(),
        profile_how: profile_how.clone(),
        bib: config.bib.clone(),
    });
    Ok(Report {
        tool: "overfull".into(),
        version: crate::data::cli().version.clone(),
        target: Some(target),
        assumed,
        status: report_status(&results),
        checks: results,
    })
}
