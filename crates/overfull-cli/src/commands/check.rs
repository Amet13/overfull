//! `commands/check.ts`: check the built document, print the report in one format, write more
//! with `--write`, and with `--watch` check again whenever the log, PDF, `.aux` or a `.bib`
//! changes.

use super::backend::note_project;
use super::fix::{proposal_patches, read_source};
use crate::args::{Opt, Value as ArgValue, list, parse};
use crate::check::{CheckOptions, run_check};
use crate::closest::closest;
use crate::config::{load_config, locate_project, parse_checks};
use crate::data;
use crate::explain::every_rule;
use crate::io::{CliError, Io, use_color};
use crate::jspath::{relative, resolve};
use crate::report::{REPORT_FORMATS, RenderOptions, exit_code_for, render_report};
use crate::safety::{ReportTarget, is_ci, report_target, write_report};
use overfull_model::Report;
use overfull_refs::RefResult;
use overfull_report::{HumanOptions, ProposedFix, format_human, limit_problems, only_rules};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Set by Ctrl-C (or a test) to end `--watch` with the last exit code.
pub static STOP: AtomicBool = AtomicBool::new(false);

/// The terminal report shows the first 10 problems of a rule that has more than 20.
const COLLAPSE_KEEP: f64 = 10.0;
const COLLAPSE_ABOVE: u32 = 20;

struct FileArgs {
    main: Option<String>,
    pdf: Option<String>,
    log: Option<String>,
    aux: Option<String>,
    bib: Vec<String>,
    only_bib: bool,
}

fn usage<T>(message: String) -> Result<T, CliError> {
    Err(CliError::Usage(message))
}

/// `--supplement`, `--supplement-max-mb` and `--supplement-author` as check options.
fn supplement_options(p: &crate::args::Parsed, opts: &mut CheckOptions) -> Result<(), CliError> {
    let Some(path) = p.str("supplement").filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let mb_text = p.str("supplement-max-mb");
    let mb = mb_text.map(js_number);
    if let (Some(mb), Some(text)) = (mb, mb_text)
        && mb.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
    {
        return usage(format!(
            "--supplement-max-mb takes a number above 0, got \"{text}\""
        ));
    }
    let authors: Vec<String> = multi(p, "supplement-author")
        .iter()
        .flat_map(|a| {
            a.split(',')
                .map(|x| crate::text::js_trim(x).to_string())
                .collect::<Vec<_>>()
        })
        .filter(|a| !a.is_empty())
        .collect();
    opts.supplement = Some(path.to_string());
    opts.supplement_max_mb = mb;
    if !authors.is_empty() {
        opts.supplement_authors = Some(authors);
    }
    Ok(())
}

