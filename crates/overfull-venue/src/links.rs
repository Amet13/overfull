//! The `anonymity-link` check, ported from `links.ts`: links in the source that can
//! identify the authors (repositories and personal pages of an author, "our code" links).
//!
//! `new URL` of JavaScript is the WHATWG parser, as is the `url` crate. JavaScript's `\s`,
//! `\S` and `\b` are spelled out as the JavaScript space set and ASCII lookarounds.

use crate::anonymity::author_names;
use crate::context::VenueContext;
use crate::disclosure::{WS, ci, utf16_prefix};
use crate::tex::{is_js_space, strip_comments};
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity, code_point_column};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
use url::Url;

/// Anonymizing services: links to these are fine in a double-blind submission.
const ANONYMIZERS: [&str; 1] = ["anonymous.4open.science"];

/// Code-hosting sites where the first path segment is a user or organization name.
pub const USER_HOSTS: [&str; 3] = ["github.com", "gitlab.com", "bitbucket.org"];

const B_START: &str = "(?<![A-Za-z0-9_])";
const B_END: &str = "(?![A-Za-z0-9_])";

fn build(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

static URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    build(&format!(
        "{}{}://[^{}{{}}\\\\|<>\"^`]+",
        ci("http"),
        "[sS]?",
        &WS[1..WS.len() - 1]
    ))
});

static OWN_LINK: LazyLock<Regex> = LazyLock::new(|| {
    let words = |list: &[&str]| -> String {
        list.iter()
            .map(|w| {
                // Literal words become ASCII case-insensitive; `{WS}` and groups stay.
                let mut out = String::new();
                let mut rest = *w;
                while !rest.is_empty() {
                    if let Some(r) = rest.strip_prefix("{WS}") {
                        out.push_str("{WS}");
                        rest = r;
                    } else {
                        let c = rest.chars().next().expect("char");
                        if c.is_ascii_alphabetic() {
                            out.push_str(&ci(&c.to_string()));
                        } else {
                            out.push(c);
                        }
                        rest = &rest[c.len_utf8()..];
                    }
                }
                out
            })
            .collect::<Vec<_>>()
            .join("|")
    };
    let not_ws = format!("(?:(?!{WS})(?s:.))");
    let nouns = words(&[
        "code(?:base)?",
        "implementation",
        "repository",
        "repo",
        "project(?:{WS}+page)?",
        "website",
        "web{WS}*page",
        "homepage",
        "page",
        "data(?:set)?s?",
        "models?",
        "tool(?:kit)?",
        "library",
        "software",
        "benchmark",
        "demo",
    ]);
    let verbs = words(&["release", "publish", "provide", "open[- ]?source", "share"]);
    let make = format!(
        "{}{{WS}}+(?:{not_ws}+{{WS}}+){{0,3}}{}",
        ci("make"),
        ci("available")
    );
    let a = format!(
        "{B_START}(?:{}|{}){{WS}}+(?:{nouns}){B_END}",
        ci("our"),
        ci("my")
    );
    let b = format!(
        "{B_START}(?:{}|{}){{WS}}+(?:{verbs}|{make}){B_END}",
        ci("we"),
        ci("I")
    );
    let c = format!(
        "{B_START}{}{{WS}}+(?:{}|{}{{WS}}+{}){{WS}}+(?:{}{{WS}}+)?(?:{}|{}){B_END}",
        ci("code"),
        ci("is"),
        ci("will"),
        ci("be"),
        ci("publicly"),
        ci("available"),
        ci("released")
    );
    build(&format!("(?:{a}|{b}|{c})"))
});

static TILDE: LazyLock<Regex> = LazyLock::new(|| crate::fancy::new(r"/~([^/]+)").expect("regex"));
static PAGES: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"^([^.]+)\.(?:github|gitlab)\.io$").expect("regex"));
static SITES: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"^/(?:site|view)/([^/]+)").expect("regex"));
static EDU: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"(^|\.)(edu|ac\.[a-z]{2}|edu\.[a-z]{2})$").expect("regex"));
static AND: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(&format!("[,;&]|{B_START}and{B_END}")).expect("regex"));
/// An account made for the submission ("anonymous-cvpr", "anon-2027") names nobody.
static ANON_ACCOUNT: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(r"(?i)^anon(?:ymous|ymized)?(?:[-_.0-9]|$)").expect("regex")
});
static ANONYM: LazyLock<Regex> = LazyLock::new(|| crate::fancy::new(&ci("anonym")).expect("regex"));

