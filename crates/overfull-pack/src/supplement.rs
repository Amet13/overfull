//! `overfull check --supplement <dir|zip>`: rules for the supplementary archive a venue
//! lets authors upload with the paper (`packages/core/src/supplement/index.ts`). The CLI
//! walks the folder or reads the zip and passes the entries in.

use fancy_regex::Regex as Fancy;
use overfull_model::{CheckId, Location, Problem, RuleInfo, Severity};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Number, Value};
use std::sync::LazyLock;

use crate::js::{to_fixed, trim, utf16_len};

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SupplementEntry {
    /// Path inside the archive or folder, with `/` separators.
    pub path: String,
    /// Uncompressed size in bytes.
    pub size: f64,
    /// The text of a small text file; absent for binaries and large files.
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplementOptions {
    /// Largest allowed total size in bytes (from the venue's call; never guessed).
    #[serde(default)]
    pub max_bytes: Option<f64>,
    /// Author names to look for in file names and text files.
    #[serde(default)]
    pub authors: Option<Vec<String>>,
}

const FORBIDDEN_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "__MACOSX",
    "__pycache__",
    ".ipynb_checkpoints",
    ".idea",
    ".vscode",
    "node_modules",
    ".venv",
];
const MAX_SCAN_LINE: usize = 4000;

static FORBIDDEN_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|/)(?:\.DS_Store|Thumbs\.db|\.env)$|\.(?:pyc|pyo|swp)$")
        .expect("valid pattern")
});
static README: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u)(?:^|/)readme(?:\.[a-z]+)?$").expect("valid pattern"));
static HARMLESS_EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i-u)@(?:example\.(?:com|org|net)|users\.noreply\.github\.com)$|^noreply@")
        .expect("valid pattern")
});
static DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}$").expect("valid pattern")
});
/// A home-directory path that carries a user name: `/home/jsmith/`, `/Users/jsmith/`,
/// `C:\Users\jsmith\`. (`\b` after a word is spelled as a look-ahead for an ASCII word
/// character.)
static HOME_PATH: LazyLock<Fancy> = LazyLock::new(|| {
    Fancy::new(
        r"(?:/(?:home|Users)/(?!(?:Shared|runner|root)(?![A-Za-z0-9_]))[A-Za-z0-9._-]{2,}/|[A-Za-z]:[\\/]+Users[\\/]+(?!(?:Public|Default)(?![A-Za-z0-9_]))[A-Za-z0-9._ -]{2,}[\\/])",
    )
    .expect("valid pattern")
});

pub fn supplement_rules() -> Vec<RuleInfo> {
    let rule = |id: &str, severity, title: &str, summary: &str, fix: &str| RuleInfo {
        id: id.to_string(),
        check: CheckId::Venue,
        severity,
        title: title.to_string(),
        summary: summary.to_string(),
        fix: fix.to_string(),
        corpus: None,
    };
    vec![
        rule(
            "supplement-too-large",
            Severity::Error,
            "Supplementary archive over the size limit",
            "The supplementary files add up to more than the limit given with `--supplement-max-mb`. Take the limit from the venue call.",
            "Remove checkpoints, data sets and build output, or host large files elsewhere and link them anonymously.",
        ),
        rule(
            "supplement-forbidden-entry",
            Severity::Warning,
            "Version control, cache or system file in the supplement",
            "The supplement holds a `.git` folder, a cache (`__pycache__`, `.ipynb_checkpoints`), an editor folder or a system file (`.DS_Store`, `.env`). They leak history and author names and add size.",
            "Build the archive from a clean export (`git archive`), or delete these entries before zipping.",
        ),
        rule(
            "supplement-no-readme",
            Severity::Info,
            "Supplement without a README",
            "No `README` file at the top of the supplement. Reviewers open the code with only that file as a guide.",
            "Add a short README: what is in the archive and how to run it.",
        ),
        rule(
            "supplement-anonymity",
            Severity::Error,
            "Author name, email or home path in the supplement",
            "A file name or text file holds an author name, an email address or a home-directory path (`/home/<user>/`). Reviewers see it, and a double-blind venue can desk-reject for it.",
            "Replace it with `Anonymous` or a relative path, and rebuild the archive.",
        ),
        rule(
            "supplement-unreadable",
            Severity::Error,
            "Supplement cannot be opened",
            "The supplement path is missing, is not a folder or a zip file, or the zip is damaged.",
            "Check the path and re-create the zip.",
        ),
    ]
}

fn is_local_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_domain_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
}

/// Email addresses in a line, found around each `@` in linear time (no backtracking regex).
fn emails_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    if utf16_len(text) > MAX_SCAN_LINE {
        return out;
    }
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(rel) = text[from..].find('@') {
        let at = from + rel;
        let mut start = at;
        while start > 0 && is_local_char(bytes[start - 1]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < bytes.len() && is_domain_char(bytes[end]) {
            end += 1;
        }
        let domain = text[at + 1..end].trim_end_matches('.');
        if start < at && DOMAIN.is_match(domain) {
            out.push(format!("{}@{domain}", &text[start..at]));
        }
        from = at + 1;
    }
    out
}

fn forbidden_dir(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.split('/').collect();
    parts[..parts.len() - 1]
        .iter()
        .copied()
        .find(|p| FORBIDDEN_DIRS.contains(p))
}

fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        #[allow(clippy::cast_possible_truncation)]
        Value::from(n as i64)
    } else {
        Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

fn data(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn forbidden_problems(entries: &[SupplementEntry]) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for e in entries {
        let mut file = e.path.clone();
        let what;
        if let Some(dir) = forbidden_dir(&e.path) {
            let parts: Vec<&str> = e.path.split('/').collect();
            let at = parts.iter().position(|p| *p == dir).unwrap_or(0);
            file = format!("{}/", parts[..=at].join("/"));
            if seen.contains(&file) {
                continue;
            }
            seen.push(file.clone());
            what = format!("The `{dir}` folder");
        } else if FORBIDDEN_FILE.is_match(&e.path) {
            what = format!("`{}`", e.path);
        } else {
            continue;
        }
        out.push(Problem {
            rule: "supplement-forbidden-entry".to_string(),
            check: CheckId::Venue,
            severity: Severity::Warning,
            message: format!("{what} is in the supplement"),
            location: Some(Location { file: Some(file.clone()), ..Location::default() }),
            detail: Some("Version control history, caches and system files carry author names, paths and size nobody needs.".to_string()),
            fix: Some("Build the archive from a clean export (`git archive`), or delete it before zipping.".to_string()),
            related: None,
            evidence: None,
            data: Some(data(vec![("path", Value::String(file))])),
        });
    }
    out
}

fn anonymity_problems(entries: &[SupplementEntry], authors: &[String]) -> Vec<Problem> {
    let names: Vec<String> = authors
        .iter()
        .map(|a| trim(a).to_string())
        .filter(|a| utf16_len(a) >= 3)
        .collect();
    let name_re = (!names.is_empty()).then(|| {
        let alternatives: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
        Fancy::new(&format!(
            r"(?i)(?<![\p{{L}}\p{{N}}])(?:{})(?![\p{{L}}\p{{N}}])",
            alternatives.join("|")
        ))
        .expect("valid pattern")
    });
    let find_name = |text: &str| -> Option<String> {
        let re = name_re.as_ref()?;
        re.find(text).ok().flatten().map(|m| m.as_str().to_string())
    };
    let mut out = Vec::new();
    let mut add = |path: &str, line: Option<usize>, what: &str, found: &str| {
        out.push(Problem {
            rule: "supplement-anonymity".to_string(),
            check: CheckId::Venue,
            severity: Severity::Error,
            message: format!("{what} in the supplement: {found}"),
            location: Some(Location {
                file: Some(path.to_string()),
                line: line.map(|l| u32::try_from(l).unwrap_or(u32::MAX)),
                ..Location::default()
            }),
            detail: Some("Reviewers open the supplement, so anything that names the authors breaks a double-blind review.".to_string()),
            fix: Some("Replace it with `Anonymous` or a relative path, and rebuild the archive.".to_string()),
            related: None,
            evidence: None,
            data: Some(data(vec![
                ("path", Value::String(path.to_string())),
                ("what", Value::String(what.to_string())),
            ])),
        });
    };
    for e in entries {
        if forbidden_dir(&e.path).is_some() {
            continue;
        }
        if let Some(m) = find_name(&e.path) {
            add(&e.path, None, "Author name in a file name", &m);
        }
        let Some(text) = &e.text else { continue };
        let mut lines: Vec<&str> = text.split('\n').collect();
        let last = lines.len() - 1;
        for (k, l) in lines.iter_mut().enumerate() {
            if k < last {
                *l = l.strip_suffix('\r').unwrap_or(l);
            }
        }
        let mut reported = 0;
        for (i, line) in lines.iter().enumerate() {
            if reported >= 5 {
                break;
            }
            let home = HOME_PATH
                .find(line)
                .ok()
                .flatten()
                .map(|m| m.as_str().to_string());
            let name = find_name(line);
            let email = emails_in(line)
                .into_iter()
                .find(|x| !HARMLESS_EMAIL.is_match(x));
            let hit = if let Some(n) = name {
                ("Author name", n)
            } else if let Some(m) = email {
                ("Email address", m)
            } else if let Some(h) = home {
                ("Home-directory path", h)
            } else {
                continue;
            };
            add(&e.path, Some(i + 1), hit.0, &hit.1);
            reported += 1;
        }
    }
    out
}

/// All supplement findings for a list of entries.
pub fn supplement_problems(entries: &[SupplementEntry], opts: &SupplementOptions) -> Vec<Problem> {
    let mut problems = Vec::new();
    let total: f64 = entries.iter().fold(0.0, |n, e| n + e.size);
    if let Some(max) = opts.max_bytes
        && total > max
    {
        let mb = |n: f64| to_fixed(n / 1_000_000.0, 1);
        problems.push(Problem {
            rule: "supplement-too-large".to_string(),
            check: CheckId::Venue,
            severity: Severity::Error,
            message: format!("The supplement is {} MB, over the {} MB limit", mb(total), mb(max)),
            location: None,
            detail: Some("Counted as the uncompressed size of all files.".to_string()),
            fix: Some("Remove checkpoints, data sets and build output, or host large files elsewhere and link them anonymously.".to_string()),
            related: None,
            evidence: None,
            data: Some(data(vec![("bytes", number(total)), ("limit", number(max))])),
        });
    }
    problems.extend(forbidden_problems(entries));
    if !entries.is_empty()
        && !entries
            .iter()
            .any(|e| README.is_match(&e.path) && e.path.split('/').count() <= 2)
    {
        problems.push(Problem {
            rule: "supplement-no-readme".to_string(),
            check: CheckId::Venue,
            severity: Severity::Info,
            message: "The supplement has no README at its top".to_string(),
            location: None,
            detail: None,
            fix: Some("Add a short README: what is in the archive and how to run it.".to_string()),
            related: None,
            evidence: None,
            data: None,
        });
    }
    problems.extend(anonymity_problems(
        entries,
        opts.authors.as_deref().unwrap_or(&[]),
    ));
    problems
}
