//! The anonymity checks, ported from `anonymity.ts`: `anonymity-pdf-author`,
//! `anonymity-author-named`, `anonymity-acknowledgments` and `anonymity-self-reference`,
//! plus the helpers `simple_macros`, `class_anonymity` and `author_names`.
//!
//! Where the TypeScript counts UTF-16 units (macro body limits, the 60-character excerpt)
//! this port does too. A cut that would split a surrogate pair drops the half pair.

use crate::context::VenueContext;
use crate::disclosure::{WS, ci, utf16_len, utf16_prefix};
use crate::identity::{
    figure_filename_problems, git_identity_problems, pdf_path_problems, pdfauthor_source_problems,
};
use crate::image_metadata::image_metadata_problems;
use crate::tex::{TexFile, find_commands, grep_tex, is_js_space, read_group, strip_comments};
use crate::types::{AnonymizedByClass, VenueProfile};
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

/// Longest macro body kept, and the most expansion rounds.
const MAX_BODY: usize = 2000;
const MAX_ROUNDS: usize = 4;

/// JavaScript's `\b` (ASCII word characters).
const JS_B: &str = "(?:(?<=[A-Za-z0-9_])(?![A-Za-z0-9_])|(?<![A-Za-z0-9_])(?=[A-Za-z0-9_]))";
const B_START: &str = "(?<![A-Za-z0-9_])";
const B_END: &str = "(?![A-Za-z0-9_])";

fn build(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

/// `\S` of JavaScript.
const NOT_WS: &str = "(?:(?!{WS})(?s:.))";

static ANON: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        "{}|{}|{}|{}{{WS}}*{}|{}{{WS}}*{}{}?{{WS}}*(?:{}|{})",
        ci("anonym"),
        ci("blind"),
        ci("submission"),
        ci("paper"),
        ci("id"),
        ci("author"),
        ci("name"),
        ci("s"),
        ci("hidden"),
        ci("withheld")
    ))
});

static LETTERS2: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\p{L}{2,}").expect("regex"));

pub(crate) fn anon(s: &str) -> bool {
    ANON.is_match(s).unwrap_or(false)
}

pub(crate) fn has_name_letters(s: &str) -> bool {
    LETTERS2.is_match(s).unwrap_or(false)
}

static MACRO_DEF: LazyLock<Regex> = LazyLock::new(|| {
    build(
        r"\\(?:(?:re)?newcommand|providecommand)\*?{WS}*(?:\{{WS}*\\([A-Za-z@]+){WS}*\}|\\([A-Za-z@]+)){WS}*(?=\{)|\\[gex]?def{WS}*\\([A-Za-z@]+){WS}*(?=\{)",
    )
});

/// Argument-free macros defined in the sources, later definitions winning.
#[must_use]
pub fn simple_macros(files: &[TexFile]) -> HashMap<String, String> {
    let mut macros = HashMap::new();
    for f in files {
        let src = strip_comments(&f.content);
        let mut pos = 0;
        while pos <= src.len() {
            let Ok(Some(caps)) = MACRO_DEF.captures_from_pos(&src, pos) else {
                break;
            };
            let whole = caps.get(0).expect("match");
            pos = whole.end();
            let name = caps
                .get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str());
            let group = read_group(&src, whole.end());
            let (Some(name), Some((value, end))) = (name, group) else {
                continue;
            };
            if utf16_len(value) > MAX_BODY {
                continue;
            }
            macros.insert(name.to_string(), value.to_string());
            pos = end;
        }
    }
    macros
}

