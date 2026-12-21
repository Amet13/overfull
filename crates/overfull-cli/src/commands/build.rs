//! `commands/build.ts`: compile with latexmk (local or in the Docker image), install missing TeX
//! Live packages on demand, then check the log and report.
//!
//! Not ported: the PDF facts (`readPdfFacts`: pdf.js, pdffonts, pdfimages) that `build` merges
//! into the output check when the PDF can be read. They need the PDF extraction layer; until it
//! lands the output check is the log's alone, which is also what the TypeScript reports when the
//! PDF is unreadable.

use super::backend::note_project;
use crate::args::{Opt, parse};
use crate::config::{Config, load_config, locate_project, require_main};
use crate::data;
use crate::io::{CliError, Io, json_out, use_color};
use crate::jspath::{join, relative};
use crate::project::{list_files, read_if_exists, read_tex_files};
use crate::safety::{inside_root, inside_root_or_none, safe_image, safe_jobname, safe_rel_path};
use crate::text::{is_js_space, js_trim};
use crate::tools::{
    RunOptions, RunResult, WhichOptions, batch_only, docker_available, docker_image_present,
    docker_run_args, image_unavailable, image_unavailable_message, run, which,
};
use overfull_log::{AnalyzeLogOptions, BibliographySources, analyze_log, attribute_bibliography};
use overfull_model::{CheckResult, Problem, Report, report_status};
use overfull_report::{HumanOptions, format_human, format_json, sort_problems};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::sync::OnceLock;

const JS_WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

fn re(cell: &'static OnceLock<Regex>, pattern: impl FnOnce() -> String) -> &'static Regex {
    cell.get_or_init(|| Regex::new(&pattern()).expect("static pattern"))
}

fn strs(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_string()).collect()
}

fn is_file(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

/// The segments a JavaScript multiline regex sees as lines (`\n`, `\r`, `\u2028`, `\u2029`).
fn js_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// latexmk arguments. latexmk builds a shell command line from the jobname, the output
/// directories and the main file, so each is validated here (latexmk has no `--` end-of-options
/// marker; a main file never starts with "-").
///
/// # Errors
/// A usage error for a name latexmk's shell could misread.
pub fn latexmk_args(config: &Config, main: &str) -> Result<Vec<String>, CliError> {
    let rc =
        is_file(&join(&config.root, ".latexmkrc")) || is_file(&join(&config.root, "latexmkrc"));
    let b = &config.build;
    let mut out = Vec::new();
    let dirs = if b.out_dir_from_config || !rc {
        vec![
            format!("-outdir={}", safe_rel_path(&b.out_dir, "build.outDir")?),
            format!("-auxdir={}", safe_rel_path(&b.aux_dir, "build.outDir")?),
        ]
    } else {
        Vec::new()
    };
    if !rc {
        out.push(crate::adopt::engine_flag(&config.root, main).to_string());
    }
    out.extend(strs(&["-interaction=nonstopmode", "-file-line-error"]));
    // <jobname>.synctex.gz: `overfull check` maps PDF findings to source lines with it.
    out.push("-synctex=1".to_string());
    out.push(format!("-jobname={}", safe_jobname(&config.jobname)?));
    out.extend(dirs);
    out.push(safe_rel_path(main, "main file")?);
    Ok(out)
}

/// Which engine builds: `local` (latexmk on `PATH`) or `docker`.
///
/// # Errors
/// A usage error when the engine asked for (or any) is not available.
pub fn resolve_engine(engine: &str, env: &crate::tools::Env) -> Result<&'static str, CliError> {
    let local = which("latexmk", env, WhichOptions::default()).is_some();
    // Windows: a latexmk.bat/.cmd cannot be started without cmd.exe, which would re-parse the
    // arguments; Overfull never runs it that way.
    let batch = if local {
        None
    } else {
        batch_only("latexmk", env, crate::tools::Platform::current())
    };
    let batch_message = || {
        format!(
            "{} found, but Overfull cannot run a .bat/.cmd wrapper safely. Install latexmk.exe (MiKTeX or TeX Live provide one), or use `--engine docker`.",
            batch.clone().unwrap_or_default()
        )
    };
    if engine == "local" {
        if batch.is_some() {
            return Err(CliError::Usage(batch_message()));
        }
        if !local {
            return Err(CliError::Usage(
                "latexmk not found on PATH. Install TeX Live, or use `--engine docker`.".into(),
            ));
        }
        return Ok("local");
    }
    if engine == "docker" || !local {
        if !docker_available(env) {
            return Err(CliError::Usage(if engine == "docker" {
                "Docker is not running. Start Docker, or use `--engine local` with TeX Live installed."
                        .to_string()
            } else if batch.is_some() {
                batch_message()
            } else {
                "Neither latexmk nor Docker is available. Install Docker (https://docs.docker.com/get-docker/) or TeX Live, then retry. `overfull doctor` shows what is missing."
                        .to_string()
            }));
        }
        return Ok("docker");
    }
    Ok("local")
}

