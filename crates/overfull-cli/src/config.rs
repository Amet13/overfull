//! `config.ts`: finding and validating `overfull.yml`, with the TypeScript's messages.

use crate::closest::closest;
use crate::io::CliError;
use crate::jspath::{basename, cmp_utf16, dirname, is_absolute, join, relative, resolve};
use crate::project::{detect_main, unique};
use crate::safety::{safe_image, safe_jobname, safe_rel_path};
use crate::yaml::{js_string, parse_yaml};
use overfull_venue::{ProfileData, ProfileRef, VenueProfile, resolve_profile, venue_profile_data};
use pipeline_core::tex::strip_comments;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

pub const DEFAULT_IMAGE: &str = "texlive/texlive:latest";
const CONFIG_FILE: &str = "overfull.yml";

/// The check ids, in report order (`CHECK_IDS`).
pub const CHECK_IDS: [&str; 6] = [
    "build",
    "output",
    "references",
    "accessibility",
    "venue",
    "paperlock",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct References {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mailto: Option<String>,
    pub ignore: Vec<String>,
    /// Where reference lookups are cached: `user` (default) or `project`.
    pub cache: String,
    pub require_cite: bool,
    pub report_uncited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Build {
    /// `auto`, `local` or `docker`.
    pub engine: String,
    pub image: String,
    pub out_dir: String,
    pub aux_dir: String,
    pub out_dir_from_config: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// Absolute project root (directory of overfull.yml, or cwd).
    pub root: String,
    /// Absolute path of the config file, when one was loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub main: String,
    /// `overfull.yml`, `--main`, `main.tex`, `detected` or `default`.
    pub main_source: String,
    /// Several possible main files and none chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_candidates: Option<Vec<String>>,
    pub jobname: String,
    pub bib: Vec<String>,
    pub bib_discovered: bool,
    pub jobname_from_config: bool,
    /// `overfull.yml`, `.latexmkrc` or `main file`.
    pub jobname_source: String,
    pub profile: VenueProfile,
    /// Inline venue overrides from overfull.yml.
    pub venue: Map<String, Value>,
    pub checks: Vec<String>,
    /// `overfull.yml` names the checks itself, so nothing is added to them.
    #[serde(skip)]
    pub checks_listed: bool,
    pub references: References,
    pub build: Build,
}

/// `$out_dir`, `$aux_dir` and `$jobname` of the project's `.latexmkrc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LatexmkrcDirs {
    pub out_dir: Option<String>,
    pub aux_dir: Option<String>,
    pub jobname: Option<String>,
}

/// JavaScript's `\s`.
const JS_WS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

fn regex(cell: &'static OnceLock<Regex>, pattern: impl FnOnce() -> String) -> &'static Regex {
    cell.get_or_init(|| Regex::new(&pattern()).expect("static pattern"))
}

fn rc_var(cell: &'static OnceLock<Regex>, name: &str) -> &'static Regex {
    regex(cell, || {
        format!(r#"\${name}{JS_WS}*={JS_WS}*['"]([^'"]+)['"]"#)
    })
}

fn internal(e: &std::io::Error) -> CliError {
    CliError::Internal(e.to_string())
}

fn read_text(path: &str) -> Result<String, CliError> {
    fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| internal(&e))
}

/// `$out_dir` / `$aux_dir` / `$jobname` set in the project's .latexmkrc (a simple assignment only).
pub fn latexmkrc_dirs(root: &str) -> Result<LatexmkrcDirs, CliError> {
    static COMMENT: OnceLock<Regex> = OnceLock::new();
    static OUT: OnceLock<Regex> = OnceLock::new();
    static AUX: OnceLock<Regex> = OnceLock::new();
    static JOB: OnceLock<Regex> = OnceLock::new();
    static PLAIN: OnceLock<Regex> = OnceLock::new();
    static JOBNAME: OnceLock<Regex> = OnceLock::new();
    let mut out = LatexmkrcDirs::default();
    for name in [".latexmkrc", "latexmkrc"] {
        let p = join(root, name);
        if !Path::new(&p).exists() {
            continue;
        }
        let raw = read_text(&p)?;
        let text = regex(&COMMENT, || {
            r"(?m)(^|[^\\$])#[^\n\r\x{2028}\x{2029}]*".into()
        })
        .replace_all(&raw, "$1")
        .into_owned();
        let o = rc_var(&OUT, "out_dir")
            .captures(&text)
            .map(|c| c[1].to_string());
        let a = rc_var(&AUX, "aux_dir")
            .captures(&text)
            .map(|c| c[1].to_string());
        let plain_re = regex(&PLAIN, || r"^[A-Za-z0-9._/-]+$".into());
        let plain = |d: &Option<String>| {
            d.as_ref().is_some_and(|d| {
                plain_re.is_match(d)
                    && !d.starts_with('/')
                    && !d.starts_with('-')
                    && !d.split('/').any(|s| s == "..")
            })
        };
        if plain(&o) {
            out.out_dir = o;
        }
        if plain(&a) {
            out.aux_dir = a;
        }
        let j = rc_var(&JOB, "jobname")
            .captures(&text)
            .map(|c| c[1].to_string());
        if let Some(j) = j
            && regex(&JOBNAME, || r"^[A-Za-z0-9._-]+$".into()).is_match(&j)
            && !j.starts_with('-')
        {
            out.jobname = Some(j);
        }
        break;
    }
    Ok(out)
}

const TOP_KEYS: [&str; 8] = [
    "main",
    "jobname",
    "bib",
    "profile",
    "checks",
    "references",
    "venue",
    "build",
];
const VENUE_KEYS: [&str; 14] = [
    "pageLimit",
    "paper",
    "anonymous",
    "disclosure",
    "accessibility",
    "arxiv",
    "reviewRecords",
    "leftoversAllow",
    "leftovers",
    "figures",
    "checks",
    "name",
    "description",
    "extends",
];
const LEVELS: [&str; 3] = ["required", "recommended", "off"];

type Obj = Map<String, Value>;

fn config_error<T>(file: &str, message: &str) -> Result<T, CliError> {
    Err(CliError::Usage(format!("{}: {message}", basename(file))))
}

fn as_obj(v: &Value) -> Option<&Obj> {
    v.as_object()
}

fn string_list(v: &Value, field: &str, file: &str) -> Result<Vec<String>, CliError> {
    match v {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(a) if a.iter().all(Value::is_string) => Ok(a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect()),
        _ => config_error(
            file,
            &format!("`{field}` must be a string or a list of strings"),
        ),
    }
}

fn check_keys(obj: &Obj, allowed: &[&str], where_: &str, file: &str) -> Result<(), CliError> {
    for k in obj.keys() {
        if allowed.contains(&k.as_str()) {
            continue;
        }
        let hint = closest(k, allowed)
            .map(|h| format!(" (did you mean `{where_}{h}`?)"))
            .unwrap_or_default();
        return config_error(file, &format!("unknown key `{where_}{k}`{hint}"));
    }
    Ok(())
}

fn one_of(v: &Value, list: &[&str]) -> bool {
    list.contains(&js_string(v).as_str())
}

fn finite_in(x: &Value, max: f64) -> bool {
    x.as_f64()
        .is_some_and(|n| n.is_finite() && n > 0.0 && n <= max)
}

fn leftover_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex(&RE, || r"^\\?[A-Za-z@]{1,60}$".into())
}

fn validate_page_limit(pl: &Value, file: &str) -> Result<Value, CliError> {
    if pl.is_number() {
        return Ok(serde_json::json!({ "max": pl }));
    }
    if let Some(o) = as_obj(pl)
        && let Some(max) = o.get("max").filter(|m| m.as_f64().is_some_and(|n| n > 0.0))
    {
        let mut out = Map::new();
        out.insert("max".into(), max.clone());
        if let Some(label) = o.get("endLabel") {
            if !label.is_string() {
                return config_error(file, "`venue.pageLimit.endLabel` must be a string");
            }
            out.insert("endLabel".into(), label.clone());
        }
        return Ok(Value::Object(out));
    }
    config_error(
        file,
        "`venue.pageLimit` must be a number or `{ max: 9, endLabel: overfull:main-end }`",
    )
}

fn validate_figures(f: &Value, file: &str) -> Result<Value, CliError> {
    let Some(f) = as_obj(f) else {
        return config_error(
            file,
            "`venue.figures` must be a mapping: minDpi, minTextPt, severity",
        );
    };
    let mut o = Map::new();
    for (k, x) in f {
        if (k == "minDpi" && finite_in(x, 2400.0)) || (k == "minTextPt" && finite_in(x, 100.0)) {
            o.insert(k.clone(), x.clone());
        } else if k == "severity" && one_of(x, &["warn", "error", "off"]) {
            o.insert(k.clone(), Value::String(js_string(x)));
        } else {
            return config_error(
                file,
                &format!(
                    "`venue.figures.{k}` is not valid: minDpi (1-2400), minTextPt (1-100) or severity (warn, error, off)"
                ),
            );
        }
    }
    Ok(Value::Object(o))
}

/// Checks one string option against its allowed words; the stored value is the word.
fn word_option(
    v: &Obj,
    out: &mut Obj,
    key: &str,
    allowed: &[&str],
    message: &str,
    file: &str,
) -> Result<(), CliError> {
    if let Some(x) = v.get(key) {
        if !one_of(x, allowed) {
            return config_error(file, message);
        }
        out.insert(key.into(), Value::String(js_string(x)));
    }
    Ok(())
}

fn validate_venue(v: &Value, file: &str) -> Result<Obj, CliError> {
    let Some(v) = as_obj(v) else {
        return config_error(file, "`venue` must be a mapping");
    };
    check_keys(v, &VENUE_KEYS, "venue.", file)?;
    let mut out = Obj::new();
    if let Some(pl) = v.get("pageLimit") {
        out.insert("pageLimit".into(), validate_page_limit(pl, file)?);
    }
    word_option(
        v,
        &mut out,
        "paper",
        &["a4", "letter", "any"],
        "`venue.paper` must be a4, letter or any",
        file,
    )?;
    for k in ["anonymous", "arxiv"] {
        if let Some(x) = v.get(k) {
            if !x.is_boolean() {
                return config_error(file, &format!("`venue.{k}` must be true or false"));
            }
            out.insert(k.into(), x.clone());
        }
    }
    for k in ["disclosure", "accessibility"] {
        word_option(
            v,
            &mut out,
            k,
            &LEVELS,
            &format!("`venue.{k}` must be required, recommended or off"),
            file,
        )?;
    }
    word_option(
        v,
        &mut out,
        "reviewRecords",
        &["ignore", "check"],
        "`venue.reviewRecords` must be ignore or check",
        file,
    )?;
    word_option(
        v,
        &mut out,
        "leftovers",
        &["warn", "error", "off"],
        "`venue.leftovers` must be warn, error or off",
        file,
    )?;
    if let Some(f) = v.get("figures") {
        out.insert("figures".into(), validate_figures(f, file)?);
    }
    if let Some(a) = v.get("leftoversAllow") {
        let ok = a.as_array().is_some_and(|a| {
            a.len() <= 100
                && a.iter()
                    .all(|x| x.as_str().is_some_and(|s| leftover_word_re().is_match(s)))
        });
        if !ok {
            return config_error(
                file,
                "`venue.leftoversAllow` must be a list of macros (`\\todo`) and words (`XXX`)",
            );
        }
        out.insert("leftoversAllow".into(), a.clone());
    }
    for k in ["name", "description", "extends"] {
        if let Some(x) = v.get(k) {
            out.insert(k.into(), Value::String(js_string(x)));
        }
    }
    if let Some(c) = v.get("checks") {
        let list = parse_checks(c, file, "venue.checks")?;
        out.insert(
            "checks".into(),
            Value::Array(list.into_iter().map(Value::String).collect()),
        );
    }
    Ok(out)
}

pub fn parse_checks(v: &Value, file: &str, field: &str) -> Result<Vec<String>, CliError> {
    let list = string_list(v, field, file)?;
    for c in &list {
        if !CHECK_IDS.contains(&c.as_str()) {
            return config_error(
                file,
                &format!(
                    "unknown check \"{c}\" in `{field}`; use {}",
                    CHECK_IDS.join(", ")
                ),
            );
        }
    }
    Ok(list)
}

/// Bibliography files named in the main file, or every *.bib in the root.
#[allow(clippy::case_sensitive_file_extension_comparisons)] // JavaScript's `endsWith('.bib')`
fn discover_bib(root: &str, main: &str) -> Result<Vec<String>, CliError> {
    static ADD: OnceLock<Regex> = OnceLock::new();
    static BIB: OnceLock<Regex> = OnceLock::new();
    let main_path = join(root, main);
    if Path::new(&main_path).exists() {
        let src = strip_comments(&read_text(&main_path)?);
        let mut found: Vec<String> = Vec::new();
        let add = regex(&ADD, || {
            r"\\addbibresource(?:\[[^\]]*\])?\{([^}]+)\}".into()
        });
        for m in add.captures_iter(&src) {
            found.push(crate::text::js_trim(&m[1]).to_string());
        }
        let bib = regex(&BIB, || r"\\bibliography\{([^}]+)\}".into());
        for m in bib.captures_iter(&src) {
            for b in m[1].split(',') {
                let name = crate::text::js_trim(b);
                if !name.is_empty() {
                    found.push(if name.ends_with(".bib") {
                        name.to_string()
                    } else {
                        format!("{name}.bib")
                    });
                }
            }
        }
        let rel = dirname(main);
        let resolved: Vec<String> = found
            .into_iter()
            .map(|f| {
                if rel == "." || is_absolute(&f) {
                    f
                } else {
                    join(&rel, &f)
                }
            })
            .collect();
        if !resolved.is_empty() {
            return Ok(unique(resolved));
        }
    }
    let Ok(rd) = fs::read_dir(root) else {
        return Ok(Vec::new());
    };
    let mut names: Vec<String> = rd
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|f| f.ends_with(".bib"))
        .collect();
    names.sort_by(|a, b| cmp_utf16(a, b));
    Ok(names)
}

/// The overfull.yml (or overfull.yaml) in `dir` or the nearest folder above it. The search stops
/// at the git root (a folder with `.git`) or the filesystem root.
#[must_use]
pub fn find_config_file(dir: &str) -> Option<String> {
    let mut d = resolve(dir, "");
    loop {
        for name in [CONFIG_FILE, "overfull.yaml"] {
            let p = join(&d, name);
            if Path::new(&p).exists() {
                return Some(p);
            }
        }
        if Path::new(&join(&d, ".git")).exists() {
            return None;
        }
        let parent = dirname(&d);
        if parent == d {
            return None;
        }
        d = parent;
    }
}

/// Where a command works: the project folder and how to read paths typed in `cwd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLocation {
    /// The folder of overfull.yml when it is in `cwd` or a folder above; else `cwd`.
    pub root: String,
    /// The config file when it was found above `cwd`, relative to `cwd` (`../overfull.yml`).
    pub above: Option<String>,
    cwd: String,
}

