//! `adopt.ts`: what `overfull init --here` finds in a LaTeX project, the files it writes and how
//! it writes them (never over existing files without `--force`).

use crate::config::{DEFAULT_IMAGE, latexmkrc_dirs};
use crate::gcc::vscode_tasks;
use crate::guard::settings::{HOOK_SETTINGS_FILES, merge_hook_settings};
use crate::io::CliError;
use crate::jspath::{dirname, join};
use crate::project::{How, MAX_TEX_BYTES, ambiguous_main_error, detect_main, list_files};
use crate::safety::{inside_root_for_write, safe_jobname, safe_rel_path};
use crate::templates::agent_kit;
use crate::text::js_trim;
use overfull_venue::{
    GuessInput, ProfileRef, builtin_profiles_for_style_file, document_class_name, guess_venue,
    resolve_profile, venue_profile_data,
};
use pipeline_core::tex::strip_comments;
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

/// JavaScript's `\s`.
const WS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

fn re(p: &str) -> Regex {
    Regex::new(&p.replace("@WS@", WS)).expect("static pattern")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TexEngine {
    Pdflatex,
    Lualatex,
    Xelatex,
}

impl TexEngine {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            TexEngine::Pdflatex => "pdflatex",
            TexEngine::Lualatex => "lualatex",
            TexEngine::Xelatex => "xelatex",
        }
    }

    fn flag(self) -> &'static str {
        match self {
            TexEngine::Pdflatex => "-pdf",
            TexEngine::Lualatex => "-lualatex",
            TexEngine::Xelatex => "-xelatex",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BibBackend {
    Biber,
    Bibtex,
    None,
}

impl BibBackend {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            BibBackend::Biber => "biber",
            BibBackend::Bibtex => "bibtex",
            BibBackend::None => "none",
        }
    }
}

/// What `overfull init --here` found, each with a note on how it was found.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub main: String,
    pub main_how: String,
    pub jobname: String,
    pub jobname_how: String,
    pub engine: TexEngine,
    pub engine_how: String,
    /// True when .latexmkrc names the engine (latexmk then needs no engine flag).
    pub engine_from_latexmkrc: bool,
    pub bib: Vec<String>,
    pub bib_how: String,
    pub backend: BibBackend,
    pub backend_how: String,
    pub document_class: Option<String>,
    pub profile: String,
    pub profile_how: String,
    /// Style and class files that were looked up in the venue data.
    pub style_files: Vec<String>,
    /// The profile counts pages up to this label, and no source has it yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_label: Option<String>,
}

fn engine_word(word: &str) -> Option<TexEngine> {
    match word.to_lowercase().as_str() {
        "pdflatex" | "pdftex" => Some(TexEngine::Pdflatex),
        "lualatex" | "luatex" => Some(TexEngine::Lualatex),
        "xelatex" | "xetex" => Some(TexEngine::Xelatex),
        _ => None,
    }
}