fn generated_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, || {
        r"(?i-u)(\.(aux|bbl|bcf|blg|fdb_latexmk|fls|lof|lot|lol|log|out|toc|nav|snm|vrb|xmpi|run\.xml|synctex\.gz|xdv|glo|gls|glg|idx|ind|ilg|ist)|-luamml-mathml\.html)$".into()
    })
}

fn mtime_ms(path: &str) -> Option<f64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(d.as_secs_f64() * 1000.0)
}

/// True when the PDF is newer than every project file the last LaTeX run read (from the `.fls`
/// recorder file), the .bib files and the build configuration, and the last log has no errors
/// and asks for no rerun.
#[must_use]
pub fn up_to_date(config: &Config, main: &str) -> bool {
    static BAD: OnceLock<Regex> = OnceLock::new();
    static INPUT: OnceLock<Regex> = OnceLock::new();
    static PWD: OnceLock<Regex> = OnceLock::new();
    static WINABS: OnceLock<Regex> = OnceLock::new();
    let root = &config.root;
    let pdf = join(
        root,
        &join(&config.build.out_dir, &format!("{}.pdf", config.jobname)),
    );
    let fls = [&config.build.aux_dir, &config.build.out_dir]
        .iter()
        .map(|d| join(root, &join(d, &format!("{}.fls", config.jobname))))
        .find(|p| is_file(p));
    let log_path = join(
        root,
        &join(&config.build.aux_dir, &format!("{}.log", config.jobname)),
    );
    let Some(fls) = fls else { return false };
    if !is_file(&pdf) || !is_file(&log_path) {
        return false;
    }
    let (Some(pdf_time), Ok(fls_bytes), Ok(log_bytes)) =
        (mtime_ms(&pdf), fs::read(&fls), fs::read(&log_path))
    else {
        return false;
    };
    let fls_text = String::from_utf8_lossy(&fls_bytes);
    let log = String::from_utf8_lossy(&log_bytes);
    let bad = re(&BAD, || {
        format!(
            r"^! |^[^{JS_WS}]+:[0-9]+: |Rerun to get|Please \(re\)run|Please rerun|may have changed|rerun LaTeX"
        )
    });
    if js_lines(&log).any(|l| bad.is_match(l)) {
        return false;
    }
    let pwd_re = re(&PWD, || r"^PWD (.+)$".into());
    let pwd = js_lines(&fls_text)
        .find_map(|l| pwd_re.captures(l))
        .map(|c| js_trim(&c[1]).to_string());
    let mut inputs: Vec<String> = vec![main.to_string()];
    inputs.extend(config.bib.iter().cloned());
    inputs.push(".latexmkrc".into());
    inputs.push("latexmkrc".into());
    if let Some(file) = &config.file {
        inputs.push(relative(root, file));
    }
    let input_re = re(&INPUT, || r"^INPUT (.+)$".into());
    let win_abs = re(&WINABS, || r"^[A-Za-z]:[\\/]".into());
    for l in js_lines(&fls_text) {
        let Some(m) = input_re.captures(l) else {
            continue;
        };
        let mut p = js_trim(&m[1]).to_string();
        if crate::jspath::is_absolute(&p) || win_abs.is_match(&p) {
            let Some(pwd) = pwd.as_deref().filter(|w| p.starts_with(&format!("{w}/"))) else {
                continue; // the TeX distribution
            };
            p = p[pwd.len() + 1..].to_string();
        }
        if !generated_re().is_match(&p) {
            inputs.push(p);
        }
    }
    let mut seen = HashSet::new();
    for p in inputs {
        if !seen.insert(p.clone()) {
            continue;
        }
        let abs = join(root, &p);
        if abs == pdf {
            continue;
        }
        match mtime_ms(&abs) {
            Some(t) if t > pdf_time => return false,
            None if p == main => return false,
            _ => {}
        }
    }
    true
}

