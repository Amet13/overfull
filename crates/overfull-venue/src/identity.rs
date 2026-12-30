//! Anonymity checks that look for the author in file metadata and sources, ported from
//! `anonymity-paths.ts`, `pdfPathProblems` (`anonymity.ts`), `git-identity.ts` and
//! `source-metadata.ts`.

use crate::anonymity::{anon, author_names, has_name_letters, simple_macros};
use crate::context::VenueContext;
use crate::disclosure::{WS, ci, utf16_len, utf16_prefix};
use crate::tex::{TexFile, find_commands, is_js_space, read_group};
use fancy_regex::{Captures, Regex};
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const MAX_REPORTED: usize = 10;
const JS_B: &str = "(?:(?<=[A-Za-z0-9_])(?![A-Za-z0-9_])|(?<![A-Za-z0-9_])(?=[A-Za-z0-9_]))";

fn build(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

/// A home-directory path that carries a user name: `/home/jsmith/`, `C:\Users\jsmith\`.
pub(crate) static HOME_PATH: LazyLock<Regex> = LazyLock::new(|| {
    build(
        r"(?:/(?:home|Users)/(?!(?:Shared|runner|root)(?![A-Za-z0-9_]))[A-Za-z0-9._-]{2,}/|[A-Za-z]:[\\/]+Users[\\/]+(?!(?:Public|Default)(?![A-Za-z0-9_]))[A-Za-z0-9._ -]{2,}[\\/])",
    )
});

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn problem(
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

fn page_location(page: u32) -> Option<Location> {
    (page != 0).then(|| Location {
        page: Some(page),
        ..Location::default()
    })
}

fn data(pairs: &[(&str, &str)]) -> Option<Map<String, Value>> {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert((*k).into(), Value::String((*v).into()));
    }
    Some(m)
}

/// The PDF metadata fields and page texts the PDF-side checks read, with the page number.
fn pdf_fields<'a>(ctx: &VenueContext<'a>) -> Vec<(String, &'a str, u32)> {
    let Some(facts) = ctx.facts else {
        return Vec::new();
    };
    let info = &facts.info;
    let mut fields = Vec::new();
    for (name, value) in [
        ("Title", &info.title),
        ("Subject", &info.subject),
        ("Keywords", &info.keywords),
        ("Creator", &info.creator),
        ("Producer", &info.producer),
    ] {
        if let Some(v) = value {
            fields.push((name.to_string(), v.as_str(), 0));
        }
    }
    for p in &facts.pages {
        fields.push((format!("page {} text", p.number), p.text.as_str(), p.number));
    }
    fields
}

/// `anonymity-pdf-path`: a home-directory path in the PDF metadata or page text.
#[must_use]
pub fn pdf_path_problems(ctx: &VenueContext) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (field, value, page) in pdf_fields(ctx) {
        if value.is_empty() {
            continue;
        }
        let Ok(Some(m)) = HOME_PATH.find(value) else {
            continue;
        };
        let user = m
            .as_str()
            .split(['\\', '/'])
            .rfind(|s| !s.is_empty())
            .unwrap_or("");
        problems.push(problem(
            "anonymity-pdf-path",
            Severity::Warning,
            format!("PDF {field} contains a home-directory path of \"{user}\""),
            page_location(page),
            "Rebuild from a neutral folder (e.g. a CI container or `/tmp/paper`), and remove the path from the metadata or text".into(),
            data(&[("field", &field), ("user", user)]),
        ));
        if problems.len() >= 10 {
            break;
        }
    }
    problems
}

static LETTERS2: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\p{L}{2,}").expect("regex"));

fn letters2(s: &str) -> bool {
    LETTERS2.is_match(s).unwrap_or(false)
}

/// A name of two or more words, each with letters, as in git's `user.name`.
fn is_full_name(name: &str) -> bool {
    let words: Vec<&str> = js_trim(name)
        .split(is_js_space)
        .filter(|w| !w.is_empty())
        .collect();
    words.len() >= 2 && words.iter().all(|w| letters2(w))
}

