//! The browser entry of Overfull: the checks that need no file system and no network
//! (the build and output checks of a log) and the report formats, behind a small
//! string-in, string-out API that `wasm-bindgen` exposes to the site.
//!
//! The plain Rust functions (`check_log`, `render`) are what the tests call; the
//! `wasm` module only wraps them for JavaScript.

use overfull_bib::{cited_keys, parse_bib_with_issues};
use overfull_log::{AnalyzeLogOptions, analyze_log};
use overfull_model::{CheckResult, CheckStatus, Report, Severity, report_status, status_of};
use overfull_pdf::{
    AccessibilityOptions, CheckLevel, PdfFacts, VeraPdfInput, accessibility_check,
    extract_pdf_facts,
};
use overfull_refs::check::{RefsCheckOptions, missing_keys, refs_check};
use overfull_refs::http::{HttpGet, ManualClock, RawResponse, Request, TransportError};
use overfull_refs::options::RefsOptions;
use overfull_refs::verify::verify_entries;
use overfull_report::{
    HtmlOptions, HumanOptions, MarkdownOptions, format_html, format_human, format_json,
    format_markdown,
};
use overfull_venue::{
    Level, ProfileRef, ReviewRound, TexFile, VenueContext, VenueProfile, resolve_profile,
    venue_check, venue_profile_data,
};
use std::rc::Rc;

pub mod browser;

/// The version of the tool, as `overfull --version` prints it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Checks one build log and returns the report as JSON (the `--json` shape).
/// `target` names the checked file in the report.
pub fn check_log(text: &str, target: &str) -> String {
    let analysis = analyze_log(
        text,
        &AnalyzeLogOptions {
            root: None,
            overfull_threshold_pt: None,
        },
    );
    let checks = vec![analysis.build, analysis.output];
    let report = Report {
        tool: "overfull".to_string(),
        version: VERSION.to_string(),
        target: Some(target.to_string()),
        assumed: None,
        status: report_status(&checks),
        checks,
    };
    format_json(&report)
}

/// An input file of `check_references`: a name and its text.
#[derive(Debug, serde::Deserialize)]
pub struct InputFile {
    pub name: String,
    pub text: String,
}

/// A file as the browser passes it: `kind` is `bib` or `aux`.
#[derive(Debug, serde::Deserialize)]
pub struct KindedFile {
    pub name: String,
    pub kind: String,
    pub text: String,
}

/// The transport of an offline run: it is never asked.
pub(crate) struct NoNetwork;

impl HttpGet for NoNetwork {
    fn get(&self, _req: &Request<'_>) -> Result<RawResponse, TransportError> {
        Err(TransportError::Network("offline".to_string()))
    }
}

/// The offline references check of the browser (`runBrowserCheck` without lookups): the `.bib`
/// files are parsed, the keys the `.aux` files cite are matched against them, and nothing is
/// looked up. Returns the `references` check as JSON (the `--json` shape of one check).
///
/// # Errors
/// When the report cannot be written as JSON.
pub fn check_references(bibs: &[InputFile], auxes: &[InputFile]) -> Result<String, String> {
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
    let mut cited: Vec<String> = Vec::new();
    for a in auxes {
        for k in cited_keys(&a.text) {
            if !cited.contains(&k) {
                cited.push(k);
            }
        }
    }
    let result = if bibs.is_empty() {
        overfull_model::CheckResult {
            check: overfull_model::CheckId::References,
            status: CheckStatus::Skipped,
            problems: Vec::new(),
            summary: None,
            skipped_reason: Some(format!(
                "{} cited keys found; add the .bib file to check them",
                cited.len()
            )),
            stats: None,
            omitted: None,
        }
    } else {
        let extra = if cited.is_empty() {
            Vec::new()
        } else {
            missing_keys(&cited, &entries, None)
        };
        let to_check: Vec<_> = if cited.is_empty() {
            entries.clone()
        } else {
            entries
                .iter()
                .filter(|e| cited.contains(&e.key))
                .cloned()
                .collect()
        };
        let opts = RefsOptions {
            offline: true,
            ..RefsOptions::default()
        };
        let offline = verify_entries(
            &to_check,
            &opts,
            Box::new(NoNetwork),
            Rc::new(ManualClock::new(0.0)),
        )
        .map_err(|e| format!("{e:?}"))?;
        let mut check = refs_check(
            &offline,
            &RefsCheckOptions {
                entries: Some(entries.clone()),
                issues,
                bib_file: bibs.first().map(|b| b.name.clone()),
                extra,
                ..RefsCheckOptions::default()
            },
        );
        let note = format!(
            "Online verification is off: {} of {} entries parsed, none looked up",
            to_check.len(),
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
        check
    };
    serde_json::to_string_pretty(&result).map_err(|e| e.to_string())
}

/// What the venue check reads, as the browser passes it (`venueCheck`'s `VenueContext`).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct VenueInput {
    /// Venue profile id (`neurips-2026`, `generic`, …).
    profile: String,
    #[serde(default)]
    facts: Option<PdfFacts>,
    #[serde(default)]
    aux: Option<String>,
    #[serde(default)]
    tex_files: Option<Vec<TexFile>>,
    #[serde(default)]
    log: Option<String>,
    #[serde(default)]
    files: Option<Vec<String>>,
    #[serde(default)]
    review_rounds: Option<Vec<ReviewRound>>,
}