/// Turns latexmk chatter into short progress lines ("lualatex (run 2)").
fn progress(io: &Io, verbose: bool, line: &str) {
    static RUN: OnceLock<Regex> = OnceLock::new();
    static TOOL: OnceLock<Regex> = OnceLock::new();
    static LATEX: OnceLock<Regex> = OnceLock::new();
    if verbose {
        io.err(&format!("{line}\n"));
        return;
    }
    let run_re = re(&RUN, || r"Run number ([0-9]+) of rule '([^']+)'".into());
    let tool_re = re(&TOOL, || {
        r"Running '?(biber|bibtex|makeindex|makeglossaries)(?-u:\b)".into()
    });
    let (num, name, has_rule) = if let Some(m) = run_re.captures(line) {
        (m[1].to_string(), m[2].to_string(), true)
    } else if let Some(m) = tool_re.captures(line) {
        (String::new(), m[1].to_string(), false)
    } else {
        return;
    };
    let latex = re(&LATEX, || {
        r"^(pdf|lua|xe)?latex[^\n\r\u{2028}\u{2029}]*$".into()
    });
    let rule = if latex.is_match(&name) {
        name.split(is_js_space).next().unwrap_or(&name).to_string()
    } else {
        name
    };
    if has_rule {
        io.err(&format!("  {rule} (run {num})\n"));
    } else {
        io.err(&format!("  {rule}\n"));
    }
}

fn installable_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, || {
        r"(?i-u)\.(?:sty|cls|bst|cfg|def|clo|fd|ldf|lbx|bbx|cbx|dbx|otf|ttf|pfb|tfm|map|enc)$"
            .into()
    })
}

/// The distribution files a failed build was missing (not the author's own .tex or figures).
#[must_use]
pub fn missing_tex_files(problems: &[Problem]) -> Vec<String> {
    static STYLE: OnceLock<Regex> = OnceLock::new();
    static NAME: OnceLock<Regex> = OnceLock::new();
    let style_re = re(&STYLE, || r"Style '([A-Za-z0-9_-]+)' not found".into());
    let name_re = re(&NAME, || r"^[A-Za-z0-9_.-]+$".into());
    let mut files: Vec<String> = Vec::new();
    for p in problems {
        if p.rule == "missing-package" || p.rule == "missing-file" {
            let file = p
                .data
                .as_ref()
                .and_then(|d| d.get("file"))
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            files.push(file);
        } else if p.rule == "biblatex-error"
            && let Some(m) = style_re.captures(&p.message)
        {
            // biblatex reports a missing style by name, not as a missing file: its
            // bibliography driver is <style>.bbx.
            files.push(format!("{}.bbx", &m[1]));
        }
    }
    let mut seen = HashSet::new();
    files
        .into_iter()
        .filter(|f| installable_re().is_match(f) && name_re.is_match(f))
        .filter(|f| seen.insert(f.clone()))
        .collect()
}

/// Package names from `tlmgr search --global --file /<name>` output: a package line (`name:`)
/// followed by indented paths; a package counts only when one of its paths ends with the exact
/// file name.
#[must_use]
pub fn packages_providing(tlmgr_output: &str, file: &str) -> Vec<String> {
    static PKG: OnceLock<Regex> = OnceLock::new();
    let pkg_re = re(&PKG, || format!(r"^([A-Za-z0-9_.+-]+):[{JS_WS}]*$"));
    let mut out: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    for line in tlmgr_output.split('\n') {
        if let Some(m) = pkg_re.captures(line)
            && !line.starts_with("tlmgr")
        {
            current = Some(m[1].to_string());
            continue;
        }
        if let Some(c) = &current
            && line.chars().next().is_some_and(is_js_space)
            && js_trim(line).ends_with(&format!("/{file}"))
            && !out.contains(c)
        {
            out.push(c.clone());
        }
    }
    out
}

/// Rounds of "install what was missing, build again" before giving up.
const INSTALL_ROUNDS: usize = 3;
/// mirror.ctan.org sends each request to a random mirror; one that is down or mid-sync fails a
/// single call, so try again (a new mirror) before giving up.
const TLMGR_TRIES: usize = 3;