fn expand_macros(text: &str, macros: &HashMap<String, String>) -> String {
    if macros.is_empty() {
        return text.to_string();
    }
    let mut out = text.to_string();
    for _ in 0..MAX_ROUNDS {
        let mut changed = false;
        let mut budget = MAX_BODY * 4;
        let mut next = String::with_capacity(out.len());
        let b = out.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] != b'\\' || i + 1 >= b.len() {
                let c = out[i..].chars().next().expect("char");
                next.push(c);
                i += c.len_utf8();
                continue;
            }
            let start = i;
            i += 1;
            if b[i].is_ascii_alphabetic() || b[i] == b'@' {
                let from = i;
                while i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'@') {
                    i += 1;
                }
                let name = &out[from..i];
                match macros.get(name) {
                    Some(body) if utf16_len(body) <= budget => {
                        budget -= utf16_len(body);
                        changed = true;
                        next.push(' ');
                        next.push_str(body);
                        next.push(' ');
                    }
                    _ => next.push_str(&out[start..i]),
                }
            } else {
                let c = out[i..].chars().next().expect("char");
                i += c.len_utf8();
                next.push_str(&out[start..i]);
            }
        }
        out = next;
        if !changed {
            break;
        }
    }
    out
}

static ACK_SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(?:{}|{}|{}|{}|{})\*?{{WS}}*\{{{{WS}}*{}|\\{}\{{{}|\\{}(?:{})?{}{}",
        ci("section"),
        ci("chapter"),
        ci("subsection"),
        ci("paragraph"),
        ci("subsubsection"),
        ci("Acknowledg"),
        ci("begin"),
        ci("acknowledg"),
        ci("acknowledg"),
        ci("e"),
        ci("ments"),
        JS_B
    ))
});

static ACK_HEADING: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"^{{WS}}*(?:(?:[0-9]+(?:\.[0-9]+)*|[A-Z])\.?{{WS}}+)?(?:[Aa]cknowledge?ments?|ACKNOWLEDGE?MENTS?)(?:{{WS}}*(?:[.:]{{WS}}*)?$|{{WS}}*[.:]{{WS}}+{NOT_WS})"
    ))
});

fn problem(
    rule: &str,
    severity: Severity,
    message: String,
    location: Option<Location>,
    fix: String,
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
        data: None,
    }
}

fn line_u32(line: usize) -> u32 {
    u32::try_from(line).unwrap_or(u32::MAX)
}

fn acknowledgment_problems(ctx: &VenueContext) -> Vec<Problem> {
    let files = ctx.tex_files.unwrap_or(&[]);
    let hits = grep_tex(files, &ACK_SOURCE);
    let pages = ctx.facts.map_or(&[][..], |f| f.pages.as_slice());
    let make = |location: Location| {
        problem(
            "anonymity-acknowledgments",
            Severity::Warning,
            "Acknowledgments section in an anonymous submission".into(),
            Some(location),
            "Remove or comment out acknowledgments until the camera-ready version".into(),
        )
    };
    if pages
        .iter()
        .any(|p| !p.text.trim_matches(is_js_space).is_empty())
    {
        let Some(page) = pages.iter().find(|p| {
            p.text
                .split('\n')
                .any(|l| ACK_HEADING.is_match(l).unwrap_or(false))
        }) else {
            return Vec::new();
        };
        let location = match hits.first() {
            Some(hit) => Location {
                file: Some(hit.file.clone()),
                line: Some(line_u32(hit.line)),
                page: Some(page.number),
                ..Location::default()
            },
            None => Location {
                page: Some(page.number),
                ..Location::default()
            },
        };
        return vec![make(location)];
    }
    hits.into_iter()
        .map(|hit| {
            make(Location {
                file: Some(hit.file),
                line: Some(line_u32(hit.line)),
                ..Location::default()
            })
        })
        .collect()
}

static EQ_FALSE: LazyLock<Regex> =
    LazyLock::new(|| build(&format!("={{WS}}*{}{{WS}}*$", ci("false"))));