/// The venue check of the browser: resolves the profile by id and runs the venue rules on the
/// facts, `.aux` text, TeX sources, log and file list given. `now_ms` is the current time in
/// milliseconds since the epoch. Returns the `venue` check as JSON (the `--json` shape).
///
/// # Errors
/// When the input is not valid JSON of the expected shape, the profile is unknown, or the
/// result cannot be written as JSON.
pub fn check_venue(input_json: &str, now_ms: f64) -> Result<String, String> {
    let input: VenueInput =
        serde_json::from_str(input_json).map_err(|e| format!("bad venue input: {e}"))?;
    let profile = resolve_profile(ProfileRef::Name(&input.profile), venue_profile_data())
        .map_err(|e| e.to_string())?;
    let ctx = VenueContext {
        facts: input.facts.as_ref(),
        aux: input.aux.as_deref(),
        tex_files: input.tex_files.as_deref(),
        files: input.files.as_deref(),
        review_rounds: input.review_rounds.as_deref(),
        log: input.log.as_deref(),
        ..VenueContext::default()
    };
    let result = venue_check(&profile, &ctx, now_ms);
    serde_json::to_string_pretty(&result).map_err(|e| e.to_string())
}

/// What the accessibility check of the browser reads.
#[derive(Debug, serde::Deserialize)]
struct AccessibilityInput {
    /// Venue profile id; its `accessibility` level sets the strictness.
    profile: String,
    facts: PdfFacts,
}

/// The accessibility check of the browser (`accessibilityCheck` with veraPDF unavailable, then
/// `browserAccessibility`): the PDF facts are judged at the level the profile asks for, and the
/// "veraPDF did not run" note says it does not run in the browser. Returns the `accessibility`
/// check as JSON.
///
/// # Errors
/// When the input is not valid JSON of the expected shape, the profile is unknown, or the
/// result cannot be written as JSON.
pub fn check_accessibility(input_json: &str) -> Result<String, String> {
    let input: AccessibilityInput =
        serde_json::from_str(input_json).map_err(|e| format!("bad accessibility input: {e}"))?;
    let profile = resolve_profile(ProfileRef::Name(&input.profile), venue_profile_data())
        .map_err(|e| e.to_string())?;
    let result = accessibility_of(&input.facts, &profile);
    serde_json::to_string_pretty(&result).map_err(|e| e.to_string())
}