fn read_utf8(path: &str) -> Option<String> {
    fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Engine named in a `.latexmkrc` / `latexmkrc`, with the line that named it.
fn engine_from_latexmkrc(root: &str) -> Option<(TexEngine, String)> {
    static COMMENT: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?m)(^|[^\\$])#[^\n\r\x{2028}\x{2029}]*"));
    static MODE: LazyLock<Regex> = LazyLock::new(|| re(r"\$pdf_mode@WS@*=@WS@*([0-9])"));
    static PROG: LazyLock<Regex> = LazyLock::new(|| re(r#"\$pdflatex@WS@*=@WS@*['"]([^'"]*)['"]"#));
    for name in [".latexmkrc", "latexmkrc"] {
        let p = join(root, name);
        if !Path::new(&p).exists() {
            continue;
        }
        let text = COMMENT.replace_all(&read_utf8(&p)?, "$1").into_owned();
        let mode = MODE.captures(&text).map(|c| c[1].to_string());
        let prog = PROG
            .captures(&text)
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        let named = if prog.contains("lualatex") {
            Some(TexEngine::Lualatex)
        } else if prog.contains("xelatex") {
            Some(TexEngine::Xelatex)
        } else {
            None
        };
        if mode.as_deref() == Some("4") {
            return Some((TexEngine::Lualatex, format!("`$pdf_mode = 4` in {name}")));
        }
        if mode.as_deref() == Some("5") {
            return Some((TexEngine::Xelatex, format!("`$pdf_mode = 5` in {name}")));
        }
        if let Some(n) = named {
            return Some((n, format!("`$pdflatex` runs {} in {name}", n.name())));
        }
        if mode.as_deref() == Some("1") {
            return Some((TexEngine::Pdflatex, format!("`$pdf_mode = 1` in {name}")));
        }
        return None;
    }
    None
}

struct Source {
    path: String,
    raw: String,
    text: String,
}

/// All project .tex files, comments removed, with their paths.
fn read_sources(root: &str) -> Vec<Source> {
    static TEX: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\.tex$"));
    let mut out = Vec::new();
    for path in list_files(root) {
        if !TEX.is_match(&path) {
            continue;
        }
        let Ok(mut f) = fs::File::open(join(root, &path)) else {
            continue;
        };
        let Ok(meta) = f.metadata() else { continue };
        if meta.len() > MAX_TEX_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        if f.read_to_end(&mut bytes).is_err() {
            continue;
        }
        let raw = String::from_utf8_lossy(&bytes).into_owned();
        let text = strip_comments(&raw);
        out.push(Source { path, raw, text });
        if out.len() >= 400 {
            break;
        }
    }
    out
}

/// `--main`: use this file instead of detecting one.
#[derive(Debug, Default, Clone)]
pub struct DetectOptions {
    pub main: Option<String>,
}

/// The main file and how it was found: `--main`, or the one detection is sure of.
fn find_main_file(
    root: &str,
    out_dir: Option<&str>,
    aux_dir: Option<&str>,
    given: Option<&str>,
) -> Result<(String, String), CliError> {
    if let Some(given) = given {
        let main = safe_rel_path(given, "main file")?;
        if !Path::new(&join(root, &main)).exists() {
            return Err(CliError::Usage(format!("Main file not found: {given}")));
        }
        return Ok((main, "given with --main".into()));
    }
    let mut dirs: Vec<String> = Vec::new();
    for d in [
        ".",
        out_dir.unwrap_or("."),
        aux_dir.or(out_dir).unwrap_or("."),
    ] {
        if !dirs.iter().any(|x| x == d) {
            dirs.push(d.to_string());
        }
    }
    let found = detect_main(root, &dirs);
    if let Some(main) = found.main {
        let how = match found.how {
            Some(How::MainTex) => "the file is named main.tex",
            Some(How::MatchingBuildOutput) => {
                "the only .tex file with \\documentclass that has a matching .log or .pdf"
            }
            _ => "the only .tex file here with \\documentclass",
        };
        return Ok((main, how.into()));
    }
    if found.candidates.len() > 1 {
        return Err(ambiguous_main_error(&found.candidates));
    }
    Err(CliError::Usage(
        "No .tex file with \\documentclass found in this folder. Run this in the folder of your LaTeX project, or name the file with `--main path/to/main.tex`.".into(),
    ))
}

struct EngineFound {
    engine: TexEngine,
    how: String,
    from_rc: bool,
}

/// The engine: .latexmkrc, then a `% !TEX program` line, then what the packages need.
fn detect_engine(root: &str, main_raw: &str, all: &str) -> EngineFound {
    static MAGIC: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?m)^@WS@*%@WS@*!T[eE]X@WS@+(?:TS-)?program@WS@*=@WS@*([A-Za-z]+)"));
    static FONTSPEC: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"\\(?:usepackage|RequirePackage)(?:\[[^\]]*\])?\{[^}]*(?-u:\b)(?:fontspec|unicode-math)(?-u:\b)",
        )
    });
    static XE: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\\XeTeX|\\usepackage(?:\[[^\]]*\])?\{[^}]*(?-u:\b)(?:xeCJK|xltxtra|xunicode)(?-u:\b)")
    });
    static DOCMETA: LazyLock<Regex> = LazyLock::new(|| re(r"\\DocumentMetadata(?-u:\b)"));
    static LUA: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i-u:\\directlua|luacode|luatex|lualatex)"));
    if let Some((engine, how)) = engine_from_latexmkrc(root) {
        return EngineFound {
            engine,
            how,
            from_rc: true,
        };
    }
    let pick = |engine, how: &str| EngineFound {
        engine,
        how: how.to_string(),
        from_rc: false,
    };
    if let Some(c) = MAGIC.captures(main_raw) {
        let magic = c[1].to_string();
        if let Some(e) = engine_word(&magic) {
            return pick(e, &format!("`% !TEX program = {magic}` line"));
        }
    }
    if FONTSPEC.is_match(all) {
        // fontspec and unicode-math run only on LuaLaTeX or XeLaTeX.
        return if XE.is_match(all) {
            pick(
                TexEngine::Xelatex,
                "fontspec or unicode-math is loaded together with XeTeX-only commands",
            )
        } else {
            pick(
                TexEngine::Lualatex,
                "fontspec or unicode-math is loaded, which needs LuaLaTeX or XeLaTeX",
            )
        };
    }
    if DOCMETA.is_match(all) && LUA.is_match(all) {
        return pick(
            TexEngine::Lualatex,
            "\\DocumentMetadata is used together with LuaTeX commands",
        );
    }
    pick(
        TexEngine::Pdflatex,
        "no engine setting found: pdfLaTeX is the LaTeX default",
    )
}