/// Option names given to a package or class, without `=false` ones.
fn option_names(optional: Option<&str>) -> Vec<String> {
    let Some(optional) = optional.filter(|o| !o.is_empty()) else {
        return Vec::new();
    };
    optional
        .split(',')
        .map(|o| o.trim_matches(is_js_space))
        .filter(|o| !o.is_empty() && !EQ_FALSE.is_match(o).unwrap_or(false))
        .map(|o| match o.find('=') {
            Some(eq) => o[..eq].trim_end_matches(is_js_space).to_string(),
            None => o.to_string(),
        })
        .collect()
}

/// Whether a venue class or package hides the authors in these sources.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClassAnonymity {
    /// The class or package is loaded.
    pub loaded: bool,
    /// It is loaded in review mode, so it prints "Anonymous" itself.
    pub anonymized: bool,
    /// Why review mode is off.
    pub reason: Option<String>,
    /// How to turn review mode on.
    pub how: Option<String>,
}

/// Whether the venue class or package named in `rule` hides the authors in these sources.
/// Only `.tex` files count.
#[must_use]
pub fn class_anonymity(rule: &AnonymizedByClass, sources: &[TexFile]) -> ClassAnonymity {
    let files: Vec<TexFile> = sources
        .iter()
        .filter(|f| f.path.to_ascii_lowercase().ends_with(".tex"))
        .cloned()
        .collect();
    let loads: Vec<_> = find_commands(&files, &["documentclass", "usepackage", "RequirePackage"])
        .into_iter()
        .filter(|u| {
            u.arg
                .split(',')
                .any(|n| n.trim_matches(is_js_space) == rule.package)
        })
        .collect();
    if loads.is_empty() {
        return ClassAnonymity::default();
    }
    let options: Vec<String> = loads
        .iter()
        .flat_map(|u| option_names(u.optional.as_deref()))
        .collect();
    let has = |o: &String| options.contains(o);
    let not_anonymized = |reason: String, how: String| ClassAnonymity {
        loaded: true,
        anonymized: false,
        reason: Some(reason),
        how: Some(how),
    };
    if let Some(off) = rule
        .unless_options
        .as_ref()
        .and_then(|l| l.iter().find(|o| has(o)))
    {
        return not_anonymized(
            format!("it is loaded with the `{off}` option"),
            "remove that option".into(),
        );
    }
    if let Some(with) = &rule.with_options
        && !with.iter().any(has)
    {
        let need = with
            .iter()
            .map(|o| format!("`{o}`"))
            .collect::<Vec<_>>()
            .join(" or ");
        let first = with.first().map_or("undefined", String::as_str);
        return not_anonymized(
            format!("it is loaded without the {need} option"),
            format!("add the `{first}` option"),
        );
    }
    for cmd in rule.unless_commands.iter().flatten() {
        if let Ok(re) = crate::fancy::new(&format!("\\\\{cmd}(?![A-Za-z@])"))
            && !grep_tex(&files, &re).is_empty()
        {
            return not_anonymized(
                format!("the source uses `\\{cmd}`"),
                "remove or comment out that command".into(),
            );
        }
    }
    ClassAnonymity {
        loaded: true,
        anonymized: true,
        reason: None,
        how: None,
    }
}

static AUTHOR_DROP: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        r"\\(?:and|And|AND|thanks|footnote|email|affil|inst|orcid){B_END}(?:{{WS}}*\{{[^}}]*\}})?"
    ))
});
static BREAKS: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\\\\(?:\[[^\]]*\])?").expect("regex"));
static COMMANDS: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\\[A-Za-z@]+\*?").expect("regex"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| build("{WS}+"));

fn author_text(arg: &str, macros: &HashMap<String, String>) -> String {
    let s = expand_macros(arg, macros);
    let s = AUTHOR_DROP.replace_all(&s, " ");
    let s = BREAKS.replace_all(&s, " ");
    let s = COMMANDS.replace_all(&s, " ");
    let s: String = s
        .chars()
        .map(|c| if "{}$^_~&,;".contains(c) { ' ' } else { c })
        .collect();
    let s = SPACES.replace_all(&s, " ");
    s.trim_matches(is_js_space).to_string()
}

