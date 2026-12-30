//! arXiv packaging checks, ported from `arxiv.ts` and `arxiv-texlive.ts`: absolute paths,
//! file names with spaces, the `LuaLaTeX` engine, EPS figures, shell escape, a missing `.bbl`
//! and a `.bbl` format that arXiv's TeX Live cannot read.

use crate::context::VenueContext;
use crate::tex::{CommandUse, find_commands, grep_tex, is_js_space};
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::LazyLock;

const PATH_COMMANDS: [&str; 9] = [
    "includegraphics",
    "input",
    "include",
    "addbibresource",
    "bibliography",
    "subfile",
    "includepdf",
    "lstinputlisting",
    "inputminted",
];

/// What arXiv's TeX Live can read (`arxiv-texlive.ts`), from arXiv's own help pages.
#[derive(Debug)]
pub struct ArxivTexLive {
    pub year: u32,
    pub biblatex: &'static str,
    pub biber: &'static str,
    /// biblatex .bbl format versions this TeX Live reads.
    pub bbl_formats: &'static [&'static str],
}

pub const ARXIV_SOURCE: [&str; 2] = [
    "https://info.arxiv.org/help/submit_tex.html",
    "https://info.arxiv.org/help/faq/texlive.html",
];
pub const ARXIV_CHECKED_ON: &str = "2026-11-17";
/// The TeX Live arXiv uses unless the submitter picks another one.
pub const ARXIV_DEFAULT_YEAR: u32 = 2025;
pub const ARXIV_VERSIONS: [ArxivTexLive; 2] = [
    ArxivTexLive {
        year: 2025,
        biblatex: "3.20",
        biber: "2.20",
        bbl_formats: &["3.3"],
    },
    ArxivTexLive {
        year: 2023,
        biblatex: "3.19",
        biber: "2.19",
        bbl_formats: &["3.2", "3.3"],
    },
];

/// The TeX engine a build log names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Pdflatex,
    Lualatex,
    Xelatex,
}

/// The first `units` UTF-16 code units of `s` (a character cut in half is dropped).
fn head_utf16(s: &str, units: usize) -> &str {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        used += c.len_utf16();
        if used > units {
            return &s[..i];
        }
    }
    s
}

/// Detects the TeX engine from the first line of a log ("This is pdfTeX, ...").
#[must_use]
pub fn detect_engine(log: Option<&str>) -> Option<Engine> {
    let log = log.filter(|l| !l.is_empty())?;
    let head = head_utf16(log, 400).to_ascii_lowercase();
    if ["luatex", "luahtex", "luabtex", "luahbtex"]
        .iter()
        .any(|e| head.contains(&format!("this is {e}")))
    {
        Some(Engine::Lualatex)
    } else if head.contains("this is xetex") {
        Some(Engine::Xelatex)
    } else if head.contains("this is pdftex") || head.contains("this is e-ptex") {
        Some(Engine::Pdflatex)
    } else {
        None
    }
}

fn is_absolute(p: &str) -> bool {
    let t = p.trim_matches(is_js_space);
    let b: Vec<char> = t.chars().take(3).collect();
    match b.as_slice() {
        ['/', ..] | ['\\', '\\', ..] | ['~', '/' | '\\', ..] => true,
        [c, ':', '/' | '\\'] => c.is_ascii_alphabetic(),
        _ => false,
    }
}

fn dirname(p: &str) -> &str {
    p.rfind('/').map_or("", |i| &p[..=i])
}

/// `dir` + `rel` with `./` and `../` resolved, forward slashes.
fn join_path(dir: &str, rel: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let all = format!("{dir}{rel}").replace('\\', "/");
    for part in all.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out.join("/")
}

fn ends_with_ci(s: &str, suffix: &str) -> bool {
    s.len() >= suffix.len()
        && s.is_char_boundary(s.len() - suffix.len())
        && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

fn is_remote_scheme(arg: &str) -> bool {
    let letters = arg.chars().take_while(char::is_ascii_alphabetic).count();
    letters > 0 && arg[letters..].starts_with("://")
}

/// `location\s*=\s*remote` anywhere in the optional argument.
fn has_remote_location(optional: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        crate::fancy::new(&format!(
            "location{ws}*={ws}*remote",
            ws = crate::disclosure::WS
        ))
        .expect("regex")
    });
    RE.is_match(optional).unwrap_or(false)
}