/// JavaScript `Number(text)` for the cases a size takes: plain decimals, else NaN.
fn js_number(text: &str) -> f64 {
    let t = crate::text::js_trim(text);
    if t.is_empty() {
        return 0.0;
    }
    if t.eq_ignore_ascii_case("infinity") || t == "+Infinity" {
        return f64::INFINITY;
    }
    if t.chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
        || t.contains('_')
    {
        return match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
            Some(h) => i64::from_str_radix(h, 16).map_or(f64::NAN, |n| n as f64),
            None => f64::NAN,
        };
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

fn multi(p: &crate::args::Parsed, name: &str) -> Vec<String> {
    match p.values.get(name) {
        Some(ArgValue::List(l)) => l.clone(),
        Some(ArgValue::Str(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// Sorts positional files by extension and merges them with the --main/--pdf/--log/--aux/--bib
/// flags.
fn classify_files(
    positionals: &[String],
    p: &crate::args::Parsed,
    rebase: &dyn Fn(&str) -> String,
) -> Result<FileArgs, CliError> {
    let mut out = FileArgs {
        main: None,
        pdf: None,
        log: None,
        aux: None,
        bib: list(p.str("bib"))
            .unwrap_or_default()
            .iter()
            .map(|b| rebase(b))
            .collect(),
        only_bib: false,
    };
    for k in ["main", "pdf", "log", "aux"] {
        if let Some(v) = p.str(k).filter(|v| !v.is_empty()) {
            let slot = match k {
                "main" => &mut out.main,
                "pdf" => &mut out.pdf,
                "log" => &mut out.log,
                _ => &mut out.aux,
            };
            *slot = Some(rebase(v));
        }
    }
    let mut positional_bib = Vec::new();
    let mut others = 0;
    for typed in positionals {
        let path = rebase(typed);
        let ext = path
            .rsplit_once('.')
            .filter(|(_, e)| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(|(_, e)| e.to_ascii_lowercase());
        if ext.as_deref() == Some("bib") {
            positional_bib.push(path);
            continue;
        }
        let key = match ext.as_deref() {
            Some("tex") => "main",
            Some("pdf") => "pdf",
            Some("log") => "log",
            Some("aux") => "aux",
            _ => {
                return usage(format!(
                    "Cannot check \"{typed}\": expected a .tex, .bib, .log, .pdf or .aux file.\nRun `overfull check --help` for usage."
                ));
            }
        };
        let slot = match key {
            "main" => &mut out.main,
            "pdf" => &mut out.pdf,
            "log" => &mut out.log,
            _ => &mut out.aux,
        };
        if let Some(prev) = slot.as_ref() {
            return usage(format!(
                "Two {} files given ({prev} and {path}). Check one at a time.",
                if key == "main" {
                    "main .tex".to_string()
                } else {
                    format!(".{key}")
                }
            ));
        }
        *slot = Some(path);
        others += 1;
    }
    out.only_bib = !positional_bib.is_empty()
        && others == 0
        && p.str("main").is_none_or(str::is_empty)
        && !p.values.contains_key("main")
        && !p.values.contains_key("pdf")
        && !p.values.contains_key("log")
        && !p.values.contains_key("aux");
    out.bib.extend(positional_bib);
    Ok(out)
}

/// `--write format=file` (repeatable): the extra report files one run writes.
fn write_targets(
    p: &crate::args::Parsed,
    cwd: &str,
    rebase: &dyn Fn(&str) -> String,
) -> Result<Vec<(String, ReportTarget)>, CliError> {
    let mut out = Vec::new();
    for item in multi(p, "write") {
        let at = item.find('=');
        let (format, file) = match at {
            Some(i) => (&item[..i], &item[i + 1..]),
            None => ("", ""),
        };
        if at.is_none_or(|i| i < 1) || file.is_empty() || !REPORT_FORMATS.contains(&format) {
            return usage(format!(
                "--write takes format=file with format one of {}; got \"{item}\"",
                REPORT_FORMATS.join(", ")
            ));
        }
        out.push((
            format.to_string(),
            report_target(cwd, &rebase(file), "--write file")?,
        ));
    }
    Ok(out)
}

/// Where the Markdown report sends a reader for the items it leaves out: another file the same
/// run writes, else none.
fn full_report_of(writes: &[(String, ReportTarget)], cwd: &str) -> Option<String> {
    let full = ["html", "json", "sarif"]
        .iter()
        .find_map(|f| writes.iter().find(|(wf, _)| wf == f))?;
    let path = if full.1.in_project {
        relative(cwd, &full.1.path)
    } else {
        full.1.path.clone()
    };
    Some(format!("Every item is in `{}`.", path.replace('`', "'")))
}

/// `--rule id` (repeatable, or comma-separated): known rule ids, or none when not given.
fn rules_of(p: &crate::args::Parsed) -> Result<Option<Vec<String>>, CliError> {
    let values = multi(p, "rule");
    if values.is_empty() {
        return Ok(None);
    }
    let ids: Vec<String> = values
        .iter()
        .flat_map(|v| {
            v.split(',')
                .map(|x| crate::text::js_trim(x).to_string())
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .collect();
    let known: Vec<&str> = every_rule()
        .iter()
        .filter_map(|r| r.get("id").and_then(Value::as_str))
        .collect();
    for id in &ids {
        if known.contains(&id.as_str()) {
            continue;
        }
        let hint = closest(id, &known)
            .map(|h| format!("; did you mean \"{h}\"?"))
            .unwrap_or_default();
        return usage(format!(
            "Unknown rule \"{id}\"{hint}. `overfull explain` lists them"
        ));
    }
    Ok(Some(ids))
}

/// `--max-problems N`: a whole number of at least 1, or none when not given.
fn max_problems_of(value: Option<&str>) -> Result<Option<f64>, CliError> {
    let Some(v) = value else { return Ok(None) };
    let ok = !v.is_empty()
        && v.len() <= 6
        && v.chars().all(|c| c.is_ascii_digit())
        && !v.starts_with('0');
    if !ok {
        return usage(format!(
            "--max-problems takes a whole number of at least 1, got \"{v}\""
        ));
    }
    Ok(Some(v.parse::<f64>().unwrap_or(0.0)))
}

fn check_options() -> Vec<Opt> {
    vec![
        Opt::string("checks"),
        Opt::string("profile"),
        Opt::flag("offline"),
        Opt::flag("refresh"),
        Opt::flag("project-cache"),
        Opt::string("fail-on"),
        Opt::string("max-problems"),
        Opt::string("rule").multiple(),
        Opt::flag("json"),
        Opt::flag("markdown"),
        Opt::flag("annotations"),
        Opt::flag("sarif"),
        Opt::flag("html"),
        Opt::flag("with-fixes"),
        Opt::flag("gcc"),
        Opt::string("write").multiple(),
        Opt::flag("verbose").short('v'),
        Opt::flag("watch"),
        Opt::string("main"),
        Opt::string("pdf"),
        Opt::string("log"),
        Opt::string("aux"),
        Opt::string("synctex"),
        Opt::string("bib"),
        Opt::string("mailto"),
        Opt::flag("no-verapdf"),
        Opt::string("supplement"),
        Opt::string("supplement-max-mb"),
        Opt::string("supplement-author").multiple(),
        Opt::string("engine"),
        Opt::string("image"),
        Opt::string("config"),
    ]
}

/// One run of the check and its output.
struct Run<'a> {
    io: &'a Io,
    p: &'a crate::args::Parsed,
    cwd: String,
    files: FileArgs,
    checks_arg: Option<Vec<String>>,
    machine: bool,
    formats: Vec<&'static str>,
    writes: Vec<(String, ReportTarget)>,
    only_rule_ids: Option<Vec<String>>,
    max_problems: Option<f64>,
    fail_on: String,
    engine: String,
    rebase: Box<dyn Fn(&str) -> String + 'a>,
    memo: Option<Rc<RefCell<HashMap<String, RefResult>>>>,
    progress: Option<Rc<dyn Fn(usize, usize)>>,
    supplement: CheckOptions,
}

impl Run<'_> {
    fn once(&self, offline: bool) -> Result<i32, CliError> {
        let (io, p) = (self.io, self.p);
        let mut opts = CheckOptions {
            cwd: self.cwd.clone(),
            env: io.env.clone(),
            config: p
                .str("config")
                .filter(|c| !c.is_empty())
                .map(str::to_string),
            main: self.files.main.clone(),
            pdf: self.files.pdf.clone(),
            log: self.files.log.clone(),
            aux: self.files.aux.clone(),
            synctex: p
                .str("synctex")
                .filter(|s| !s.is_empty())
                .map(|s| (self.rebase)(s)),
            bib: (!self.files.bib.is_empty()).then(|| self.files.bib.clone()),
            mailto: p
                .str("mailto")
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            offline,
            refresh: p.flag("refresh"),
            project_cache: p.flag("project-cache"),
            no_verapdf: p.flag("no-verapdf"),
            engine: Some(self.engine.clone()),
            image: p.str("image").filter(|s| !s.is_empty()).map(str::to_string),
            refs_memo: self.memo.clone(),
            progress: self.progress.clone(),
            supplement: self.supplement.supplement.clone(),
            supplement_max_mb: self.supplement.supplement_max_mb,
            supplement_authors: self.supplement.supplement_authors.clone(),
            ..CheckOptions::default()
        };
        if let Some(c) = &self.checks_arg {
            let v = Value::Array(c.iter().cloned().map(Value::String).collect());
            opts.checks = Some(parse_checks(&v, "--checks", "--checks")?);
        }
        if let Some(pr) = p.str("profile").filter(|s| !s.is_empty()) {
            opts.profile = Some(pr.to_string());
        }
        let report = run_check(&opts)?;
        if !self.machine
            && let Some(a) = &report.assumed
        {
            if a.main_source == "default" && report.status == overfull_model::ReportStatus::Skipped
            {
                io.err(&format!(
                    "No {} here and no other LaTeX document found. Run in the project folder, or name the main file: `overfull check paper.tex`.\n",
                    a.main
                ));
            } else {
                io.err(&format!(
                    "No overfull.yml: assuming main {}{}, profile {}{}. Run `overfull init --here` to save these settings.\n",
                    a.main,
                    if a.main_source == "detected" {
                        " (the only document here)"
                    } else {
                        ""
                    },
                    a.profile,
                    a.profile_how
                        .as_ref()
                        .map(|h| format!(" ({h})"))
                        .unwrap_or_default()
                ));
            }
        }
        let view = match &self.only_rule_ids {
            Some(ids) => only_rules(&report, ids),
            None => report.clone(),
        };
        let shown = match self.max_problems {
            Some(m) => limit_problems(&view, m, None),
            None => view,
        };
        let full_report = full_report_of(&self.writes, &self.cwd);
        let fixes: Vec<ProposedFix> = if p.flag("with-fixes") {
            let problems: Vec<_> = report
                .checks
                .iter()
                .flat_map(|c| c.problems.iter().cloned())
                .collect();
            proposal_patches(&problems, &|f| read_source(&self.cwd, f))
                .into_iter()
                .map(|q| ProposedFix {
                    rule: q.rule,
                    file: q.file,
                    line: q.line,
                    diff: q.diff,
                })
                .collect()
        } else {
            Vec::new()
        };
        let render = |format: &str| {
            render_report(
                &shown,
                format,
                &RenderOptions {
                    cwd: self.cwd.clone(),
                    env: io.env.clone(),
                    config_path: p
                        .str("config")
                        .filter(|c| !c.is_empty())
                        .map(str::to_string),
                    main: self.files.main.clone(),
                    full_report: full_report.clone(),
                    fixes: Some(fixes.clone()),
                    ..RenderOptions::default()
                },
            )
            .unwrap_or_default()
        };
        for (format, target) in &self.writes {
            write_report(target, &render(format))?;
        }
        if let Some(f) = self.formats.first() {
            io.out(&render(f));
        } else {
            // A rule repeated hundreds of times (undefined references in a draft) would bury
            // the rest: the terminal shows its first ones and how to list them all.
            let all =
                self.max_problems.is_some() || self.only_rule_ids.is_some() || p.flag("verbose");
            let human: Report = if all {
                shown
            } else {
                limit_problems(&shown, COLLAPSE_KEEP, Some(COLLAPSE_ABOVE))
            };
            let mut human = human;
            if !all && self.checks_arg.is_none() {
                summarize_advice(&mut human);
            }
            io.out(&format_human(
                &human,
                HumanOptions {
                    color: use_color(io),
                    verbose: p.flag("verbose"),
                },
            ));
        }
        Ok(exit_code_for(&report, &self.fail_on))
    }
}

pub fn check_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    let p = parse(args, &check_options(), "check")?;
    if p.flag("help") {
        io.out(data::cli().help("check").unwrap_or_default());
        return Ok(0);
    }
    let fail_on = p.str("fail-on").unwrap_or("error").to_string();
    if !["error", "warning", "never"].contains(&fail_on.as_str()) {
        return usage(format!(
            "--fail-on must be error, warning or never, got \"{fail_on}\""
        ));
    }
    let max_problems = max_problems_of(p.str("max-problems"))?;
    let only_rule_ids = rules_of(&p)?;
    let formats: Vec<&'static str> = REPORT_FORMATS
        .iter()
        .copied()
        .filter(|f| p.flag(f))
        .collect();
    if formats.len() > 1 {
        return usage(format!(
            "Choose one output format, not {}",
            formats
                .iter()
                .map(|f| format!("--{f}"))
                .collect::<Vec<_>>()
                .join(" and ")
        ));
    }
    let engine = p.str("engine").unwrap_or("auto").to_string();
    if !["auto", "local", "docker"].contains(&engine.as_str()) {
        return usage(format!(
            "--engine must be auto, local or docker, got \"{engine}\""
        ));
    }
    // `check <folder>` is `check` run in that folder, so paths in options are read from it.
    let mut positionals = p.positionals.clone();
    let folder = match positionals.as_slice() {
        [one] => Some(resolve(&io.cwd, one)).filter(|d| Path::new(d).is_dir()),
        _ => None,
    };
    let in_folder = folder.map(|cwd| {
        positionals.clear();
        Io {
            cwd,
            env: io.env.clone(),
            stdout: io.stdout.clone(),
            stderr: io.stderr.clone(),
            ..*io
        }
    });
    let io = in_folder.as_ref().unwrap_or(io);
    // Run from a subfolder, the project is the folder of the nearest overfull.yml above.
    let location = locate_project(&io.cwd, p.str("config").filter(|c| !c.is_empty()));
    let cwd = location.root.clone();
    let rebase = {
        let loc = location.clone();
        move |s: &str| loc.rebase(s)
    };
    let files = classify_files(&positionals, &p, &rebase)?;
    let checks_arg =
        list(p.str("checks")).or_else(|| files.only_bib.then(|| vec!["references".to_string()]));
    let machine = !formats.is_empty();
    if p.flag("with-fixes") && !p.flag("html") && multi(&p, "write").is_empty() {
        return usage("--with-fixes goes with --html or --write html=file".into());
    }
    let writes = write_targets(&p, &cwd, &rebase)?;
    note_project(io, &location);
    if p.flag("watch") && machine {
        return usage("--watch prints the human report; leave out --json, --markdown, --annotations, --sarif, --html and --gcc".into());
    }
    let progress: Option<Rc<dyn Fn(usize, usize)>> =
        if machine || is_ci(&io.env) || !io.stderr_is_tty {
            None
        } else {
            let sink = io.stderr.clone();
            Some(Rc::new(move |done, total| {
                let text = if done >= total {
                    "\r\u{1b}[K".to_string()
                } else {
                    format!("\rreferences {done}/{total}")
                };
                (sink.borrow_mut())(&text);
            }))
        };
    // check --watch keeps each entry's last answer, so an offline re-run does not forget them.
    let memo = p
        .flag("watch")
        .then(|| Rc::new(RefCell::new(HashMap::new())));
    let mut supplement = CheckOptions::default();
    supplement_options(&p, &mut supplement)?;
    let run = Run {
        io,
        p: &p,
        cwd: cwd.clone(),
        files,
        checks_arg,
        machine,
        formats,
        writes,
        only_rule_ids,
        max_problems,
        fail_on,
        engine,
        rebase: Box::new(rebase),
        memo,
        progress,
        supplement,
    };
    let offline = p.flag("offline");
    if !p.flag("watch") {
        return run.once(offline);
    }
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(config) = load_config(
        &cwd,
        p.str("config").filter(|c| !c.is_empty()),
        &io.env,
        None,
    ) {
        dirs = vec![config.build.out_dir, config.build.aux_dir];
    }
    watch(io, &cwd, &dirs, &run, offline)
}

fn mtime_ms(meta: &fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

fn is_watched(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [".log", ".pdf", ".aux", ".bcf", ".bib"]
        .iter()
        .any(|e| l.ends_with(e))
}

/// Files whose change starts a new check, as path to "mtime:size". Folders whose name starts
/// with a dot are skipped, except the build folders in `dirs` (relative to `root`).
#[must_use]
pub fn watched_state(root: &str, dirs: &[String]) -> BTreeMap<String, String> {
    fn walk(dir: &str, depth: u32, out: &mut BTreeMap<String, String>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let p = format!("{dir}/{name}");
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 3 {
                    walk(&p, depth + 1, out);
                }
            } else if ft.is_file()
                && is_watched(&name)
                && let Ok(m) = fs::metadata(&p)
            {
                out.insert(p, format!("{}:{}", mtime_ms(&m), m.len()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, 0, &mut out);
    let unique: BTreeSet<&String> = dirs.iter().collect();
    for d in unique {
        if d != "." && d.split('/').any(|part| part.starts_with('.')) {
            walk(&resolve(root, d), 0, &mut out);
        }
    }
    out
}

/// What changed between two states: anything, and whether a .bib file did.
#[must_use]
pub fn changes(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) -> (bool, bool) {
    let (mut any, mut bib) = (false, false);
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for key in keys {
        if before.get(key) == after.get(key) {
            continue;
        }
        any = true;
        if key.to_ascii_lowercase().ends_with(".bib") {
            bib = true;
        }
    }
    (any, bib)
}

fn clock_time() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let day = secs % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, (day / 60) % 60, day % 60)
}

fn watch(
    io: &Io,
    root: &str,
    dirs: &[String],
    run: &Run<'_>,
    offline: bool,
) -> Result<i32, CliError> {
    let interval = io
        .env_var("OVERFULL_WATCH_INTERVAL_MS")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(1000);
    // Ctrl-C ends the watch with the last exit code.
    STOP.store(false, Ordering::SeqCst);
    let _ = ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst));
    let mut code = run.once(offline)?;
    let mut state = watched_state(root, dirs);
    io.err("Watching the log, PDF, .aux and .bib files. Press Ctrl-C to stop.\n");
    while !STOP.load(Ordering::SeqCst) {
        let until = Instant::now() + Duration::from_millis(interval);
        while Instant::now() < until && !STOP.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        let next = watched_state(root, dirs);
        let (any, bib) = changes(&state, &next);
        state = next;
        if !any {
            continue;
        }
        io.err(&format!("\n\u{2014} {} \u{2014}\n", clock_time()));
        // Reference lookups only when a bibliography changed; otherwise each entry keeps its
        // last answer (the memo), and entries never answered are reported as not checked.
        code = run.once(offline || !bib)?;
    }
    Ok(code)
}

/// With no venue chosen, accessibility findings are advice few venues ask for: one line with
/// their count, so they do not bury what has to be fixed.
fn summarize_advice(report: &mut Report) {
    if report
        .assumed
        .as_ref()
        .is_none_or(|a| a.profile != "generic")
    {
        return;
    }
    for c in &mut report.checks {
        if c.check != overfull_model::CheckId::Accessibility {
            continue;
        }
        let left: u32 = c.omitted.iter().flatten().map(|o| o.count).sum();
        let n = c.problems.len() + left as usize;
        if n > 1 {
            c.problems.clear();
            c.omitted = None;
            c.summary = Some(format!(
                "{n} findings, not listed: `overfull check --checks accessibility` shows them"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_tell_bib_files() {
        let a = BTreeMap::from([("x/a.bib".to_string(), "1:1".to_string())]);
        let b = BTreeMap::from([("x/a.bib".to_string(), "2:1".to_string())]);
        assert_eq!(changes(&a, &b), (true, true));
        assert_eq!(changes(&a, &a), (false, false));
        let c = BTreeMap::from([("x/a.log".to_string(), "2:1".to_string())]);
        assert_eq!(changes(&c, &BTreeMap::new()), (true, false));
    }

    #[test]
    fn js_numbers() {
        assert!(js_number("abc").is_nan());
        assert!((js_number("2.5") - 2.5).abs() < f64::EPSILON);
        assert!(js_number("0").abs() < f64::EPSILON);
    }
}