static NOT_A_NAME: LazyLock<Regex> = LazyLock::new(|| {
    build(
        r"\\(?:thanks|footnote|email|affil|affiliation|inst|orcid|IEEEauthorblockA){WS}*(?:\[[^\]]*\])?{WS}*\{(?:[^{}]|\{[^{}]*\})*\}",
    )
});

static AFFILIATION: LazyLock<Regex> = LazyLock::new(|| {
    let ci_u = |w: &str| {
        // Non-unicode JavaScript `/i` also folds a-umlaut, e-acute and a-grave.
        ci(w)
            .replace('ä', "[äÄ]")
            .replace('é', "[éÉ]")
            .replace('à', "[àÀ]")
    };
    let words = [
        "Univ",
        "University",
        "Universit[äéà]t?",
        "Institute",
        "Institut",
        "College",
        "Department",
        "Dept",
        "School",
        "Laborator(?:y|ies)",
        "Lab",
        "Inc",
        "Corp(?:oration)?",
        "Center",
        "Centre",
        "Research",
        "Academy",
        "Hospital",
        "Google",
        "Microsoft",
        "Meta",
        "DeepMind",
        "OpenAI",
    ];
    let alts: Vec<String> = words
        .iter()
        .map(|w| {
            // Case-fold only the literal letters, keeping the group syntax.
            let mut out = String::new();
            let mut rest = *w;
            while !rest.is_empty() {
                if let Some(stripped) = rest.strip_prefix("[äéà]") {
                    out.push_str("[äÄéÉàÀ]");
                    rest = stripped;
                } else if let Some(stripped) = rest.strip_prefix("(?:y|ies)") {
                    out += &format!("(?:{}|{})", ci_u("y"), ci_u("ies"));
                    rest = stripped;
                } else if let Some(stripped) = rest.strip_prefix("(?:oration)?") {
                    out += &format!("(?:{})?", ci_u("oration"));
                    rest = stripped;
                } else if let Some(stripped) = rest.strip_prefix("t?") {
                    out += &format!("{}?", ci_u("t"));
                    rest = stripped;
                } else {
                    let c = rest.chars().next().expect("char");
                    out.push_str(&ci_u(&c.to_string()));
                    rest = &rest[c.len_utf8()..];
                }
            }
            out
        })
        .collect();
    build(&format!("@|[0-9]|{JS_B}(?:{}){JS_B}", alts.join("|")))
});

static AUTHOR_SPLIT: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(&format!(
        r"\\\\(?:\[[^\]]*\])?|\\(?:and|And|AND){B_END}|[,;]"
    ))
    .expect("regex")
});

fn split_parts<'a>(re: &Regex, s: &'a str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut last = 0;
    for m in re.find_iter(s).map_while(Result::ok) {
        parts.push(&s[last..m.start()]);
        last = m.end();
    }
    parts.push(&s[last..]);
    parts
}