/// The accessibility check of the browser for resolved `facts` and `profile`.
pub(crate) fn accessibility_of(facts: &PdfFacts, profile: &VenueProfile) -> CheckResult {
    let level = match profile.accessibility {
        Some(Level::Required) | None => CheckLevel::Required,
        Some(Level::Recommended) => CheckLevel::Recommended,
        Some(Level::Off) => CheckLevel::Off,
    };
    let mut result = accessibility_check(
        facts,
        &AccessibilityOptions {
            verapdf: VeraPdfInput::NotAvailable,
            level,
            ..AccessibilityOptions::default()
        },
    );
    for p in &mut result.problems {
        if p.rule == "verapdf-not-run" {
            p.severity = Severity::Info;
            p.message = "veraPDF does not run in the browser. Full PDF/UA validation runs in `overfull check`.".to_string();
        }
    }
    let counted = result
        .problems
        .iter()
        .filter(|p| p.severity != Severity::Info)
        .count();
    result.status = status_of(&result.problems);
    result.summary = Some(if counted == 0 {
        "Tagged, language and title set".to_string()
    } else {
        format!(
            "{counted} accessibility problem{}",
            if counted == 1 { "" } else { "s" }
        )
    });
    result
}

/// Reads the facts of a PDF from its bytes (`extractPdfFacts` of the TypeScript, which uses
/// pdf.js in the browser) and returns them as JSON, the `facts` input of `check_venue` and
/// `check_accessibility`.
///
/// # Errors
/// When the bytes are not a readable PDF.
pub fn pdf_facts(data: &[u8]) -> Result<String, String> {
    let facts = extract_pdf_facts(data).map_err(|e| e.to_string())?;
    serde_json::to_string(&facts).map_err(|e| e.to_string())
}

/// Renders a JSON report (from `check_log` or `overfull check --json`) as
/// `json`, `markdown`, `html` or `human`.
pub fn render(report_json: &str, format: &str) -> Result<String, String> {
    let report: Report =
        serde_json::from_str(report_json).map_err(|e| format!("not an Overfull report: {e}"))?;
    match format {
        "json" => Ok(format_json(&report)),
        "markdown" => Ok(format_markdown(&report, &MarkdownOptions::default())),
        "html" => Ok(format_html(&report, &HtmlOptions::default())),
        "terminal" => Ok(format_human(
            &report,
            HumanOptions {
                color: false,
                verbose: false,
            },
        )),
        "human" => Ok(format_human(
            &report,
            HumanOptions {
                color: false,
                verbose: true,
            },
        )),
        other => Err(format!(
            "unknown format \"{other}\"; use json, markdown, html, terminal or human"
        )),
    }
}

/// The rule registry (`overfull explain --list --json`), from the data the CLI is built with.
static CLI_DATA: &str = include_str!("../../overfull-cli/data/cli.json");

fn every_rule() -> Vec<serde_json::Map<String, serde_json::Value>> {
    let data: serde_json::Value = serde_json::from_str(CLI_DATA).unwrap_or_default();
    data.get("rules")
        .and_then(serde_json::Value::as_array)
        .map(|rules| {
            rules
                .iter()
                .filter_map(|r| r.as_object().cloned())
                .collect()
        })
        .unwrap_or_default()
}

/// Every rule as a JSON array of `{id, check, severity, title, summary, fix, corpus?}`.
pub fn rules() -> String {
    serde_json::to_string(&every_rule()).unwrap_or_else(|_| "[]".to_string())
}

/// One rule as JSON, or `None`. `verapdf-8-2-5-26` is the generic veraPDF rule explained for
/// that clause (`overfull explain`).
pub fn rule(id: &str) -> Option<String> {
    let all = every_rule();
    let by_id = |want: &str| {
        all.iter()
            .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(want))
    };
    let found = if let Some(r) = by_id(id) {
        r.clone()
    } else {
        let clause = id.strip_prefix("verapdf-").filter(|c| {
            c.starts_with(|ch: char| ch.is_ascii_digit())
                && c.chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        })?;
        let mut out = by_id("verapdf")?.clone();
        let clause = clause.replace('-', ".");
        out.insert("id".into(), id.into());
        if let Some(info) = overfull_pdf::vera_pdf_clause_info(&clause) {
            out.insert(
                "title".into(),
                format!("PDF/UA clause {clause}: {} (veraPDF)", info.title).into(),
            );
            out.insert("summary".into(), info.summary.into());
            out.insert("fix".into(), info.fix.into());
        } else {
            out.insert(
                "title".into(),
                format!("PDF/UA clause {clause} failed (veraPDF)").into(),
            );
        }
        out
    };
    serde_json::to_string(&found).ok()
}