/// The .bib files the sources name (relative to the main file), else every .bib in `root`.
fn detect_bib(root: &str, main: &str, sources: &[Source]) -> (Vec<String>, String) {
    static ADD: LazyLock<Regex> =
        LazyLock::new(|| re(r"\\addbibresource(?:\[[^\]]*\])?\{([^}]+)\}"));
    static BIBLIO: LazyLock<Regex> = LazyLock::new(|| re(r"\\bibliography\{([^}]+)\}"));
    static URL: LazyLock<Regex> = LazyLock::new(|| re(r"(?i-u:^[a-z]+://)"));
    let main_dir = dirname(main);
    let mut bib: Vec<String> = Vec::new();
    let mut where_: Vec<String> = Vec::new();
    let mut add = |f: &str, how: String| {
        if URL.is_match(f) || f.starts_with('/') || f.split(['\\', '/']).any(|p| p == "..") {
            return;
        }
        let p = if main_dir == "." {
            f.to_string()
        } else {
            join(&main_dir, f).replace('\\', "/")
        };
        if !bib.contains(&p) {
            bib.push(p);
        }
        if !where_.contains(&how) {
            where_.push(how);
        }
    };
    for s in sources {
        for m in ADD.captures_iter(&s.text) {
            add(js_trim(&m[1]), format!("\\addbibresource in {}", s.path));
        }
        for m in BIBLIO.captures_iter(&s.text) {
            for b in m[1].split(',') {
                let name = js_trim(b);
                if !name.is_empty() {
                    let f = if name.ends_with(".bib") {
                        name.to_string()
                    } else {
                        format!("{name}.bib")
                    };
                    add(&f, format!("\\bibliography in {}", s.path));
                }
            }
        }
    }
    if !bib.is_empty() {
        return (bib, where_.join(", "));
    }
    let mut root_bibs: Vec<String> = fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| f.ends_with(".bib"))
                .collect()
        })
        .unwrap_or_default();
    root_bibs.sort_by(|a, b| crate::jspath::cmp_utf16(a, b));
    let how = if root_bibs.is_empty() {
        "no \\bibliography, \\addbibresource or .bib file found"
    } else {
        "no \\bibliography or \\addbibresource found; every .bib file in this folder"
    };
    (root_bibs, how.into())
}

fn detect_backend(all: &str, has_bib: bool) -> (BibBackend, String) {
    static BIBLATEX: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\\(?:usepackage|RequirePackage)(?:\[([^\]]*)\])?\{[^}]*(?-u:\b)biblatex(?-u:\b)")
    });
    static BACKEND: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i-u:backend)@WS@*=@WS@*(?i-u:bibtex)"));
    static STYLE: LazyLock<Regex> = LazyLock::new(|| re(r"\\bibliographystyle(?-u:\b)"));
    if let Some(c) = BIBLATEX.captures(all) {
        let opts = c.get(1).map_or("", |m| m.as_str());
        return if BACKEND.is_match(opts) {
            (
                BibBackend::Bibtex,
                "biblatex is loaded with backend=bibtex".into(),
            )
        } else {
            (
                BibBackend::Biber,
                "biblatex is loaded without backend=bibtex".into(),
            )
        };
    }
    if has_bib || STYLE.is_match(all) {
        return (
            BibBackend::Bibtex,
            "no biblatex; \\bibliography with BibTeX".into(),
        );
    }
    (BibBackend::None, "no bibliography found".into())
}

fn detect_profile(
    root: &str,
    all: &str,
    document_class: Option<&str>,
) -> (String, String, Vec<String>) {
    let files = list_files(root);
    let g = guess_venue(
        &GuessInput {
            sources: all,
            file_names: &files,
            document_class,
        },
        &builtin_profiles_for_style_file,
    );
    (g.profile, g.how, g.style_files)
}

/// The class of `\documentclass` in the main file, or in any source when the main file has none.
fn document_class_of(sources: &[Source], main: &str, all: &str) -> Option<String> {
    let main_src = sources.iter().find(|s| s.path == main);
    document_class_name(main_src.map_or(all, |s| s.text.as_str()))
}

/// The venue profile `init --here` would write, and how it was found. Used by `check` when
/// there is no overfull.yml.
#[must_use]
pub fn detect_venue(root: &str, main: &str) -> (String, String) {
    let sources = read_sources(root);
    let all = sources
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let class = document_class_of(&sources, main, &all);
    let (profile, how, _) = detect_profile(root, &all, class.as_deref());
    (profile, how)
}