/// What a link points to, and whose it is when the URL names someone.
struct Target {
    what: String,
    owner: Option<String>,
}

fn target(url: &Url) -> Option<Target> {
    let host_raw = url.host_str().unwrap_or("").to_lowercase();
    let host = host_raw.strip_prefix("www.").unwrap_or(&host_raw);
    if ANONYMIZERS
        .iter()
        .any(|a| host == *a || host.ends_with(&format!(".{a}")))
    {
        return None;
    }
    if host == "osf.io" && url.query_pairs().any(|(k, _)| k == "view_only") {
        return None;
    }
    let path = url.path();
    let tilde = TILDE
        .captures(path)
        .ok()
        .flatten()
        .map(|c| c[1].to_string());
    if USER_HOSTS.contains(&host) {
        let user = path.split('/').find(|s| !s.is_empty())?;
        if ANON_ACCOUNT.is_match(user).unwrap_or(false) {
            return None;
        }
        return Some(Target {
            what: format!("a {host} page of \"{user}\""),
            owner: Some(user.to_string()),
        });
    }
    if let Ok(Some(c)) = PAGES.captures(host) {
        return Some(Target {
            what: format!("a personal page ({host})"),
            owner: Some(c[1].to_string()),
        });
    }
    if host == "sites.google.com" {
        let site = SITES
            .captures(path)
            .ok()
            .flatten()
            .map(|c| c[1].to_string());
        return Some(Target {
            what: "a personal Google Sites page".to_string(),
            owner: site,
        });
    }
    if let Some(t) = tilde {
        return Some(Target {
            what: "a personal page (a ~user path)".to_string(),
            owner: Some(t),
        });
    }
    if EDU.is_match(host).unwrap_or(false) {
        return Some(Target {
            what: format!("an institutional page ({host})"),
            owner: None,
        });
    }
    None
}