/// The veraPDF clause families with a page of their own, as JSON.
pub fn vera_pdf_clauses() -> String {
    serde_json::to_string(overfull_pdf::vera_pdf_clauses()).unwrap_or_else(|_| "[]".to_string())
}

/// The profiles `overfull check --profile` takes, for the page's menu: the built-in ones, then
/// the venues by name, as `{general: [{id, name}], venues: [{id, name}]}`.
pub fn profiles() -> String {
    let general: Vec<serde_json::Value> = overfull_venue::builtin_profiles()
        .into_iter()
        .map(|p| serde_json::json!({ "id": p.id, "name": p.name }))
        .collect();
    let mut venues: Vec<(String, String)> = venue_profile_data()
        .0
        .iter()
        .map(|(id, d)| (id.clone(), d.name.clone().unwrap_or_else(|| id.clone())))
        .collect();
    venues.sort_by_key(|v| v.1.to_lowercase());
    let venues: Vec<serde_json::Value> = venues
        .into_iter()
        .map(|(id, name)| serde_json::json!({ "id": id, "name": name }))
        .collect();
    serde_json::json!({ "general": general, "venues": venues }).to_string()
}

mod wasm {
    use wasm_bindgen::prelude::*;

    /// The version of the tool.
    #[wasm_bindgen]
    pub fn version() -> String {
        super::VERSION.to_string()
    }

    /// Checks a build log; returns the JSON report.
    #[wasm_bindgen(js_name = checkLog)]
    pub fn check_log(text: &str, target: &str) -> String {
        super::check_log(text, target)
    }

    /// The offline references check. `files` is a JSON array of `{name, kind, text}` with kind
    /// `bib` or `aux`; returns the check as JSON and throws on a bad input.
    #[wasm_bindgen(js_name = checkReferences)]
    pub fn check_references(files: &str) -> Result<String, JsError> {
        let all: Vec<super::KindedFile> =
            serde_json::from_str(files).map_err(|e| JsError::new(&format!("bad files: {e}")))?;
        let pick = |kind: &str| -> Vec<super::InputFile> {
            all.iter()
                .filter(|f| f.kind == kind)
                .map(|f| super::InputFile {
                    name: f.name.clone(),
                    text: f.text.clone(),
                })
                .collect()
        };
        super::check_references(&pick("bib"), &pick("aux")).map_err(|e| JsError::new(&e))
    }

    /// The venue check. `input` is JSON: `{profile, facts?, aux?, texFiles?, log?, files?,
    /// reviewRounds?}`; `now_ms` is `Date.now()`. Returns the check as JSON; throws on a bad input.
    #[wasm_bindgen(js_name = checkVenue)]
    pub fn check_venue(input: &str, now_ms: f64) -> Result<String, JsError> {
        super::check_venue(input, now_ms).map_err(|e| JsError::new(&e))
    }

    /// The accessibility check of the PDF facts. `input` is JSON `{profile, facts}`. Returns the
    /// check as JSON; throws on a bad input.
    #[wasm_bindgen(js_name = checkAccessibility)]
    pub fn check_accessibility(input: &str) -> Result<String, JsError> {
        super::check_accessibility(input).map_err(|e| JsError::new(&e))
    }

    /// The facts of a PDF, as JSON for `checkVenue` and `checkAccessibility`; throws when the
    /// bytes are not a readable PDF.
    #[wasm_bindgen(js_name = pdfFacts)]
    pub fn pdf_facts(data: &[u8]) -> Result<String, JsError> {
        super::pdf_facts(data).map_err(|e| JsError::new(&e))
    }