fn escape_re(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Matches `needle` as a whole word, ignoring case and runs of white space.
fn word_regex(needle: &str, not_after: &str) -> Regex {
    let body = js_trim(needle)
        .split(is_js_space)
        .filter(|w| !w.is_empty())
        .map(escape_re)
        .collect::<Vec<_>>()
        .join(&format!("{WS}+"));
    crate::fancy::new(&format!(
        "(?i)(?<![\\p{{L}}\\p{{N}}{not_after}]){body}(?![\\p{{L}}\\p{{N}}])"
    ))
    .expect("regex")
}

/// `anonymity-git-identity`: the git `user.name`, or the owner of a git remote, written in
/// the PDF metadata or page text.
#[must_use]
pub fn git_identity_problems(ctx: &VenueContext) -> Vec<Problem> {
    if ctx.facts.is_none() {
        return Vec::new();
    }
    let names: Vec<&String> = ctx
        .git_user_names
        .unwrap_or(&[])
        .iter()
        .filter(|n| is_full_name(n))
        .collect();
    let owners: Vec<&String> = ctx
        .repo_owners
        .unwrap_or(&[])
        .iter()
        .filter(|o| utf16_len(o) >= 4)
        .collect();
    if names.is_empty() && owners.is_empty() {
        return Vec::new();
    }
    let fields = pdf_fields(ctx);
    let mut needles: Vec<(&str, &str, Regex)> = Vec::new();
    for n in names {
        needles.push((n, "git user name", word_regex(n, "")));
    }
    for o in owners {
        needles.push((o, "git remote owner", word_regex(o, "/@.")));
    }
    let mut problems = Vec::new();
    let mut seen: HashSet<(String, &str)> = HashSet::new();
    for (field, value, page) in fields {
        if value.is_empty() {
            continue;
        }
        for (who, kind, re) in &needles {
            let key = (field.clone(), *who);
            if seen.contains(&key) || !re.is_match(value).unwrap_or(false) {
                continue;
            }
            seen.insert(key);
            problems.push(problem(
                "anonymity-git-identity",
                Severity::Error,
                format!("PDF {field} contains the {kind} \"{who}\""),
                page_location(page),
                "Remove the name from the text or metadata for the review version".into(),
                data(&[("field", &field), ("name", who), ("source", kind)]),
            ));
            if problems.len() >= MAX_REPORTED {
                return problems;
            }
        }
    }
    problems
}

/// Longest macro name chain followed when a `pdfauthor` value is a macro.
const MAX_HOPS: usize = 4;

static PDFAUTHOR: LazyLock<Regex> =
    LazyLock::new(|| build(&format!("(?<![A-Za-z]){}{{WS}}*={{WS}}*", ci("pdfauthor"))));
static PDFINFO_AUTHOR: LazyLock<Regex> = LazyLock::new(|| build(r"/Author{WS}*\(([^)]*)\)"));
static MACRO_NAME: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(&format!(r"\\([A-Za-z@]+){JS_B}")).expect("regex"));
static COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\\[A-Za-z@]+\*?").expect("regex"));
static MARKUP: LazyLock<Regex> = LazyLock::new(|| crate::fancy::new(r"[{}$^_~&]").expect("regex"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| build("{WS}+"));

/// The value of `pdfauthor=...` in a key-value list.
fn pdfauthor_value(list: &str) -> Option<String> {
    let m = PDFAUTHOR.find(list).ok().flatten()?;
    let at = m.end();
    if list.as_bytes().get(at) == Some(&b'{') {
        return read_group(list, at).map(|(v, _)| v.to_string());
    }
    let rest = &list[at..];
    let value = rest.find(',').map_or(rest, |i| &rest[..i]);
    Some(js_trim(value).to_string())
}

/// Text a `pdfauthor` value stands for: known macros expanded, markup dropped.
fn resolve(value: &str, macros: &HashMap<String, String>) -> String {
    let mut text = value.to_string();
    for _ in 0..MAX_HOPS {
        let next = MACRO_NAME
            .replace_all(&text, |c: &Captures| {
                let name = c.get(1).map_or("", |m| m.as_str());
                macros
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| c.get(0).map_or("", |m| m.as_str()).to_string())
            })
            .into_owned();
        if next == text {
            break;
        }
        text = next;
    }
    let text = COMMAND.replace_all(&text, " ");
    let text = MARKUP.replace_all(&text, " ");
    let text = SPACES.replace_all(&text, " ");
    js_trim(&text).to_string()
}