impl ProjectLocation {
    /// A path typed relative to `cwd`, made relative to `root`. Absolute paths stay as they are.
    #[must_use]
    pub fn rebase(&self, path: &str) -> String {
        if self.above.is_none() || is_absolute(path) {
            return path.to_string();
        }
        let rel = relative(&self.root, &resolve(&self.cwd, path));
        if rel.is_empty() { ".".into() } else { rel }
    }
}

/// Finds the project for a command run in `cwd`: overfull.yml in `cwd` or the nearest folder
/// above (up to the git root). With an explicit `--config`, `cwd` stays the root.
#[must_use]
pub fn locate_project(cwd: &str, explicit: Option<&str>) -> ProjectLocation {
    let same = ProjectLocation {
        root: cwd.to_string(),
        above: None,
        cwd: cwd.to_string(),
    };
    if explicit.is_some_and(|e| !e.is_empty()) {
        return same;
    }
    let Some(file) = find_config_file(cwd) else {
        return same;
    };
    if resolve(&dirname(&file), "") == resolve(cwd, "") {
        return same;
    }
    ProjectLocation {
        root: dirname(&file),
        above: Some(relative(cwd, &file)),
        cwd: cwd.to_string(),
    }
}

/// The config file: `explicit` (which must exist), else overfull.yml or overfull.yaml in `cwd`.
fn config_file_in(cwd: &str, explicit: Option<&str>) -> Result<Option<String>, CliError> {
    if let Some(e) = explicit.filter(|e| !e.is_empty()) {
        let file = resolve(cwd, e);
        if !Path::new(&file).exists() {
            return Err(CliError::Usage(format!("Config file not found: {e}")));
        }
        return Ok(Some(file));
    }
    for name in [CONFIG_FILE, "overfull.yaml"] {
        let p = join(cwd, name);
        if Path::new(&p).exists() {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// The top-level mapping of `file`, with only known keys; `{}` without a file.
fn read_raw(file: Option<&str>) -> Result<Obj, CliError> {
    let Some(file) = file else {
        return Ok(Obj::new());
    };
    let text = read_text(file)?;
    let data = match parse_yaml(&text) {
        Ok(d) => d,
        Err(e) => return config_error(file, &format!("invalid YAML: {}", e.trim_end())),
    };
    match data {
        Value::Null => Ok(Obj::new()),
        Value::Object(raw) => {
            check_keys(&raw, &TOP_KEYS, "", file)?;
            Ok(raw)
        }
        _ => config_error(file, "must be a mapping of keys to values"),
    }
}

type Choice = (String, String, Option<Vec<String>>);

/// The main file: `--main`, then `main` in overfull.yml, then detection, then main.tex.
fn choose_main(
    root: &str,
    raw: &Obj,
    rc: &LatexmkrcDirs,
    flag: Option<&str>,
) -> Result<Choice, CliError> {
    if let Some(f) = flag {
        let main = safe_rel_path(f, "main file")?;
        if !Path::new(&join(root, &main)).exists() {
            return Err(CliError::Usage(format!("Main file not found: {f}")));
        }
        return Ok((main, "--main".into(), None));
    }
    if let Some(m) = raw.get("main") {
        let main = safe_rel_path(m.as_str().unwrap_or_default(), "main file")?;
        return Ok((main, "overfull.yml".into(), None));
    }
    let dirs = unique(vec![
        ".".into(),
        rc.out_dir.clone().unwrap_or_else(|| ".".into()),
        rc.aux_dir
            .clone()
            .or_else(|| rc.out_dir.clone())
            .unwrap_or_else(|| ".".into()),
    ]);
    let found = detect_main(root, &dirs);
    if let Some(main) = found.main {
        let source = if found.how == Some(crate::project::How::MainTex) {
            "main.tex"
        } else {
            "detected"
        };
        return Ok((main, source.into(), None));
    }
    Ok((
        "main.tex".into(),
        "default".into(),
        (found.candidates.len() > 1).then_some(found.candidates),
    ))
}

/// `profile` (a name or an inline mapping) and `venue` overrides, resolved to one profile.
fn choose_profile(raw: &Obj, f: &str) -> Result<(VenueProfile, Obj), CliError> {
    let mut inline = Obj::new();
    let mut profile_name = "generic".to_string();
    match raw.get("profile") {
        Some(Value::String(s)) => profile_name.clone_from(s),
        Some(p @ Value::Object(_)) => inline = validate_venue(p, f)?,
        Some(_) => return config_error(f, "`profile` must be a profile name"),
        None => {}
    }
    if let Some(v) = raw.get("venue") {
        for (k, x) in validate_venue(v, f)? {
            inline.insert(k, x);
        }
    }
    let mut data = inline.clone();
    if !data.contains_key("extends") {
        data.insert("extends".into(), Value::String(profile_name));
    }
    let data: ProfileData = serde_json::from_value(Value::Object(data))
        .map_err(|e| CliError::Internal(e.to_string()))?;
    match resolve_profile(ProfileRef::Inline(&data), venue_profile_data()) {
        Ok(profile) => Ok((profile, inline)),
        Err(e) => config_error(f, &e.to_string()),
    }
}

/// An optional boolean key of `obj`: false when absent.
fn flag_key(obj: &Obj, key: &str, where_: &str, f: &str) -> Result<bool, CliError> {
    match obj.get(key) {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => config_error(f, &format!("`{where_}{key}` must be true or false")),
    }
}

fn read_references(
    raw: &Obj,
    f: &str,
    env: &HashMap<String, String>,
) -> Result<References, CliError> {
    let refs = match raw.get("references") {
        None | Some(Value::Null) => Obj::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => return config_error(f, "`references` must be a mapping"),
    };
    check_keys(
        &refs,
        &["mailto", "ignore", "cache", "requireCite", "reportUncited"],
        "references.",
        f,
    )?;
    let cache = match refs.get("cache") {
        None | Some(Value::Null) => "user".to_string(),
        Some(Value::String(s)) if s == "user" || s == "project" => s.clone(),
        Some(_) => return config_error(f, "`references.cache` must be user or project"),
    };
    let require_cite = flag_key(&refs, "requireCite", "references.", f)?;
    let report_uncited = flag_key(&refs, "reportUncited", "references.", f)?;
    let mailto = refs
        .get("mailto")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| env.get("OVERFULL_MAILTO").cloned());
    let ignore = match refs.get("ignore") {
        Some(v) => string_list(v, "references.ignore", f)?,
        None => Vec::new(),
    };
    Ok(References {
        mailto: mailto.filter(|m| !m.is_empty()),
        ignore,
        cache,
        require_cite,
        report_uncited,
    })
}

fn norm_dir(d: &str) -> String {
    if d == "." || d == "./" {
        return ".".into();
    }
    let d = d.strip_prefix("./").unwrap_or(d);
    d.trim_end_matches('/').to_string()
}

fn read_build(
    raw: &Obj,
    f: &str,
    env: &HashMap<String, String>,
    rc: &LatexmkrcDirs,
) -> Result<Build, CliError> {
    let build = match raw.get("build") {
        None | Some(Value::Null) => Obj::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => return config_error(f, "`build` must be a mapping"),
    };
    check_keys(&build, &["engine", "image", "outDir"], "build.", f)?;
    let engine = match build.get("engine") {
        None | Some(Value::Null) => "auto".to_string(),
        Some(Value::String(s)) if ["auto", "local", "docker"].contains(&s.as_str()) => s.clone(),
        Some(_) => return config_error(f, "`build.engine` must be auto, local or docker"),
    };
    if build.get("image").is_some_and(|i| !i.is_string()) {
        return config_error(f, "`build.image` must be a Docker image name");
    }
    let image = match (
        env.get("OVERFULL_IMAGE").filter(|i| !i.is_empty()),
        build
            .get("image")
            .and_then(Value::as_str)
            .filter(|i| !i.is_empty()),
    ) {
        (Some(e), _) => safe_image(e, "OVERFULL_IMAGE")?,
        (None, Some(i)) => safe_image(i, "build.image in overfull.yml")?,
        _ => DEFAULT_IMAGE.to_string(),
    };
    if build.get("outDir").is_some_and(|d| !d.is_string()) {
        return config_error(f, "`build.outDir` must be a directory name");
    }
    let configured = build.get("outDir").and_then(Value::as_str);
    let out_dir = norm_dir(&safe_rel_path(
        configured.or(rc.out_dir.as_deref()).unwrap_or("."),
        "output directory",
    )?);
    let aux_dir = if configured.is_some() {
        out_dir.clone()
    } else {
        norm_dir(&safe_rel_path(
            rc.aux_dir.as_deref().unwrap_or(&out_dir),
            "aux directory",
        )?)
    };
    Ok(Build {
        engine,
        image,
        out_dir,
        aux_dir,
        out_dir_from_config: configured.is_some(),
    })
}

fn base_name_without_tex(main: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    regex(&RE, || r"(?i)\.tex$".into())
        .replace(&basename(main), "")
        .into_owned()
}

/// Finds overfull.yml in `cwd` (or uses `explicit`) and returns the validated config with
/// defaults. `main` is the `--main` flag.
pub fn load_config(
    cwd: &str,
    explicit: Option<&str>,
    env: &HashMap<String, String>,
    main_flag: Option<&str>,
) -> Result<Config, CliError> {
    let file = config_file_in(cwd, explicit)?;
    let root = file.as_deref().map_or_else(|| cwd.to_string(), dirname);
    let raw = read_raw(file.as_deref())?;
    let f = file.clone().unwrap_or_else(|| join(&root, CONFIG_FILE));
    if raw.get("main").is_some_and(|m| !m.is_string()) {
        return config_error(&f, "`main` must be a file name");
    }
    if raw.get("jobname").is_some_and(|m| !m.is_string()) {
        return config_error(&f, "`jobname` must be a string");
    }
    let rc = latexmkrc_dirs(&root)?;
    let (main, main_source, main_candidates) = choose_main(&root, &raw, &rc, main_flag)?;
    let configured_job = raw.get("jobname").and_then(Value::as_str);
    let jobname_source = if configured_job.is_some() {
        "overfull.yml"
    } else if rc.jobname.is_some() {
        ".latexmkrc"
    } else {
        "main file"
    };
    let jobname = safe_jobname(
        &configured_job
            .map(str::to_string)
            .or_else(|| rc.jobname.clone())
            .unwrap_or_else(|| base_name_without_tex(&main)),
    )?;
    let bib = match raw.get("bib") {
        Some(b) => string_list(b, "bib", &f)?,
        None => discover_bib(&root, &main)?,
    };
    let (profile, venue) = choose_profile(&raw, &f)?;
    let checks = match raw.get("checks") {
        Some(c) => parse_checks(c, &f, "checks")?,
        None => profile
            .checks
            .clone()
            .unwrap_or_else(|| CHECK_IDS.iter().map(|c| (*c).to_string()).collect()),
    };
    let references = read_references(&raw, &f, env)?;
    let build = read_build(&raw, &f, env, &rc)?;
    let checks_listed =
        raw.get("checks").is_some() || raw.get("venue").is_some_and(|v| v.get("checks").is_some());
    Ok(Config {
        checks_listed,
        root,
        file,
        main,
        main_source,
        main_candidates,
        jobname,
        bib,
        bib_discovered: !raw.contains_key("bib"),
        jobname_from_config: jobname_source != "main file",
        jobname_source: jobname_source.into(),
        profile,
        venue,
        checks,
        references,
        build,
    })
}

/// Errors with a usage error when several .tex files could be the main file and none was chosen.
pub fn require_main(config: &Config) -> Result<(), CliError> {
    match &config.main_candidates {
        Some(c) => Err(crate::project::ambiguous_main_error(c)),
        None => Ok(()),
    }
}