/// True when tlmgr refuses to work until it has updated itself (a critical texlive.infra update).
#[must_use]
pub fn needs_self_update(tlmgr_output: &str) -> bool {
    tlmgr_output
        .to_lowercase()
        .contains("tlmgr itself needs to be updated")
}

/// The local TeX Live year when tlmgr refuses a newer remote release ("Local TeX Live (2026) is
/// older than remote repository (2027)"): after the yearly rollover, CTAN only serves the new
/// release.
#[must_use]
pub fn rollover_year(tlmgr_output: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, || {
        r"(?i-u)Local TeX Live \(([0-9]{4})\) is older than remote repository".into()
    })
    .captures(tlmgr_output)
    .map(|m| m[1].to_string())
}

/// The frozen final repositories of a past TeX Live release.
#[must_use]
pub fn historic_repositories(year: &str) -> Vec<String> {
    vec![
        format!("https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{year}/tlnet-final"),
        format!("https://ftp.tu-chemnitz.de/pub/tug/historic/systems/texlive/{year}/tlnet-final"),
    ]
}

/// A tlmgr that copes with a remote repository: it retries a failed call (another mirror), runs
/// `tlmgr update --self` once when tlmgr asks for it, and after a TeX Live rollover switches to
/// the frozen repository of the installed release.
type TlmgrExec<'a> = Box<dyn FnMut(&[String]) -> RunResult + 'a>;

#[allow(missing_debug_implementations)]
pub struct RemoteTlmgr<'a> {
    exec: TlmgrExec<'a>,
    note: Box<dyn Fn(&str) + 'a>,
    repository: Option<String>,
    historic: Option<Vec<String>>,
    self_updated: bool,
}

impl<'a> RemoteTlmgr<'a> {
    pub fn new(exec: impl FnMut(&[String]) -> RunResult + 'a, note: impl Fn(&str) + 'a) -> Self {
        RemoteTlmgr {
            exec: Box::new(exec),
            note: Box::new(note),
            repository: None,
            historic: None,
            self_updated: false,
        }
    }

    fn call(&mut self, args: &[String]) -> RunResult {
        match &self.repository {
            Some(r) => {
                let mut full = vec!["--repository".to_string(), r.clone()];
                full.extend_from_slice(args);
                (self.exec)(&full)
            }
            None => (self.exec)(args),
        }
    }

    pub fn run(&mut self, args: &[String]) -> RunResult {
        let mut out = self.call(args);
        let mut failures = 0;
        while out.code != 0 {
            let text = format!("{}\n{}", out.stdout, out.stderr);
            let year = rollover_year(&text);
            if let Some(y) = &year
                && self.historic.is_none()
            {
                self.historic = Some(historic_repositories(y));
            }
            if needs_self_update(&text) {
                if self.self_updated {
                    break;
                }
                self.self_updated = true;
                (self.note)("tlmgr needs to update itself first: running `tlmgr update --self`…\n");
                let updated = self.call(&strs(&["update", "--self"]));
                if updated.code != 0 {
                    return updated;
                }
            } else if year.is_some()
                || (self.repository.is_some()
                    && self.historic.as_ref().is_some_and(|h| !h.is_empty()))
            {
                // After the rollover (or when a frozen repository is down): the next one.
                let next = self
                    .historic
                    .as_mut()
                    .and_then(|h| (!h.is_empty()).then(|| h.remove(0)));
                let Some(next) = next else { break };
                self.repository = Some(next.clone());
                (self.note)(&format!(
                    "This TeX Live release is no longer current; using its frozen repository {next}…\n"
                ));
            } else {
                failures += 1;
                if failures >= TLMGR_TRIES {
                    break;
                }
            }
            out = self.call(args);
        }
        out
    }
}

fn not_writable_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, || {
        r"(?i-u)not writable|permission denied|cannot write".into()
    })
}

