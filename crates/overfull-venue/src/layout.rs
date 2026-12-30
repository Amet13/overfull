//! The `layout-tampering` check, ported from `layout.ts`: source commands commonly used to
//! squeeze text into a page limit (negative `\vspace`, shrunk skips, line spacing below 1,
//! `savetrees`, page-length and geometry changes, a changed base font size).
//!
//! The JavaScript patterns are non-Unicode: `\s` is the JavaScript space set, `\b` and `\d`
//! are ASCII. The Rust patterns spell those out.

use crate::context::VenueContext;
use crate::disclosure::{WS, utf16_len};
use crate::tex::{TexFile, find_commands, grep_tex, is_js_space, strip_comments};
use crate::types::VenueProfile;
use fancy_regex::{Captures, Regex};
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const NEGATIVE_SPACE_LENGTHS: &str = "abovecaptionskip|belowcaptionskip|textfloatsep|floatsep|intextsep|dbltextfloatsep|dblfloatsep|abovedisplayskip|belowdisplayskip|abovedisplayshortskip|belowdisplayshortskip";
const PAGE_LENGTHS: &str = "textheight|textwidth|columnsep|oddsidemargin|evensidemargin|topmargin|headheight|headsep|footskip|voffset|hoffset|marginparwidth|columnwidth|linewidth";
const GEOMETRY_WORDS: &str = "margin|left|right|top|bottom|lmargin|rmargin|tmargin|bmargin|textwidth|textheight|text|total|body|hmargin|vmargin|inner|outer|width|height|hscale|vscale|columnsep|footskip|headheight|headsep|marginparwidth";
/// Lines around a float or heading in which a negative `\vspace` counts as squeezing it.
const NEAR: usize = 3;

/// JavaScript's `\b` after a word character / before one.
const B_START: &str = "(?<![A-Za-z0-9_])";
const B_END: &str = "(?![A-Za-z0-9_])";

fn build(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

/// `[^}\s]` of JavaScript.
fn not_brace_or_space() -> String {
    format!("[^}}{}", &WS[1..])
}

static NEAR_ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(?:begin|end)\{{(?:figure|table|wrapfigure|wraptable)\*?\}}|\\caption{B_END}|\\(?:sub)*section{B_END}|\\paragraph{B_END}"
    ))
});
static NEG_VSPACE: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(vspace|vskip)\*?{{WS}}*\{{?{{WS}}*(-{}*)",
        not_brace_or_space()
    ))
});
static NEG_SKIP: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(?:setlength|addtolength){{WS}}*\{{?\\({NEGATIVE_SPACE_LENGTHS})\}}?{{WS}}*\{{{{WS}}*(-[^}}]*)\}}"
    ))
});
static STRETCH_A: LazyLock<Regex> =
    LazyLock::new(|| build(r"\\renewcommand{WS}*\{?\\baselinestretch\}?{WS}*\{([^}]*)\}"));
static STRETCH_B: LazyLock<Regex> =
    LazyLock::new(|| build(r"\\(?:linespread|setstretch){WS}*\{([^}]*)\}"));
static LENGTH: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(?:(?:setlength|addtolength){{WS}}*\{{?\\({PAGE_LENGTHS})\}}?|({PAGE_LENGTHS}){{WS}}*=)"
    ))
});
static GEOMETRY_LINE: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(?:usepackage|geometry|newgeometry|RequirePackage){B_END}"
    ))
});
static GEOMETRY_KEYS: LazyLock<Regex> =
    LazyLock::new(|| build(&format!(r"{B_START}(?:{GEOMETRY_WORDS}){{WS}}*=")));
static NORMALSIZE: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\renewcommand{{WS}}*\{{?\\(?:@normalsize|normalsize){B_END}"
    ))
});
static SAVETREES: LazyLock<Regex> = LazyLock::new(|| build(r"(^|,){WS}*savetrees{WS}*(,|$)"));
static CLASS_SIZE: LazyLock<Regex> =
    LazyLock::new(|| build(r"(?:^|,){WS}*([0-9]+(?:\.[0-9]+)?pt){WS}*(?:,|$)"));