/// The latexmk flag for the engine this project needs, found the way `init --here` finds it
/// (pdfLaTeX unless the sources ask for another). Used when there is no `.latexmkrc`.
#[must_use]
pub fn engine_flag(root: &str, main: &str) -> &'static str {
    let sources = read_sources(root);
    let all = sources
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let raw_all = sources
        .iter()
        .map(|s| s.raw.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let main_src = sources.iter().find(|s| s.path == main);
    detect_engine(
        root,
        main_src.map_or(raw_all.as_str(), |s| s.raw.as_str()),
        &all,
    )
    .engine
    .flag()
}

/// Reads the project in `root` and returns what overfull.yml will say. Never writes.
pub fn detect_project(root: &str, opts: &DetectOptions) -> Result<Detected, CliError> {
    let rc = latexmkrc_dirs(root)?;
    let (main, main_how) = find_main_file(
        root,
        rc.out_dir.as_deref(),
        rc.aux_dir.as_deref(),
        opts.main.as_deref(),
    )?;
    let sources = read_sources(root);
    let all = sources
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let main_src = sources.iter().find(|s| s.path == main);
    let base = main.rsplit('/').next().unwrap_or(&main);
    let stem = if base.len() >= 4 && base[base.len() - 4..].eq_ignore_ascii_case(".tex") {
        &base[..base.len() - 4]
    } else {
        base
    };
    let jobname = safe_jobname(rc.jobname.as_deref().unwrap_or(stem))?;
    let jobname_how = if rc.jobname.is_some() {
        "`$jobname` in .latexmkrc"
    } else {
        "the main file name, which is what latexmk uses"
    };
    let document_class = document_class_of(&sources, &main, &all);
    let (bib, bib_how) = detect_bib(root, &main, &sources);
    let raw_all = sources
        .iter()
        .map(|s| s.raw.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let engine = detect_engine(
        root,
        main_src.map_or(raw_all.as_str(), |s| s.raw.as_str()),
        &all,
    );
    let (backend, backend_how) = detect_backend(&all, !bib.is_empty());
    let (profile, profile_how, style_files) = detect_profile(root, &all, document_class.as_deref());
    let end_label = end_label_of(&profile, &all);
    Ok(Detected {
        main,
        main_how,
        jobname,
        jobname_how: jobname_how.into(),
        engine: engine.engine,
        engine_how: engine.how,
        engine_from_latexmkrc: engine.from_rc,
        bib,
        bib_how,
        backend,
        backend_how,
        document_class,
        profile,
        profile_how,
        style_files,
        end_label,
    })
}

/// The profile's page-limit end label when no source has it yet.
fn end_label_of(profile: &str, all: &str) -> Option<String> {
    let resolved = resolve_profile(ProfileRef::Name(profile), venue_profile_data()).ok()?;
    let label = resolved.page_limit?.end_label.filter(|l| !l.is_empty())?;
    (!all.contains(&format!("\\label{{{label}}}"))).then_some(label)
}

fn plain(s: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z0-9._/-]+$"));
    if RE.is_match(s) {
        s.to_string()
    } else {
        serde_json::to_string(s).expect("a string")
    }
}

/// The image of the generated Makefile and workflow: the slim image.
const BUILD_IMAGE: &str = DEFAULT_IMAGE;