/// Project-relative .bib files the sources name (`\bibliography{a,b}`, `\addbibresource{a.bib}`).
fn bib_files(uses: &[CommandUse], main: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in uses {
        if u.name == "addbibresource" {
            let arg = u.arg.trim_matches(is_js_space);
            if has_remote_location(u.optional.as_deref().unwrap_or("")) || is_remote_scheme(arg) {
                continue;
            }
            if !arg.is_empty() && !is_absolute(arg) {
                out.push(join_path(dirname(main), arg));
            }
        } else if u.name == "bibliography" {
            for raw in u.arg.split(',') {
                let name = raw.trim_matches(is_js_space);
                if name.is_empty() || is_absolute(name) {
                    continue;
                }
                let full = if ends_with_ci(name, ".bib") {
                    name.to_string()
                } else {
                    format!("{name}.bib")
                };
                out.push(join_path(dirname(main), &full));
            }
        }
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// The biblatex .bbl format version from the header of a .bbl, e.g. `3.3`.
#[must_use]
pub fn bbl_format_version(text: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        crate::fancy::new(r"biblatex bbl format version ([0-9]+(?:\.[0-9]+)*)").expect("regex")
    });
    RE.captures(head_utf16(text, 2000))
        .ok()
        .flatten()
        .map(|c| c[1].to_string())
}

fn venue_problem(
    rule: &str,
    severity: Severity,
    message: String,
    location: Option<Location>,
    fix: String,
    data: Option<Map<String, Value>>,
) -> Problem {
    Problem {
        rule: rule.into(),
        check: CheckId::Venue,
        severity,
        message,
        location,
        detail: None,
        fix: Some(fix),
        related: None,
        evidence: None,
        data,
    }
}

fn at(file: &str, line: Option<usize>) -> Option<Location> {
    Some(Location {
        file: Some(file.to_string()),
        line: line.map(|l| u32::try_from(l).unwrap_or(u32::MAX)),
        ..Location::default()
    })
}

fn object(value: &Value) -> Option<Map<String, Value>> {
    value.as_object().cloned()
}

/// `arxiv-bbl-version`: a shipped biblatex .bbl must be in a format arXiv's TeX Live reads.
fn bbl_version_problems(path: &str, text: &str) -> Vec<Problem> {
    let Some(format) = bbl_format_version(text) else {
        return Vec::new();
    };
    let Some(current) = ARXIV_VERSIONS.iter().find(|v| v.year == ARXIV_DEFAULT_YEAR) else {
        return Vec::new();
    };
    if current.bbl_formats.contains(&format.as_str()) {
        return Vec::new();
    }
    let older = ARXIV_VERSIONS
        .iter()
        .find(|v| v.bbl_formats.contains(&format.as_str()));
    let supported = format!(
        "TeX Live {}, the default, reads format {}",
        current.year,
        current.bbl_formats.join(" or ")
    );
    let message = match older {
        Some(o) => format!(
            "{path} has biblatex .bbl format {format}; on arXiv only TeX Live {} reads it ({supported})",
            o.year
        ),
        None => format!(
            "{path} has biblatex .bbl format {format}, which arXiv cannot read ({supported})"
        ),
    };
    let tail = older.map_or(String::new(), |o| {
        format!(", or choose TeX Live {} when you submit", o.year)
    });
    let fix = format!(
        "Upload the .bib files without the .bbl, so arXiv runs Biber or BibTeX itself, or build the .bbl with TeX Live {} (biblatex {}, Biber {}){tail}",
        current.year, current.biblatex, current.biber
    );
    vec![venue_problem(
        "arxiv-bbl-version",
        Severity::Warning,
        message,
        at(path, None),
        fix,
        object(&json!({
            "format": format,
            "arxivFormats": current.bbl_formats,
            "texLive": current.year,
            "source": ARXIV_SOURCE[0],
            "checkedOn": ARXIV_CHECKED_ON,
        })),
    )]
}

static SHELL_ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
    let b = "(?<![A-Za-z0-9_])";
    let e = "(?![A-Za-z0-9_])";
    crate::fancy::new(&format!(
        r"\\usepackage(\[[^\]]*\])?\{{[^}}]*{b}(minted|pythontex|svg|gnuplottex|shellesc){e}[^}}]*\}}|\\write18|\\ShellEscape|\\immediate\\write18"
    ))
    .expect("regex")
});

fn truncate_utf16(s: &str, units: usize) -> &str {
    head_utf16(s, units)
}