    /// Renders a JSON report as `json`, `markdown`, `html` or `human`; throws on a bad input.
    #[wasm_bindgen]
    pub fn render(report_json: &str, format: &str) -> Result<String, JsError> {
        super::render(report_json, format).map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen]
    extern "C" {
        /// `overfullSyncGet(url, accept, headersJson, firstByteMs, totalMs)`: one blocking GET
        /// (a synchronous request in a worker); returns `{status, body, contentType,
        /// retryAfter}` or `{error: "timeout-first" | "timeout-total" | "network", message}`.
        #[wasm_bindgen(js_name = overfullSyncGet)]
        fn js_sync_get(
            url: &str,
            accept: &str,
            headers: &str,
            first_byte_ms: f64,
            total_ms: f64,
        ) -> String;
        #[wasm_bindgen(js_name = overfullNow)]
        fn js_now() -> f64;
        #[wasm_bindgen(js_name = overfullSleep)]
        fn js_sleep(ms: f64);
    }

    struct JsHttp;

    impl overfull_refs::http::HttpGet for JsHttp {
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        fn get(
            &self,
            req: &overfull_refs::http::Request<'_>,
        ) -> Result<overfull_refs::http::RawResponse, overfull_refs::http::TransportError> {
            use overfull_refs::http::{RawResponse, TransportError};
            let headers = serde_json::to_string(req.headers).unwrap_or_else(|_| "[]".into());
            let answer = js_sync_get(
                req.url,
                req.accept,
                &headers,
                req.first_byte_ms as f64,
                req.total_ms as f64,
            );
            let v: serde_json::Value = serde_json::from_str(&answer)
                .map_err(|e| TransportError::Network(format!("bad transport answer: {e}")))?;
            if let Some(kind) = v.get("error").and_then(|e| e.as_str()) {
                return Err(match kind {
                    "timeout-first" => TransportError::Timeout { total: false },
                    "timeout-total" => TransportError::Timeout { total: true },
                    _ => TransportError::Network(
                        v.get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("network error")
                            .to_string(),
                    ),
                });
            }
            let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            Ok(RawResponse {
                status: v
                    .get("status")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as u16,
                body: text("body"),
                content_type: text("contentType"),
                retry_after: v
                    .get("retryAfter")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
            })
        }
    }

    struct JsClock;

    impl overfull_refs::http::Clock for JsClock {
        fn now_ms(&self) -> f64 {
            js_now()
        }
        fn sleep_ms(&self, ms: f64) {
            js_sleep(ms);
        }
    }

    /// Every check the browser can run on the files given: JSON in, `{report, profile}` out.
    #[wasm_bindgen(js_name = checkAll)]
    pub fn check_all(input: &str) -> Result<String, JsError> {
        super::browser::check_all(input).map_err(|e| JsError::new(&e))
    }

    /// How many entries the online lookups go through for these files (a JSON file list).
    #[wasm_bindgen(js_name = referencesToCheck)]
    pub fn references_to_check(files: &str) -> Result<usize, JsError> {
        super::browser::references_to_check(files).map_err(|e| JsError::new(&e))
    }

    /// Looks up `count` entries from `start`; returns the results as JSON. Needs the page to
    /// define `overfullSyncGet`, `overfullNow` and `overfullSleep`.
    #[wasm_bindgen(js_name = verifyReferences)]
    pub fn verify_references(
        files: &str,
        start: usize,
        count: usize,
        options: &str,
    ) -> Result<String, JsError> {
        super::browser::verify_references(
            files,
            start,
            count,
            options,
            Box::new(JsHttp),
            std::rc::Rc::new(JsClock),
        )
        .map_err(|e| JsError::new(&e))
    }

    /// A proofback round file, whose text the venue check reads.
    #[wasm_bindgen(js_name = isReviewRoundFile)]
    pub fn is_review_round_file(path: &str) -> bool {
        overfull_venue::is_review_round_file(path)
    }

    /// Every rule as JSON.
    #[wasm_bindgen]
    pub fn rules() -> String {
        super::rules()
    }

    /// One rule as JSON, or `undefined`.
    #[wasm_bindgen]
    pub fn rule(id: &str) -> Option<String> {
        super::rule(id)
    }

    /// The veraPDF clause families as JSON.
    #[wasm_bindgen(js_name = veraPdfClauses)]
    pub fn vera_pdf_clauses() -> String {
        super::vera_pdf_clauses()
    }

    /// The profile menu as JSON.
    #[wasm_bindgen]
    pub fn profiles() -> String {
        super::profiles()
    }
}