/// Install-on-demand: while the build fails on distribution files that are missing, look up the
/// packages that provide them, install them and build again.
///
/// # Errors
/// What reading the log fails with.
pub fn install_missing(
    first: RunResult,
    read_log: &dyn Fn() -> Result<Option<String>, CliError>,
    root: &str,
    tlmgr: &mut dyn FnMut(&[String]) -> RunResult,
    rebuild: &mut dyn FnMut() -> RunResult,
    stderr: &dyn Fn(&str),
) -> Result<RunResult, CliError> {
    let mut result = first;
    let mut tried: HashSet<String> = HashSet::new();
    let mut round = 0;
    while round < INSTALL_ROUNDS && result.code != 0 {
        round += 1;
        let Some(log) = read_log()? else { break };
        let analysis = analyze_log(
            &log,
            &AnalyzeLogOptions {
                root: Some(root.to_string()),
                ..AnalyzeLogOptions::default()
            },
        );
        let files: Vec<String> = missing_tex_files(&analysis.build.problems)
            .into_iter()
            .filter(|f| !tried.contains(f))
            .collect();
        if files.is_empty() {
            break;
        }
        let mut packages: Vec<String> = Vec::new();
        for file in &files {
            tried.insert(file.clone());
            let found = tlmgr(&strs(&[
                "search",
                "--global",
                "--file",
                &format!("/{file}"),
            ]));
            for p in packages_providing(&found.stdout, file) {
                if !packages.contains(&p) {
                    packages.push(p);
                }
            }
        }
        if packages.is_empty() {
            break;
        }
        stderr(&format!(
            "Installing {} from CTAN (not in this image)…\n",
            packages.join(", ")
        ));
        let mut args = vec!["install".to_string()];
        args.extend(packages);
        let installed = tlmgr(&args);
        if installed.code != 0 {
            let text = format!("{}\n{}", installed.stdout, installed.stderr);
            let shown = if installed.stderr.is_empty() {
                &installed.stdout
            } else {
                &installed.stderr
            };
            let lines: Vec<&str> = js_trim(shown).split('\n').collect();
            stderr(&format!(
                "{}\n",
                lines[lines.len().saturating_sub(5)..].join("\n")
            ));
            if not_writable_re().is_match(&text) {
                stderr(
                    "The TeX Live tree is not writable for this user, so the package cannot be installed. Run as root, use a current slim image (its tree is writable for every user), or install the package yourself.\n",
                );
            }
            break;
        }
        result = rebuild();
    }
    Ok(result)
}

/// True when the image installs missing packages on demand (it sets OVERFULL_TEX_INSTALL=1, like
/// the slim image).
#[must_use]
pub fn image_installs_on_demand(image: &str) -> bool {
    let r = run(
        "docker",
        &strs(&[
            "image",
            "inspect",
            "--format",
            "{{json .Config.Env}}",
            image,
        ]),
        RunOptions {
            timeout_ms: Some(20000),
            ..RunOptions::default()
        },
    );
    if r.code != 0 {
        return false;
    }
    match serde_json::from_str::<Value>(&r.stdout) {
        Ok(Value::Array(env)) => env.iter().any(|e| e == "OVERFULL_TEX_INSTALL=1"),
        _ => false,
    }
}

/// The main file to build does not exist: say where it came from and what to do.
fn main_not_found(config: &Config, main: &str, given: bool) -> CliError {
    if given {
        return CliError::Usage(format!("{main} not found in {}.", config.root));
    }
    if config.main_source == "overfull.yml" {
        let file = config
            .file
            .as_deref()
            .map_or_else(|| "overfull.yml".to_string(), crate::jspath::basename);
        return CliError::Usage(format!(
            "{main} (`main:` in {file}) not found in {}. Fix `main:`, or pass the main file: `overfull build <file>.tex`.",
            config.root
        ));
    }
    CliError::Usage(format!(
        "No {main} in {} and no other LaTeX document found. Run in the project folder, or pass the main file: `overfull build <file>.tex`.",
        config.root
    ))
}