/// The arXiv packaging problems of a project.
#[must_use]
pub fn arxiv_problems(ctx: &VenueContext) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    let files = ctx.tex_files.unwrap_or(&[]);
    let uses = find_commands(files, &PATH_COMMANDS);
    for u in &uses {
        for p in u.arg.split(',') {
            if !is_absolute(p) {
                continue;
            }
            problems.push(venue_problem(
                "arxiv-absolute-path",
                Severity::Error,
                format!(
                    "Absolute path in \\{}: {}",
                    u.name,
                    p.trim_matches(is_js_space)
                ),
                at(&u.file, Some(u.line)),
                "Use a path relative to the main file (arXiv only has your uploaded files)".into(),
                None,
            ));
        }
        let arg = u.arg.trim_matches(is_js_space);
        if arg.chars().any(is_js_space) && u.name != "bibliography" {
            problems.push(venue_problem(
                "arxiv-filename-space",
                Severity::Warning,
                format!("File name with a space in \\{}: {arg}", u.name),
                at(&u.file, Some(u.line)),
                "Rename the file without spaces (use - or _)".into(),
                None,
            ));
        }
    }
    if detect_engine(ctx.log) == Some(Engine::Lualatex) {
        problems.push(venue_problem(
            "arxiv-unsupported-engine",
            Severity::Error,
            "This build used LuaLaTeX, which arXiv does not offer (it compiles with pdfLaTeX or XeLaTeX)".into(),
            None,
            "Build with pdfLaTeX (`latexmk -pdf`) or XeLaTeX (`latexmk -xelatex`) and check that log with `--log`".into(),
            object(&json!({ "engine": "lualatex" })),
        ));
    }
    for u in uses.iter().filter(|u| {
        let arg = u.arg.trim_matches(is_js_space);
        u.name == "includegraphics" && (ends_with_ci(arg, ".eps") || ends_with_ci(arg, ".ps"))
    }) {
        problems.push(venue_problem(
            "arxiv-eps-pdflatex",
            Severity::Warning,
            format!(
                "EPS figure (arXiv compiles with pdfLaTeX, which cannot include it): {}",
                u.arg.trim_matches(is_js_space)
            ),
            at(&u.file, Some(u.line)),
            "Convert to PDF (`epstopdf figure.eps`) and include the .pdf; arXiv’s pdfLaTeX will not convert it".into(),
            None,
        ));
    }
    for hit in grep_tex(files, &SHELL_ESCAPE) {
        problems.push(venue_problem(
            "arxiv-shell-escape",
            Severity::Warning,
            format!(
                "Needs shell escape, which arXiv does not allow: {}",
                truncate_utf16(&hit.text, 60)
            ),
            at(&hit.file, Some(hit.line)),
            "Use `listings` instead of `minted`, or pre-generate the output (minted: `frozencache`) and upload it".into(),
            None,
        ));
    }
    if let (Some(main), Some(all)) = (ctx.main.filter(|m| !m.is_empty()), ctx.files) {
        for f in all
            .iter()
            .filter(|f| f.chars().any(is_js_space) && !f.starts_with('.'))
        {
            problems.push(venue_problem(
                "arxiv-filename-space",
                Severity::Warning,
                format!("File name with a space: {f}"),
                at(f, None),
                "Rename the file without spaces (use - or _)".into(),
                None,
            ));
        }
        // arXiv uses an uploaded `<main>.bbl`; without one it runs BibTeX, or the backend
        // biblatex selects (Biber), on the uploaded .bib files, and blocks the submission
        // when a .bib file is missing.
        let has = |f: &str| {
            let low = f.to_lowercase();
            all.iter().any(|x| x.to_lowercase() == low)
        };
        let stem = if ends_with_ci(main, ".tex") {
            &main[..main.len() - 4]
        } else {
            main
        };
        let expected = format!("{stem}.bbl");
        let bibs = bib_files(&uses, main);
        let uses_bib = uses
            .iter()
            .any(|u| u.name == "addbibresource" || u.name == "bibliography");
        let missing: Vec<&String> = bibs.iter().filter(|b| !has(b)).collect();
        if uses_bib && !has(&expected) && (!missing.is_empty() || bibs.is_empty()) {
            let other = all
                .iter()
                .find(|f| f.to_lowercase().ends_with(".bbl") && dirname(f) == dirname(main));
            let missing_text = if missing.is_empty() {
                "the .bib file".to_string()
            } else {
                missing
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let message = match other {
                Some(o) => format!(
                    "Found {o}, but arXiv reads {expected} (named like {main}), and {missing_text} is not in the project"
                ),
                None => format!(
                    "Neither {expected} nor {missing_text} is in the project; arXiv needs one of them to build the bibliography"
                ),
            };
            let fix = match other {
                Some(o) => format!(
                    "Copy {o} to {expected}, or add {missing_text} to the upload so arXiv builds the bibliography itself"
                ),
                None => format!(
                    "Add {missing_text} to the project (arXiv runs BibTeX or Biber on it), or upload the {expected} your build made"
                ),
            };
            let mut data = Map::new();
            data.insert("expected".into(), json!(expected));
            if !missing.is_empty() {
                data.insert("missingBibs".into(), json!(missing));
            }
            if let Some(o) = other {
                data.insert("found".into(), json!(o));
            }
            problems.push(venue_problem(
                "arxiv-missing-bbl",
                Severity::Warning,
                message,
                None,
                fix,
                Some(data),
            ));
        }
        if let Some(bbl) = ctx.bbl
            && bbl.path.to_lowercase() == expected.to_lowercase()
        {
            problems.extend(bbl_version_problems(bbl.path, bbl.text));
        }
    }
    let mut seen = HashSet::new();
    problems.retain(|p| {
        let loc = p.location.as_ref();
        let key = format!(
            "{}|{}|{}|{}",
            p.rule,
            loc.and_then(|l| l.file.clone())
                .unwrap_or_else(|| "undefined".into()),
            loc.and_then(|l| l.line)
                .map_or_else(|| "undefined".into(), |n| n.to_string()),
            p.message
        );
        seen.insert(key)
    });
    problems
}