/// Letters only, lower case, without accents: "Jöns-Jakob" → "jonsjakob".
fn letters(s: &str) -> String {
    let stripped: String = s
        .nfd()
        .filter(|c| !is_mark(*c))
        .collect::<String>()
        .to_lowercase();
    stripped
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

fn is_mark(c: char) -> bool {
    static MARK: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^\p{M}$").expect("regex"));
    let mut buf = [0u8; 4];
    MARK.is_match(c.encode_utf8(&mut buf))
}

struct Person {
    name: String,
    exact: HashSet<String>,
    contained: HashSet<String>,
}

/// Account names a person may use: "Jane Q. Doe" gives janedoe, jdoe, doejane, janed (whole
/// owner name, or its start when 4 letters or more) and doe… (inside the owner name, for a
/// surname or full name of 5 letters or more).
fn person(name: &str) -> Person {
    let words: Vec<String> = name
        .split(|c: char| is_js_space(c) || c == '~' || c == '.')
        .map(letters)
        .filter(|w| !w.is_empty())
        .collect();
    let first = words.first().cloned().unwrap_or_default();
    let last = words.last().cloned().unwrap_or_default();
    let mut exact = HashSet::new();
    let mut contained = HashSet::new();
    if words.len() >= 2 && !first.is_empty() && !last.is_empty() {
        let f0 = &first[..1];
        let l0 = &last[..1];
        for h in [
            format!("{first}{last}"),
            format!("{f0}{last}"),
            format!("{last}{first}"),
            format!("{first}{l0}"),
        ] {
            exact.insert(h);
        }
        if first.len() + last.len() >= 5 {
            contained.insert(format!("{first}{last}"));
        }
    }
    if last.len() >= 5 {
        contained.insert(last);
    }
    Person {
        name: name.to_string(),
        exact,
        contained,
    }
}

struct Identities {
    owners: HashSet<String>,
    people: Vec<Person>,
}

fn identities(ctx: &VenueContext) -> Identities {
    let mut names = author_names(ctx.tex_files.unwrap_or(&[]));
    let pdf_author = ctx.facts.and_then(|f| {
        f.info
            .author
            .clone()
            .or_else(|| f.xmp.creators.as_ref().map(|c| c.join(", ")))
    });
    if let Some(author) = pdf_author
        && !author.is_empty()
        && !ANONYM.is_match(&author).unwrap_or(false)
    {
        let mut start = 0;
        let mut parts = Vec::new();
        for m in AND.find_iter(&author).map_while(Result::ok) {
            parts.push(&author[start..m.start()]);
            start = m.end();
        }
        parts.push(&author[start..]);
        names.extend(
            parts
                .into_iter()
                .map(|n| n.trim_matches(is_js_space).to_string())
                .filter(|n| !n.is_empty()),
        );
    }
    Identities {
        owners: ctx
            .repo_owners
            .unwrap_or(&[])
            .iter()
            .map(|o| o.to_lowercase())
            .collect(),
        people: names
            .iter()
            .map(|n| person(n))
            .filter(|p| !p.exact.is_empty() || !p.contained.is_empty())
            .collect(),
    }
}

/// Why `owner` is one of the authors, or `None` when nothing says so.
fn whose_link(owner: &str, ids: &Identities) -> Option<String> {
    if ids.owners.contains(&owner.to_lowercase()) {
        return Some(format!("\"{owner}\" owns this project's git remote"));
    }
    let o = letters(owner);
    for p in &ids.people {
        let starts = p
            .exact
            .iter()
            .any(|h| o == *h || (h.len() >= 4 && o.starts_with(h.as_str())));
        if starts || p.contained.iter().any(|h| o.contains(h.as_str())) {
            return Some(format!("\"{owner}\" looks like the author {}", p.name));
        }
    }
    None
}

fn is_cls_or_sty(path: &str) -> bool {
    path.len() >= 4
        && path.is_char_boundary(path.len() - 4)
        && (path[path.len() - 4..].eq_ignore_ascii_case(".cls")
            || path[path.len() - 4..].eq_ignore_ascii_case(".sty"))
}

fn line_u32(line: usize) -> u32 {
    u32::try_from(line).unwrap_or(u32::MAX)
}

/// `anonymity-link`: links in the source that can identify the authors. A link to a
/// repository or personal page is reported when its owner is the owner of the project's git
/// remote or looks like an author's name (from `\author` or the PDF metadata), or when the
/// text presents it as the authors' own ("our code", "we release"). Links to other people's
/// repositories (a library the paper uses) are not. With nothing to compare with (no git
/// remote, no names), every such link is reported, since the check cannot tell whose it is.
/// Class and style files are not read; links to anonymizing services are allowed.
#[must_use]
pub fn anonymity_link_problems(ctx: &VenueContext) -> Vec<Problem> {
    let ids = identities(ctx);
    let known = !ids.owners.is_empty() || !ids.people.is_empty();
    let mut out = Vec::new();
    for f in ctx.tex_files.unwrap_or(&[]) {
        if is_cls_or_sty(&f.path) {
            continue;
        }
        let stripped = strip_comments(&f.content);
        let lines: Vec<&str> = stripped.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            for m in URL_RE.find_iter(line).map_while(Result::ok) {
                let raw = m.as_str().trim_end_matches(['.', ',', ';', ':', ')', ']']);
                let Ok(url) = Url::parse(raw) else {
                    continue;
                };
                let Some(t) = target(&url) else {
                    continue;
                };
                let context = format!("{}\n{line}", if i > 0 { lines[i - 1] } else { "" });
                let own = OWN_LINK
                    .is_match(&context)
                    .unwrap_or(false)
                    .then_some("the text presents it as the authors’ own".to_string());
                let because = t.owner.as_deref().and_then(|o| whose_link(o, &ids)).or(own);
                if known && because.is_none() {
                    continue;
                }
                let mut data = Map::new();
                data.insert("url".into(), Value::String(raw.to_string()));
                if let Some(o) = &t.owner {
                    data.insert("owner".into(), Value::String(o.clone()));
                }
                out.push(Problem {
                    rule: "anonymity-link".into(),
                    check: CheckId::Venue,
                    severity: Severity::Warning,
                    message: format!(
                        "Link to {} can identify the authors: {}",
                        t.what,
                        utf16_prefix(raw, 80)
                    ),
                    location: Some(Location {
                        file: Some(f.path.clone()),
                        line: Some(line_u32(i + 1)),
                        column: Some(code_point_column(line, m.start())),
                        end_line: Some(line_u32(i + 1)),
                        end_column: Some(code_point_column(line, m.start() + raw.len())),
                        page: None,
                    }),
                    detail: Some(match &because {
                        Some(b) => format!("Reported because {b}."),
                        None => "Overfull found no git remote and no author names to compare the link with, so it cannot tell whose it is.".to_string(),
                    }),
                    fix: Some("Use an anonymized copy (e.g. anonymous.4open.science), or remove the link for the review version. Ignore this if the link is not yours".into()),
                    related: None,
                    evidence: None,
                    data: Some(data),
                });
            }
        }
    }
    out
}