/// The text of overfull.yml: every value with a comment on how it was found.
#[must_use]
pub fn render_config(d: &Detected) -> String {
    let bib = if d.bib.is_empty() {
        "[]".to_string()
    } else {
        format!(
            "[{}]",
            d.bib
                .iter()
                .map(|b| plain(b))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let tpl = r#"# overfull.yml: written by `overfull init --here` from what is in this folder.
# Each value has a comment saying how it was found. Change what is wrong.
# Docs: https://amet13.github.io/overfull/

# Main file: @MAINHOW@.
main: @MAIN@
# Job name (the output is <jobname>.pdf and <jobname>.log): @JOBHOW@.
jobname: @JOB@
# Bibliography files: @BIBHOW@.
bib: @BIB@
# Venue profile: @PROFHOW@.
# Heuristic, kept simple: a venue style file found in the venue data picks that
# venue; a report, book or memoir class with \chapter picks "thesis"; anything
# else is "generic". Run `overfull explain --list` and see the Venues page to change it.
profile: @PROFILE@
# Checks to run: all of them. Remove one to skip it.
checks: [build, output, references, accessibility, venue, paperlock]
references:
  # Your e-mail lets CrossRef and OpenAlex put you in their faster "polite pool".
  # mailto: you@example.org
  ignore: []
  # Off here: the entries in your .bib file were not written by `overfull cite`,
  # so none carries its proof. Overfull still looks every entry up in the indexes.
  # Turn it on (true) once the bibliography grows only through `overfull cite`, or
  # when an AI agent works on this project: then an entry that no index verifies
  # and that `cite` did not write is reported as reference-unproven.
  requireCite: false
# No venue rules are set. For a page limit, add for example:
# venue:
#   pageLimit: { max: 8 }
build:
  engine: auto             # local latexmk if installed, otherwise Docker
  image: @IMAGE@  # the TeX Live Docker image used when latexmk is not installed

# Found, and not settings (latexmk reads these from your project itself):
#   TeX engine: @ENGINE@, from @ENGINEHOW@.
#   Bibliography backend: @BACKEND@, because @BACKENDHOW@.
#   Document class: @CLASS@, from \documentclass in the main file.
"#;
    fill(
        tpl,
        &[
            ("@MAINHOW@", &d.main_how),
            ("@MAIN@", &plain(&d.main)),
            ("@JOBHOW@", &d.jobname_how),
            ("@JOB@", &d.jobname),
            ("@BIBHOW@", &d.bib_how),
            ("@BIB@", &bib),
            ("@PROFHOW@", &d.profile_how),
            ("@PROFILE@", &d.profile),
            ("@IMAGE@", DEFAULT_IMAGE),
            ("@ENGINEHOW@", &d.engine_how),
            ("@ENGINE@", d.engine.name()),
            ("@BACKENDHOW@", &d.backend_how),
            ("@BACKEND@", d.backend.name()),
            (
                "@CLASS@",
                d.document_class.as_deref().unwrap_or("not found"),
            ),
        ],
    )
}

/// Replaces every `@KEY@` in one pass over the template, so a value is never rescanned.
fn fill(tpl: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(tpl.len() + 512);
    let mut rest = tpl;
    'outer: while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        for (k, v) in vars {
            if let Some(after) = tail.strip_prefix(k) {
                out.push_str(v);
                rest = after;
                continue 'outer;
            }
        }
        out.push('@');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// A `.latexmkrc` that selects the engine, written only when none exists and the engine is not
/// LuaLaTeX.
fn render_latexmkrc(d: &Detected) -> String {
    format!(
        "# latexmk configuration written by `overfull init --here`.\n# `overfull build` builds with LuaLaTeX when a project has no .latexmkrc; this file\n# keeps {}, which was found from: {}.\n$pdf_mode = {};   # 1 = pdflatex, 4 = lualatex, 5 = xelatex\n",
        d.engine.name(),
        d.engine_how,
        if d.engine == TexEngine::Xelatex { 5 } else { 1 }
    )
}

/// The Makefile: modelled on the templates' Makefile, with the detected engine.
#[must_use]
pub fn render_makefile(d: &Detected) -> String {
    let mut flags: Vec<&str> = Vec::new();
    if !d.engine_from_latexmkrc {
        flags.push(d.engine.flag());
    }
    flags.push("-interaction=nonstopmode");
    flags.push("-file-line-error");
    let tpl = r#"# Makefile: shortcuts for building and checking the document.
# Written by `overfull init --here`. Needs the `overfull` CLI. Without a
# local latexmk, the TeX Live Docker image runs it.
#   make build                          build the PDF (@ENGINE@)
#   make build IMAGE=overfull:dev       use another image
#   make cite ARGS=10.1145/3442188.3445922   add a verified reference
# Run `make help` for all targets.

JOB    ?= $(shell sed -n 's/^jobname: *\([^ #]*\).*/\1/p' overfull.yml)
IMAGE  ?= $(or $(OVERFULL_IMAGE),@IMAGE@)
BASE   ?= origin/main
PAGES  ?= 1-3
ARGS   ?=
RULE   ?=
# Engine flags are left out when .latexmkrc names the engine.
LATEXMK_FLAGS ?= @FLAGS@
MAIN   ?= @MAIN@

# Run as your own user so build files are not owned by root.
DOCKER   := docker run --rm -t -u "$(shell id -u):$(shell id -g)" -e HOME=/tmp \
            -v "$(CURDIR):/work" -w /work $(IMAGE)

RUN_OVERFULL = overfull

# latexmk directly, for the targets that need its options (watch, clean).
ifneq ($(shell command -v latexmk 2>/dev/null),)
  RUN_LATEXMK = latexmk
else
  RUN_LATEXMK = $(DOCKER) latexmk
endif

.DEFAULT_GOAL := help
.PHONY: help build watch check cite explain doctor pages diff clean

help: ## Show this help
@T@@awk 'BEGIN{FS=":.*## "} /^[a-z-]+:.*## /{printf "  make %-8s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build the PDF (overfull build)
@T@$(RUN_OVERFULL) build $(ARGS)

watch: ## Rebuild the PDF on every save
@T@$(RUN_LATEXMK) $(LATEXMK_FLAGS) -jobname=$(JOB) -pvc -view=none $(MAIN)

check: ## Preflight: build log, PDF, references, accessibility
@T@$(RUN_OVERFULL) check $(ARGS)

cite: ## Add a verified reference: make cite ARGS=<doi | arXiv:id | "title">
@T@$(RUN_OVERFULL) cite $(ARGS)

explain: ## Explain a check rule: make explain RULE=overfull-box
@T@$(RUN_OVERFULL) explain $(RULE)

doctor: ## Show what is installed and what can build
@T@$(RUN_OVERFULL) doctor

pages: ## Render pages to PNG for review, e.g. make pages PAGES=4-6
@T@$(RUN_OVERFULL) pages $(PAGES)

diff: ## PDF with changes against BASE (default origin/main)
@T@$(RUN_OVERFULL) diff --base $(BASE)

clean: ## Remove build files (keeps the PDF)
@T@$(RUN_LATEXMK) -c -jobname=$(JOB) $(MAIN)
"#;
    fill(
        tpl,
        &[
            ("@ENGINE@", d.engine.name()),
            ("@IMAGE@", BUILD_IMAGE),
            ("@FLAGS@", &flags.join(" ")),
            ("@MAIN@", &d.main),
            ("@T@", "\t"),
        ],
    )
}

/// Lines to add to a Makefile that already exists.
fn makefile_snippet(d: &Detected) -> String {
    format!(
        ".PHONY: preflight\npreflight: ## Overfull: build log, PDF, references, accessibility\n\toverfull check\n\n# Build with the engine Overfull detected ({}); missing packages are installed:\n#   overfull build\n",
        d.engine.name()
    )
}

/// The GitHub Actions workflow: modelled on templates/paper/.github/workflows/preflight.yml.
#[must_use]
pub fn render_workflow(d: &Detected) -> String {
    let tpl = r#"# Build the PDF in the TeX Live image, run the preflight and publish results.
# Written by `overfull init --here`. Engine: @ENGINE@ (@ENGINEHOW@).
# Push: PDF artifact + job summary. Pull request: also a PDF of the changes.
# Runs in the official TeX Live image; the overfull CLI is installed from its release.
name: preflight

on:
  push:
    branches: [main]
  pull_request:
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: ${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: true

jobs:
  build:
    runs-on: ubuntu-latest
    timeout-minutes: 20
    container:
      image: @IMAGE@
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          fetch-depth: 0 # full history for `overfull diff`
          persist-credentials: false

      # The job runs as root in the image while the checkout belongs to the
      # runner user: let git (used by `overfull diff`) trust this one directory.
      - name: Trust the checkout
        run: git config --global --add safe.directory "$GITHUB_WORKSPACE"

      - name: Install overfull
        run: |
          curl -fsSL https://amet13.github.io/overfull/install.sh | sh
          echo "$HOME/.local/bin" >> "$GITHUB_PATH"

      - name: Build
        run: overfull build

      # Reference lookups saved by the last push to the default branch: a warm run asks
      # the indexes only about new or changed entries. Saved only from that branch, so
      # a pull request cannot change what later runs reuse.
      - name: Restore reference lookups
        uses: actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: ~/.cache/overfull
          key: overfull-refs-${{ github.run_id }}
          restore-keys: overfull-refs-

      # One run: annotations on the changed lines, the report in the job summary and
      # as a shareable HTML page; its exit code sets the job status.
      - name: Preflight
        env:
          # Optional, for faster reference lookups that are rate-limited less: a contact
          # e-mail as a repository variable, an OpenAlex key as a secret. Unset is fine.
          OVERFULL_MAILTO: ${{ vars.OVERFULL_MAILTO }}
          OPENALEX_API_KEY: ${{ secrets.OPENALEX_API_KEY }}
        run: overfull check --annotations --write markdown="$GITHUB_STEP_SUMMARY" --write html=overfull-report.html

      - name: Save reference lookups
        if: ${{ !cancelled() && github.event_name == 'push' && github.ref_name == github.event.repository.default_branch }}
        uses: actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: ~/.cache/overfull
          key: overfull-refs-${{ github.run_id }}-${{ github.run_attempt }}

      # Also after a failed check: the PDF of the changes helps to review the fix.
      - name: Diff against base branch
        if: github.event_name == 'pull_request' && (success() || failure())
        env:
          BASE_REF: ${{ github.base_ref }}
        run: overfull diff --base "origin/$BASE_REF"

      - name: Upload PDF
        if: always()
        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        with:
          name: pdf
          path: |
            *.pdf
            *.log
            overfull-report.html
          if-no-files-found: warn
"#;
    fill(
        tpl,
        &[
            ("@ENGINEHOW@", &d.engine_how),
            ("@ENGINE@", d.engine.name()),
            ("@IMAGE@", BUILD_IMAGE),
        ],
    )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Parts {
    pub agents: bool,
    pub ci: bool,
    pub make: bool,
}

#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub path: String,
    pub content: Vec<u8>,
    /// Why the file is part of the run (printed with it).
    pub note: String,
    /// A Makefile or .vscode/tasks.json is never overwritten, even with --force.
    pub never_overwrite: bool,
    /// Hook settings: when the file exists, the hook entry is merged in and other keys are kept.
    pub merge_hooks: bool,
}

#[derive(Debug, Clone)]
pub struct Link {
    pub path: String,
    pub target: String,
    pub copy_from: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub files: Vec<PlannedFile>,
    pub link: Option<Link>,
}

fn file(path: &str, content: String, note: &str) -> PlannedFile {
    PlannedFile {
        path: path.into(),
        content: content.into_bytes(),
        note: note.into(),
        never_overwrite: false,
        merge_hooks: false,
    }
}

/// The files this run would write. Paths are relative to the project root.
pub fn plan_adopt(d: &Detected, parts: Parts, vscode: bool, root: &str) -> Result<Plan, CliError> {
    let mut files = vec![file("overfull.yml", render_config(d), "detected settings")];
    let has_rc = [".latexmkrc", "latexmkrc"]
        .iter()
        .any(|n| Path::new(&join(root, n)).exists());
    if !has_rc && d.engine != TexEngine::Lualatex {
        files.push(file(
            ".latexmkrc",
            render_latexmkrc(d),
            &format!(
                "keeps {} (without a .latexmkrc, `overfull build` uses LuaLaTeX)",
                d.engine.name()
            ),
        ));
    }
    let mut link = None;
    if parts.agents {
        let Some(kit) = agent_kit() else {
            return Err(CliError::Usage(
                "The agent files are not bundled with this overfull install (no template found). Reinstall overfull.".into(),
            ));
        };
        for f in kit {
            let merge = HOOK_SETTINGS_FILES.contains(&f.path.as_str());
            files.push(PlannedFile {
                path: f.path,
                content: f.content,
                note: "agent files".into(),
                never_overwrite: false,
                merge_hooks: merge,
            });
        }
        link = Some(Link {
            path: ".claude/skills".into(),
            target: "../.agents/skills".into(),
            copy_from: ".agents/skills".into(),
        });
    }
    if parts.ci {
        files.push(file(
            ".github/workflows/preflight.yml",
            render_workflow(d),
            "CI workflow",
        ));
    }
    if parts.make {
        let mut f = file("Makefile", render_makefile(d), "build and check targets");
        f.never_overwrite = true;
        files.push(f);
    }
    if vscode {
        let mut f = file(
            ".vscode/tasks.json",
            vscode_tasks(),
            "VS Code task: problems in the editor",
        );
        f.never_overwrite = true;
        files.push(f);
    }
    Ok(Plan { files, link })
}

#[derive(Debug, Clone, Serialize)]
pub struct Written {
    pub path: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct AdoptResult {
    pub written: Vec<Written>,
    pub skipped: Vec<Skipped>,
    /// Lines to add to an existing Makefile.
    pub makefile_lines: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ApplyOpts {
    pub force: bool,
    pub dry_run: bool,
}

fn internal(e: &std::io::Error) -> CliError {
    CliError::Internal(e.to_string())
}

/// Handles a planned file whose path already exists. Records what happened in `result` and
/// returns true, or returns false when the file should be (over)written.
fn handle_existing(
    f: &PlannedFile,
    p: &str,
    meta: &fs::Metadata,
    d: &Detected,
    opts: ApplyOpts,
    result: &mut AdoptResult,
) -> Result<bool, CliError> {
    let mut skip = |reason: &str| {
        result.skipped.push(Skipped {
            path: f.path.clone(),
            reason: reason.into(),
        });
        Ok(true)
    };
    if meta.file_type().is_symlink() {
        return skip("is a symbolic link; left alone");
    }
    if !meta.is_file() {
        return skip("exists and is not a regular file");
    }
    let have = fs::read(p).map_err(|e| internal(&e))?;
    if have == f.content {
        return skip("already there, unchanged");
    }
    if f.merge_hooks {
        let merged = merge_hook_settings(
            &String::from_utf8_lossy(&have),
            &String::from_utf8_lossy(&f.content),
        );
        if let Some(e) = merged.error {
            return skip(&e);
        }
        let Some(text) = merged.text else {
            return skip("already has the Overfull hook");
        };
        if !opts.dry_run {
            fs::write(p, text).map_err(|e| internal(&e))?;
        }
        result.written.push(Written {
            path: f.path.clone(),
            note: "Overfull hook added; your other settings are kept".into(),
        });
        return Ok(true);
    }
    if f.never_overwrite {
        if f.path == "Makefile" {
            result.makefile_lines = Some(makefile_snippet(d));
        }
        let reason = if f.path == ".vscode/tasks.json" {
            "exists; left untouched (add the task from the CLI guide by hand)"
        } else {
            "exists; left untouched"
        };
        result.skipped.push(Skipped {
            path: f.path.clone(),
            reason: reason.into(),
        });
        return Ok(true);
    }
    if opts.force {
        return Ok(false);
    }
    result.skipped.push(Skipped {
        path: f.path.clone(),
        reason: "exists; use --force to overwrite".into(),
    });
    Ok(true)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn symlink_dir(target: &str, at: &str) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn symlink_dir(target: &str, at: &str) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, at)
}

/// Creates the `.claude/skills` link (or a copy where links are not allowed) unless something is
/// there.
fn apply_link(
    root: &str,
    link: &Link,
    p: &str,
    dry_run: bool,
    result: &mut AdoptResult,
) -> Result<(), CliError> {
    if let Ok(st) = fs::symlink_metadata(p) {
        if st.file_type().is_symlink()
            && fs::read_link(p).is_ok_and(|t| t.to_string_lossy() == link.target)
        {
            result.skipped.push(Skipped {
                path: link.path.clone(),
                reason: "already there, unchanged".into(),
            });
            return Ok(());
        }
        result.skipped.push(Skipped {
            path: link.path.clone(),
            reason: if st.file_type().is_symlink() {
                "is a link to somewhere else; left alone"
            } else {
                "exists; left alone"
            }
            .into(),
        });
        return Ok(());
    }
    if !dry_run {
        fs::create_dir_all(dirname(p)).map_err(|e| internal(&e))?;
        if symlink_dir(&link.target, p).is_err() {
            // No symlink rights (Windows without developer mode): copy, as `overfull init` does.
            copy_dir(Path::new(&join(root, &link.copy_from)), Path::new(p))
                .map_err(|e| internal(&e))?;
        }
    }
    result.written.push(Written {
        path: link.path.clone(),
        note: format!(
            "link to {}, for Claude Code; a copy where links are not allowed",
            link.target
        ),
    });
    Ok(())
}

/// Applies a plan under `root`. Nothing is overwritten without `force`, no file is removed,
/// every path is checked to stay inside the project before the first write, and `dry_run`
/// writes nothing (the result lists what would be written).
pub fn apply_plan(
    root: &str,
    plan: &Plan,
    d: &Detected,
    opts: ApplyOpts,
) -> Result<AdoptResult, CliError> {
    // Resolve every target first: one path that escapes the project stops the run before any write.
    let mut abs: Vec<String> = Vec::new();
    for f in &plan.files {
        abs.push(inside_root_for_write(root, &join(root, &f.path), &f.path)?);
    }
    let link_abs = match &plan.link {
        Some(l) => Some(inside_root_for_write(root, &join(root, &l.path), &l.path)?),
        None => None,
    };
    let mut result = AdoptResult::default();
    for (f, p) in plan.files.iter().zip(&abs) {
        let st = fs::symlink_metadata(p).ok();
        if let Some(meta) = &st
            && handle_existing(f, p, meta, d, opts, &mut result)?
        {
            continue;
        }
        if !opts.dry_run {
            fs::create_dir_all(dirname(p)).map_err(|e| internal(&e))?;
            fs::write(p, &f.content).map_err(|e| internal(&e))?;
        }
        result.written.push(Written {
            path: f.path.clone(),
            note: if st.is_some() {
                format!("{} (overwritten)", f.note)
            } else {
                f.note.clone()
            },
        });
    }
    if let (Some(link), Some(p)) = (&plan.link, &link_abs) {
        apply_link(root, link, p, opts.dry_run, &mut result)?;
    }
    Ok(result)
}

#[cfg(test)]
mod engine_flag_tests {
    use super::engine_flag;

    #[test]
    fn engine_flag_follows_the_sources() {
        let dir = std::env::temp_dir().join(format!("overfull-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_str().unwrap();
        std::fs::write(
            dir.join("main.tex"),
            "\\documentclass{article}\n\\pdfoutput=1\n",
        )
        .unwrap();
        assert_eq!(engine_flag(root, "main.tex"), "-pdf");
        std::fs::write(
            dir.join("main.tex"),
            "\\documentclass{article}\n\\usepackage{fontspec}\n",
        )
        .unwrap();
        assert_eq!(engine_flag(root, "main.tex"), "-lualatex");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