/// `bibliographyAttribution` (`check.ts`): points errors from typeset bibliography entries at
/// the .bib entry. Reads `<jobname>.bbl` and the configured .bib files.
fn bibliography_attribution(config: &Config) -> impl Fn(Vec<Problem>) -> Vec<Problem> {
    let root = &config.root;
    let bbl_rel =
        join(&config.build.aux_dir, &format!("{}.bbl", config.jobname)).replace('\\', "/");
    let bbl_abs = inside_root_or_none(root, &bbl_rel);
    let bbl_text = bbl_abs.and_then(|p| read_if_exists(&p).ok().flatten());
    let sources = bbl_text.map(|text| {
        let mut bibs = Vec::new();
        for file in &config.bib {
            if let Some(text) =
                inside_root_or_none(root, file).and_then(|abs| read_if_exists(&abs).ok().flatten())
            {
                bibs.push((file.clone(), text));
            }
        }
        let path = bbl_rel.strip_prefix("./").unwrap_or(&bbl_rel).to_string();
        // The .tex sources tell where the bibliography is printed (biblatex reports that line).
        let tex = read_tex_files(root, &list_files(root), &mut Vec::new());
        BibliographySources {
            bbl: Some((path, text)),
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
    });
    move |problems| match &sources {
        Some(s) => attribute_bibliography(problems, s),
        None => problems,
    }
}

fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = js_trim(text).split('\n').collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Runs latexmk, local or in Docker.
fn run_latexmk(
    io: &Io,
    config: &Config,
    main: &str,
    image: &str,
    verbose: bool,
    engine: &str,
    lmk: &[String],
) -> Result<RunResult, CliError> {
    let mut on_line = |l: &str| progress(io, verbose, l);
    if engine == "local" {
        io.err(&format!("Building {main} with latexmk…\n"));
        return Ok(run(
            "latexmk",
            lmk,
            RunOptions {
                cwd: Some(&config.root),
                on_line: Some(&mut on_line),
                ..RunOptions::default()
            },
        ));
    }
    let present = docker_image_present(image);
    io.err(&format!(
        "Building {main} with latexmk in {image}{}…\n",
        if present {
            ""
        } else {
            " (pulling the image first; this takes a few minutes once)"
        }
    ));
    let mut command = vec!["latexmk".to_string()];
    command.extend_from_slice(lmk);
    let result = run(
        "docker",
        &docker_run_args(image, &config.root, &command, None, &[]),
        RunOptions {
            cwd: Some(&config.root),
            on_line: Some(&mut on_line),
            ..RunOptions::default()
        },
    );
    if result.code == 125 {
        io.err(&format!("{}\n", js_trim(&result.stderr)));
        return Err(CliError::Usage(if image_unavailable(&result.stderr) {
            image_unavailable_message(image)
        } else {
            format!(
                "Docker could not start {image}. Check the image name (--image, OVERFULL_IMAGE or build.image in overfull.yml)."
            )
        }));
    }
    Ok(result)
}

/// Install-on-demand after a failed build: local tlmgr, or one container that lives for this
/// build only.
#[allow(clippy::too_many_arguments)]
fn install_on_demand(
    io: &Io,
    config: &Config,
    main: &str,
    image: &str,
    verbose: bool,
    engine: &str,
    first: RunResult,
) -> Result<RunResult, CliError> {
    let read_log = || {
        read_if_exists(&join(
            &config.root,
            &join(&config.build.aux_dir, &format!("{}.log", config.jobname)),
        ))
    };
    let mut rebuild_args = vec!["-g".to_string()];
    rebuild_args.extend(latexmk_args(config, main)?);
    let stderr = |s: &str| io.err(s);
    if engine == "local" {
        if io.env.get("OVERFULL_TEX_INSTALL").map(String::as_str) != Some("1")
            || which("tlmgr", &io.env, WhichOptions::default()).is_none()
        {
            return Ok(first);
        }
        let mut tlmgr = RemoteTlmgr::new(|args| run("tlmgr", args, RunOptions::default()), stderr);
        return install_missing(
            first,
            &read_log,
            &config.root,
            &mut |args| tlmgr.run(args),
            &mut || {
                run_latexmk(io, config, main, image, verbose, engine, &rebuild_args)
                    .expect("a local latexmk run has no usage errors")
            },
            &stderr,
        );
    }
    // Docker: each `docker run --rm` starts from the image again, so an installed package would
    // be gone by the next build. Install and rebuild in one container that lives for this build
    // only.
    let Some(log) = read_log()? else {
        return Ok(first);
    };
    let opts = AnalyzeLogOptions {
        root: Some(config.root.clone()),
        ..AnalyzeLogOptions::default()
    };
    if missing_tex_files(&analyze_log(&log, &opts).build.problems).is_empty() {
        return Ok(first);
    }
    if io.env.get("OVERFULL_TEX_INSTALL").map(String::as_str) != Some("1")
        && !image_installs_on_demand(image)
    {
        return Ok(first);
    }
    let mut start = vec!["run".to_string(), "-d".to_string()];
    start.extend(
        docker_run_args(
            image,
            &config.root,
            &strs(&["sleep", "infinity"]),
            None,
            &[],
        )
        .into_iter()
        .skip(1),
    );
    let started = run("docker", &start, RunOptions::default());
    let id = js_trim(&started.stdout).to_string();
    let id_ok = (12..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if started.code != 0 || !id_ok {
        io.err(&format!("{}\n", js_trim(&started.stderr)));
        return Ok(first);
    }
    let result = {
        let mut tlmgr = RemoteTlmgr::new(
            |args| {
                let mut a = strs(&["exec", &id, "tlmgr"]);
                a.extend_from_slice(args);
                run("docker", &a, RunOptions::default())
            },
            stderr,
        );
        install_missing(
            first,
            &read_log,
            &config.root,
            &mut |args| tlmgr.run(args),
            &mut || {
                io.err(&format!("Building {main} again with latexmk in {image}…\n"));
                let mut a = strs(&["exec", &id, "latexmk"]);
                a.extend(rebuild_args.iter().cloned());
                let mut on_line = |l: &str| progress(io, verbose, l);
                run(
                    "docker",
                    &a,
                    RunOptions {
                        cwd: Some(&config.root),
                        on_line: Some(&mut on_line),
                        ..RunOptions::default()
                    },
                )
            },
            &stderr,
        )
    };
    run(
        "docker",
        &strs(&["rm", "-f", &id]),
        RunOptions {
            timeout_ms: Some(30000),
            ..RunOptions::default()
        },
    );
    result
}

/// `overfull build`.
///
/// # Errors
/// Usage errors (bad arguments, no engine, unsafe names) and internal errors.
#[allow(clippy::too_many_lines)]
pub fn build_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    let p = parse(
        args,
        &[
            Opt::string("engine"),
            Opt::string("image"),
            Opt::flag("verbose").short('v'),
            Opt::flag("json"),
            Opt::flag("force"),
            Opt::string("config"),
        ],
        "build",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("build").unwrap_or_default());
        return Ok(0);
    }
    if p.positionals.len() > 1 {
        return Err(CliError::Usage(format!(
            "Build one main file at a time; got {}.\nRun `overfull build --help` for usage.",
            p.positionals.join(" ")
        )));
    }
    // Run from a subfolder, the project is the folder of the nearest overfull.yml above.
    let location = locate_project(&io.cwd, p.str("config"));
    note_project(io, &location);
    let mut config = load_config(&location.root, p.str("config"), &io.env, None)?;
    let given = p.positionals.first().map(|g| location.rebase(g));
    if given.is_none() {
        require_main(&config)?;
    }
    let main = given.clone().unwrap_or_else(|| config.main.clone());
    safe_rel_path(&main, "main file")?;
    if given.is_some() {
        config.main.clone_from(&main);
        // The jobname follows the file being built unless overfull.yml (or overfull.yaml, or
        // --config) sets one explicitly.
        if !config.jobname_from_config {
            static TEX: OnceLock<Regex> = OnceLock::new();
            let base = main.rsplit('/').next().unwrap_or(&main);
            let name = re(&TEX, || r"(?i-u)\.tex$".into()).replace(base, "");
            config.jobname = safe_jobname(&name)?;
        }
    }
    inside_root(&config.root, &main, "Main file")?;
    if !is_file(&join(&config.root, &main)) {
        return Err(main_not_found(&config, &main, given.is_some()));
    }
    let engine_arg = p
        .str("engine")
        .map_or_else(|| config.build.engine.clone(), str::to_string);
    if !["auto", "local", "docker"].contains(&engine_arg.as_str()) {
        return Err(CliError::Usage(
            "--engine must be auto, local or docker".into(),
        ));
    }
    let image = match p.str("image").filter(|i| !i.is_empty()) {
        Some(i) => safe_image(i, "--image")?,
        None => config.build.image.clone(),
    };
    let verbose = p.flag("verbose");
    let force = p.flag("force");
    let json = p.flag("json");
    let result = if !force && up_to_date(&config, &main) {
        // Nothing changed since the last good build: report on it without starting LaTeX (in
        // Docker, latexmk would rerun LuaLaTeX because the container's font cache is new every
        // time).
        io.err(&format!(
            "{main} is up to date (no source changed since the last build; --force rebuilds).\n"
        ));
        RunResult {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
            error: None,
        }
    } else {
        let engine = resolve_engine(&engine_arg, &io.env)?;
        let mut lmk = if force {
            vec!["-g".to_string()]
        } else {
            Vec::new()
        };
        lmk.extend(latexmk_args(&config, &main)?);
        let mut result = run_latexmk(io, &config, &main, &image, verbose, engine, &lmk)?;
        // The slim image ships only the TeX packages most papers use and sets
        // OVERFULL_TEX_INSTALL=1: a package the document needs beyond that is installed from
        // CTAN and the build runs again, like MiKTeX's install-on-demand.
        if result.code != 0 {
            result = install_on_demand(io, &config, &main, &image, verbose, engine, result)?;
        }
        result
    };
    let aux_dir = join(&config.root, &config.build.aux_dir);
    let out_dir = join(&config.root, &config.build.out_dir);
    let Some(log_text) = read_if_exists(&join(&aux_dir, &format!("{}.log", config.jobname)))?
    else {
        let shown = if result.stderr.is_empty() {
            &result.stdout
        } else {
            &result.stderr
        };
        io.err(&format!("{}\n", tail(shown, 15)));
        let message = format!(
            "Build failed before LaTeX wrote {}.log (latexmk exit code {}).",
            config.jobname, result.code
        );
        if json {
            let mut e = Map::new();
            e.insert("code".into(), "build-failed".into());
            e.insert("message".into(), message.into());
            e.insert("exitCode".into(), result.code.into());
            let mut m = Map::new();
            m.insert("error".into(), Value::Object(e));
            io.out(&json_out(m));
        } else {
            io.err(&format!("{message}\n"));
        }
        return Ok(1);
    };
    let analyzed = analyze_log(
        &log_text,
        &AnalyzeLogOptions {
            root: Some(config.root.clone()),
            ..AnalyzeLogOptions::default()
        },
    );
    let attribute = bibliography_attribution(&config);
    let mut build = CheckResult {
        problems: attribute(analyzed.build.problems.clone()),
        ..analyzed.build
    };
    let mut output = CheckResult {
        problems: attribute(analyzed.output.problems.clone()),
        ..analyzed.output
    };
    let pdf_path = join(&out_dir, &format!("{}.pdf", config.jobname));
    let pdf_rel =
        join(&config.build.out_dir, &format!("{}.pdf", config.jobname)).replace('\\', "/");
    let pdf_exists = is_file(&pdf_path);
    build.problems = sort_problems(&build.problems)
        .into_iter()
        .cloned()
        .collect();
    output.problems = sort_problems(&output.problems)
        .into_iter()
        .cloned()
        .collect();
    let failed =
        result.code != 0 || build.status == overfull_model::CheckStatus::Fail || !pdf_exists;
    let checks = vec![build.clone(), output];
    let report = Report {
        tool: "overfull".into(),
        version: data::cli().version.clone(),
        target: Some(if pdf_exists { pdf_rel } else { main.clone() }),
        assumed: None,
        status: if failed {
            overfull_model::ReportStatus::Fail
        } else {
            report_status(&checks)
        },
        checks,
    };
    if json {
        io.out(&format_json(&report));
    } else {
        io.out(&format_human(
            &report,
            HumanOptions {
                color: use_color(io),
                verbose,
            },
        ));
    }
    if failed && build.status != overfull_model::CheckStatus::Fail {
        io.err(&format!(
            "latexmk exited with code {}. Run `overfull build --verbose` to see its output.\n",
            result.code
        ));
    }
    Ok(i32::from(failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tlmgr_output_parsing() {
        let out = "tlmgr: package repository x\nfoo:\n  texmf-dist/tex/latex/foo/foo.sty\nbar:\n  a/b/xfoo.sty\n";
        assert_eq!(packages_providing(out, "foo.sty"), ["foo"]);
        assert!(needs_self_update("tlmgr itself needs to be updated."));
        assert_eq!(
            rollover_year("Local TeX Live (2026) is older than remote repository (2027)"),
            Some("2026".into())
        );
    }
}