static FONTSIZE: LazyLock<Regex> =
    LazyLock::new(|| build(r"\\fontsize{WS}*\{[^}]*\}{WS}*\{[^}]*\}{WS}*\\selectfont[^\n]*"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| build(r"^{WS}*([+-]?[0-9]*\.?[0-9]+)"));

/// The first number in a LaTeX value such as `0.95`, `.9` or `-2mm`.
fn num(s: &str) -> Option<f64> {
    let caps = NUMBER.captures(s).ok().flatten()?;
    caps[1].parse::<f64>().ok()
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_cls(path: &str) -> bool {
    path.len() >= 4
        && path.is_char_boundary(path.len() - 4)
        && path[path.len() - 4..].eq_ignore_ascii_case(".cls")
}

/// Profiles that get the layout check: a page limit or a named style file, never generic/thesis.
fn layout_check_applies(profile: &VenueProfile) -> bool {
    if profile.id == "generic" || profile.id == "thesis" {
        return false;
    }
    profile.page_limit.is_some() || profile.style_files.as_ref().is_some_and(|f| !f.is_empty())
}

fn problem(file: &str, line: usize, kind: &str, what: &str, fix: &str) -> Problem {
    let mut data = Map::new();
    data.insert("kind".into(), Value::String(kind.into()));
    Problem {
        rule: "layout-tampering".into(),
        check: CheckId::Venue,
        severity: Severity::Warning,
        message: format!("{what}; check that your venue allows this"),
        location: Some(Location {
            file: Some(file.to_string()),
            line: Some(u32::try_from(line).unwrap_or(u32::MAX)),
            ..Location::default()
        }),
        detail: None,
        fix: Some(fix.to_string()),
        related: None,
        evidence: None,
        data: Some(data),
    }
}

const CHECK_FIX: &str = "Remove it, or check the venue’s formatting rules before you keep it";
const STYLE_FIX: &str = "Remove it and use the venue’s style file as shipped";

fn group<'a>(caps: &'a Captures<'_>, n: usize) -> Option<&'a str> {
    caps.get(n).map(|m| m.as_str())
}

/// `layout-tampering`: source commands commonly used to squeeze text into a page limit. Class
/// files and the style files the profile names are skipped (they define these values). Margin,
/// text-block and font-size changes are only looked for when the profile names a style file,
/// because only then is there an official layout to depart from.
#[must_use]
pub fn layout_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    if !layout_check_applies(profile) {
        return Vec::new();
    }
    let named: HashSet<&str> = profile
        .style_files
        .iter()
        .flatten()
        .map(|f| f.name.as_str())
        .collect();
    let strict = !named.is_empty();
    let files: Vec<TexFile> = ctx
        .tex_files
        .unwrap_or(&[])
        .iter()
        .filter(|f| !is_cls(&f.path) && !named.contains(base_name(&f.path)))
        .cloned()
        .collect();
    let mut out: Vec<Problem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |p: Problem| {
        let loc = p.location.as_ref().expect("location");
        let kind = p
            .data
            .as_ref()
            .and_then(|d| d.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let key = format!(
            "{}:{}:{}",
            loc.file.as_deref().unwrap_or(""),
            loc.line.unwrap_or(0),
            kind
        );
        if seen.insert(key) {
            out.push(p);
        }
    };

    for f in &files {
        let stripped = strip_comments(&f.content);
        let lines: Vec<&str> = stripped.split('\n').collect();
        let near_anchor = |i: usize| {
            lines[i.saturating_sub(NEAR)..(i + NEAR + 1).min(lines.len())]
                .iter()
                .any(|l| NEAR_ANCHOR.is_match(l).unwrap_or(false))
        };
        for (i, line) in lines.iter().enumerate() {
            let n = i + 1;
            if let Ok(Some(neg)) = NEG_VSPACE.captures(line)
                && near_anchor(i)
            {
                add(problem(
                    &f.path,
                    n,
                    "negative-vspace",
                    &format!(
                        "`\\{}{{{}}}` pulls a figure, table or heading closer to the text",
                        &neg[1], &neg[2]
                    ),
                    CHECK_FIX,
                ));
            }
            if let Ok(Some(skip)) = NEG_SKIP.captures(line) {
                add(problem(
                    &f.path,
                    n,
                    "negative-skip",
                    &format!(
                        "`\\{}` is set to {}, which shrinks the space around floats or equations",
                        &skip[1],
                        trim(&skip[2])
                    ),
                    CHECK_FIX,
                ));
            }
            let stretch = match STRETCH_A.captures(line) {
                Ok(Some(c)) => Some(c),
                _ => STRETCH_B.captures(line).ok().flatten(),
            };
            if let Some(stretch) = stretch {
                let text = group(&stretch, 1).unwrap_or("");
                if num(text).is_some_and(|factor| factor < 1.0) {
                    add(problem(
                        &f.path,
                        n,
                        "line-spacing",
                        &format!("Line spacing is set to {} (below 1)", trim(text)),
                        CHECK_FIX,
                    ));
                }
            }
            if strict {
                if let Ok(Some(len)) = LENGTH.captures(line) {
                    let name = group(&len, 1).or_else(|| group(&len, 2)).unwrap_or("");
                    add(problem(
                        &f.path,
                        n,
                        "page-length",
                        &format!("`\\{name}` is changed from the venue’s style"),
                        STYLE_FIX,
                    ));
                }
                if GEOMETRY_LINE.is_match(line).unwrap_or(false)
                    && line.contains("geometry")
                    && GEOMETRY_KEYS.is_match(line).unwrap_or(false)
                {
                    add(problem(
                        &f.path,
                        n,
                        "geometry",
                        "The `geometry` package changes margins or the text block",
                        STYLE_FIX,
                    ));
                }
                if NORMALSIZE.is_match(line).unwrap_or(false) {
                    add(problem(
                        &f.path,
                        n,
                        "font-size",
                        "The base font size (`\\normalsize`) is redefined",
                        STYLE_FIX,
                    ));
                }
            }
        }
    }

    for u in find_commands(&files, &["usepackage", "RequirePackage"]) {
        if SAVETREES.is_match(&u.arg).unwrap_or(false) {
            add(problem(
                &u.file,
                u.line,
                "savetrees",
                "The `savetrees` package shrinks margins, spacing and fonts",
                "Remove it; most venues do not allow it",
            ));
        }
    }

    if strict {
        for u in find_commands(&files, &["documentclass"]) {
            let size = u
                .optional
                .as_deref()
                .filter(|o| !o.is_empty())
                .and_then(|o| CLASS_SIZE.captures(o).ok().flatten());
            // 10pt and up are what the official kits load themselves: only a shrunken size counts.
            if let Some(size) = size.filter(|s| {
                s[1].trim_end_matches("pt")
                    .parse::<f64>()
                    .is_ok_and(|n| n < 10.0)
            }) {
                add(problem(
                    &u.file,
                    u.line,
                    "font-size",
                    &format!("The class option {} sets the base font size", &size[1]),
                    "Remove it unless the venue’s instructions ask for that size",
                ));
            }
        }
        let main: Vec<TexFile> = files
            .iter()
            .filter(|f| Some(f.path.as_str()) == ctx.main)
            .cloned()
            .collect();
        for hit in grep_tex(&main, &FONTSIZE) {
            let (body, before) = match files.iter().find(|x| x.path == hit.file) {
                Some(f) => {
                    let stripped = strip_comments(&f.content);
                    let body = stripped
                        .find("\\begin{document}")
                        .map(|b| utf16_len(&stripped[..b]));
                    let before: Vec<&str> = stripped.split('\n').take(hit.line).collect();
                    (body, utf16_len(&before.join("\n")))
                }
                None => (None, 0),
            };
            if body.is_none_or(|b| before < b) {
                add(problem(
                    &hit.file,
                    hit.line,
                    "font-size",
                    "The base font size is set in the preamble with `\\fontsize`",
                    STYLE_FIX,
                ));
            }
        }
    }
    let mut order: HashMap<&str, usize> = HashMap::new();
    for (n, f) in files.iter().enumerate() {
        order.insert(f.path.as_str(), n);
    }
    let rank = |p: &Problem| {
        p.location
            .as_ref()
            .and_then(|l| l.file.as_deref())
            .and_then(|f| order.get(f))
            .copied()
            .unwrap_or(0)
    };
    out.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then_with(|| {
            a.location
                .as_ref()
                .and_then(|l| l.line)
                .cmp(&b.location.as_ref().and_then(|l| l.line))
        })
    });
    out
}