/// `anonymity-pdfauthor-source`: `pdfauthor` given in the sources names someone.
#[must_use]
pub fn pdfauthor_source_problems(files: &[TexFile]) -> Vec<Problem> {
    let uses = find_commands(
        files,
        &["hypersetup", "usepackage", "pdfinfo", "RequirePackage"],
    );
    if uses.is_empty() {
        return Vec::new();
    }
    let macros = simple_macros(files);
    let mut problems = Vec::new();
    for u in &uses {
        let value = match u.name.as_str() {
            "pdfinfo" => PDFINFO_AUTHOR
                .captures(&u.arg)
                .ok()
                .flatten()
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string()),
            "hypersetup" => pdfauthor_value(&u.arg),
            _ => match &u.optional {
                Some(opt)
                    if !opt.is_empty() && u.arg.split(',').any(|p| js_trim(p) == "hyperref") =>
                {
                    pdfauthor_value(opt)
                }
                _ => None,
            },
        };
        let Some(value) = value else { continue };
        let text = resolve(&value, &macros);
        if text.is_empty() || anon(&text) || !has_name_letters(&text) {
            continue;
        }
        let long = utf16_len(&text) > 60;
        problems.push(problem(
            "anonymity-pdfauthor-source",
            Severity::Error,
            format!(
                "`pdfauthor` is set to \"{}{}\" in the sources",
                utf16_prefix(&text, 60),
                if long { "…" } else { "" }
            ),
            Some(Location {
                file: Some(u.file.clone()),
                line: Some(u32::try_from(u.line).unwrap_or(u32::MAX)),
                ..Location::default()
            }),
            "Set `pdfauthor={Anonymous}` (or remove it) for the review version".into(),
            data(&[("author", &text)]),
        ));
    }
    problems
}

/// Name parts shorter than this (UTF-16 units) do not point at a person.
const MIN_PART: usize = 4;

static STEM_EXT: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\.[A-Za-z0-9]{2,5}$").expect("regex"));
static NON_LETTERS: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"[^\p{L}]+").expect("regex"));
static CAMEL: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"([a-z])([A-Z])").expect("regex"));

/// Lower-case letter runs of a file stem, splitting on separators and camelCase.
fn stem_parts(path: &str) -> Vec<String> {
    let name = path.rsplit(['\\', '/']).next().unwrap_or("");
    let stem = STEM_EXT.replace(name, "");
    let spaced = CAMEL.replace_all(&stem, "$1 $2");
    spaced
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// `anonymity-figure-filename`: an included figure whose file name contains a part of an
/// `\author` name.
#[must_use]
pub fn figure_filename_problems(ctx: &VenueContext) -> Vec<Problem> {
    let files = ctx.tex_files.unwrap_or(&[]);
    let names = author_names(files);
    if names.is_empty() {
        return Vec::new();
    }
    let parts: HashSet<String> = names
        .iter()
        .flat_map(|n| {
            NON_LETTERS
                .split(&n.to_lowercase())
                .filter_map(Result::ok)
                .filter(|p| utf16_len(p) >= MIN_PART)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let mut problems = Vec::new();
    for u in find_commands(files, &["includegraphics"]) {
        let Some(hit) = stem_parts(&u.arg).into_iter().find(|p| parts.contains(p)) else {
            continue;
        };
        problems.push(problem(
            "anonymity-figure-filename",
            Severity::Warning,
            format!(
                "Figure file name \"{}\" contains the author name \"{hit}\"",
                js_trim(&u.arg)
            ),
            Some(Location {
                file: Some(u.file.clone()),
                line: Some(u32::try_from(u.line).unwrap_or(u32::MAX)),
                ..Location::default()
            }),
            "Rename the figure file (for example `fig_ablation.pdf`) and update the `\\includegraphics` path".into(),
            data(&[("name", &hit)]),
        ));
    }
    problems
}