/// The people named in `\author{...}`, one name each, whether or not the venue class hides
/// them in review mode. Names that say "Anonymous" are left out.
#[must_use]
pub fn author_names(files: &[TexFile]) -> Vec<String> {
    let uses = find_commands(files, &["author"]);
    let macros = if uses.is_empty() {
        HashMap::new()
    } else {
        simple_macros(files)
    };
    let none = HashMap::new();
    let mut names = Vec::new();
    for u in &uses {
        let expanded = expand_macros(&u.arg, &macros);
        let cleaned = NOT_A_NAME.replace_all(&expanded, " ");
        for part in split_parts(&AUTHOR_SPLIT, &cleaned) {
            if AFFILIATION.is_match(part).unwrap_or(false) {
                continue;
            }
            let name = author_text(part, &none);
            if !name.is_empty() && !anon(&name) && has_name_letters(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn author_fix(profile: Option<&VenueProfile>, cls: Option<&ClassAnonymity>) -> String {
    if let Some(rule) = profile.and_then(|p| p.anonymized_by_class.as_ref())
        && let Some(cls) = cls
        && let Some(reason) = &cls.reason
    {
        return format!(
            "`{}` hides the authors only in review mode, but {reason}: {} for the review version, or use `\\author{{Anonymous}}`",
            rule.package,
            cls.how.as_deref().unwrap_or("")
        );
    }
    "Use `\\author{Anonymous}` or the venue class’s review/anonymous option".into()
}

static SELF_REF: LazyLock<Regex> = LazyLock::new(|| {
    let alt = |l: &[&str]| l.iter().map(|w| ci(w)).collect::<Vec<_>>().join("|");
    build(&format!(
        "{B_START}(?:{}){{WS}}+(?:{}){{WS}}+(?:{}){B_END}",
        alt(&["our", "my"]),
        alt(&["previous", "prior", "earlier", "own", "recent"]),
        alt(&[
            "work",
            "paper",
            "papers",
            "study",
            "studies",
            "publication",
            "results",
            "result"
        ])
    ))
});

/// The anonymity problems of a project.
#[must_use]
pub fn anonymity_problems(ctx: &VenueContext, profile: Option<&VenueProfile>) -> Vec<Problem> {
    let mut problems = Vec::new();
    let pdf_author = ctx.facts.and_then(|f| {
        f.info
            .author
            .clone()
            .or_else(|| f.xmp.creators.as_ref().map(|c| c.join(", ")))
    });
    if let Some(author) = pdf_author
        && !author.is_empty()
        && !anon(&author)
    {
        let mut data = Map::new();
        data.insert("author".into(), Value::String(author.clone()));
        let mut p = problem(
            "anonymity-pdf-author",
            Severity::Error,
            format!("PDF metadata names the author: \"{author}\""),
            None,
            "Set `\\hypersetup{pdfauthor={Anonymous}}` (or remove `pdfauthor`) for the review version".into(),
        );
        p.data = Some(data);
        problems.push(p);
    }
    let files = ctx.tex_files.unwrap_or(&[]);
    let cls = profile
        .and_then(|p| p.anonymized_by_class.as_ref())
        .map(|rule| class_anonymity(rule, files));
    let authors = if cls.as_ref().is_some_and(|c| c.anonymized) {
        Vec::new()
    } else {
        find_commands(files, &["author"])
    };
    let macros = if authors.is_empty() {
        HashMap::new()
    } else {
        simple_macros(files)
    };
    for u in &authors {
        let text = author_text(&u.arg, &macros);
        if text.is_empty() || anon(&text) || !has_name_letters(&text) {
            continue;
        }
        let long = utf16_len(&text) > 60;
        problems.push(problem(
            "anonymity-author-named",
            Severity::Error,
            format!(
                "\\author names someone: \"{}{}\"",
                utf16_prefix(&text, 60),
                if long { "…" } else { "" }
            ),
            Some(Location {
                file: Some(u.file.clone()),
                line: Some(line_u32(u.line)),
                ..Location::default()
            }),
            author_fix(profile, cls.as_ref()),
        ));
    }
    problems.extend(pdf_path_problems(ctx));
    problems.extend(git_identity_problems(ctx));
    problems.extend(image_metadata_problems(ctx));
    problems.extend(pdfauthor_source_problems(files));
    problems.extend(figure_filename_problems(ctx));
    problems.extend(acknowledgment_problems(ctx));
    for hit in grep_tex(files, &SELF_REF) {
        problems.push(problem(
            "anonymity-self-reference",
            Severity::Info,
            format!("Possible self-identification: \"{}\"", hit.text),
            Some(Location {
                file: Some(hit.file),
                line: Some(line_u32(hit.line)),
                ..Location::default()
            }),
            "Cite your earlier work in the third person (\"Smith et al. [3] showed…\")".into(),
        ));
    }
    problems
}
