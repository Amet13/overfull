//! `overfull pack`: which files of a LaTeX project belong in an arXiv or camera-ready
//! source upload (`packages/core/src/pack/index.ts`).

use fancy_regex::Regex as Fancy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::js::{WS, cmp, is_space, ser_num, to_fixed, trim};

/// Files LaTeX and its helpers write during a build; never part of an upload (the .bbl is
/// added on purpose).
static GENERATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u)\.(aux|bbl|bcf|blg|fdb_latexmk|fls|lof|lot|lol|log|out|toc|nav|snm|vrb|xmpi|run\.xml|synctex\.gz|xdv|glo|gls|glg|idx|ind|ilg|ist)$|-luamml-mathml\.html$",
    )
    .expect("valid pattern")
});
static VCS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^|/)(\.git|\.hg|\.svn|\.overfull|node_modules|__MACOSX)(/|$)|(^|/)\.DS_Store$")
        .expect("valid pattern")
});
static BIB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i-u)\.bib$").expect("valid pattern"));
static TEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i-u)\.tex$").expect("valid pattern"));
static ABSOLUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/|^[A-Za-z]:/").expect("valid pattern"));
static END_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^[{WS}]*\\end\{{comment\}}")).expect("valid pattern"));
static BEGIN_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^[{WS}]*\\begin\{{comment\}}")).expect("valid pattern"));
static VERBATIM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\begin\{(verbatim\*?|lstlisting|minted|Verbatim)\}").expect("valid pattern")
});
static PDFOUTPUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^[^%]*\\pdfoutput[{WS}]*=[{WS}]*1")).expect("valid pattern")
});

/// arXiv's single-file limit is 50 MB; the whole upload is limited to 50 MB compressed.
pub const DEFAULT_MAX_FILE_BYTES: f64 = 10.0 * 1024.0 * 1024.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlsInputs {
    /// Project-relative files the TeX run read, in first-read order, without duplicates.
    pub files: Vec<String>,
    /// Absolute or `..` paths that point outside the project (other than the TeX distribution).
    pub outside: Vec<String>,
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The text after `prefix` on each line that starts with it and has something after it
/// (`/^PREFIX (.+)$/gm`, where `.` stops at a line terminator).
fn tagged_lines<'a>(text: &'a str, prefix: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(is_line_end)
        .filter_map(move |l| l.strip_prefix(prefix).filter(|r| !r.is_empty()))
}

/// The project files a LaTeX run read, from its `.fls` recorder file. Paths inside the
/// working directory become relative; the TeX distribution (absolute paths elsewhere) is
/// ignored; build products (aux, log, pdf …) are dropped.
pub fn parse_fls(text: &str) -> FlsInputs {
    let pwd = tagged_lines(text, "PWD ")
        .next()
        .map(|p| trim(p).replace('\\', "/"))
        .filter(|p| !p.is_empty());
    let mut seen: HashSet<String> = HashSet::new();
    let mut files = Vec::new();
    let mut outside: Vec<String> = Vec::new();
    for line in tagged_lines(text, "INPUT ") {
        let mut p = trim(line).replace('\\', "/");
        if ABSOLUTE.is_match(&p) {
            let Some(pwd) = pwd.as_ref() else { continue };
            let Some(rest) = p.strip_prefix(&format!("{pwd}/")) else {
                continue; // the TeX distribution
            };
            p = rest.to_string();
        }
        while let Some(rest) = p.strip_prefix("./") {
            p = rest.to_string();
        }
        if p.is_empty() || GENERATED.is_match(&p) {
            continue;
        }
        if p.starts_with("../") {
            if !outside.contains(&p) {
                outside.push(p);
            }
            continue;
        }
        if !seen.insert(p.clone()) {
            continue;
        }
        files.push(p);
    }
    FlsInputs { files, outside }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PackCandidate {
    /// Project-relative path with `/` separators.
    pub path: String,
    pub size: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackOptions {
    /// Main .tex file, relative to the project.
    pub main: String,
    /// Files the build read (see [`parse_fls`]).
    pub read: Vec<String>,
    /// Files that exist in the project.
    pub files: Vec<PackCandidate>,
    /// Name of the generated .bbl to add, when the build produced one.
    #[serde(default)]
    pub bbl: Option<String>,
    /// Largest single file to upload (default 10 MB).
    #[serde(default)]
    pub max_file_bytes: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExcludeReason {
    VersionControl,
    BuildProduct,
    NotRead,
    TooLarge,
    BibliographyInBbl,
    OutsideProject,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PackInclude {
    pub path: String,
    #[serde(serialize_with = "ser_num")]
    pub size: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackExclude {
    pub path: String,
    pub reason: ExcludeReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PackPlan {
    /// Files for the archive, in sorted order; `bbl` appears under its arXiv name
    /// (`<main>.bbl`).
    pub include: Vec<PackInclude>,
    pub exclude: Vec<PackExclude>,
}

/// Decide what goes into the archive and why every other file stays out.
pub fn plan_pack(o: &PackOptions) -> PackPlan {
    let limit = o.max_file_bytes.unwrap_or(DEFAULT_MAX_FILE_BYTES);
    let bbl = o.bbl.as_deref().filter(|b| !b.is_empty());
    let mut read: Vec<&str> = Vec::new();
    for p in o.read.iter().map(String::as_str).chain([o.main.as_str()]) {
        if !read.contains(&p) {
            read.push(p);
        }
    }
    let read_set: HashSet<&str> = read.iter().copied().collect();
    let exist: HashMap<&str, f64> = o.files.iter().map(|f| (f.path.as_str(), f.size)).collect();
    let mut include: Vec<PackInclude> = Vec::new();
    let mut exclude: Vec<PackExclude> = Vec::new();
    let mut sorted: Vec<&PackCandidate> = o.files.iter().collect();
    sorted.sort_by(|a, b| cmp(&a.path, &b.path));
    for f in sorted {
        let path = f.path.clone();
        let mut skip = |reason, detail| {
            exclude.push(PackExclude {
                path: path.clone(),
                reason,
                detail,
            });
        };
        if VCS.is_match(&f.path) {
            skip(ExcludeReason::VersionControl, None);
        } else if GENERATED.is_match(&f.path) {
            skip(ExcludeReason::BuildProduct, None);
        } else if !read_set.contains(f.path.as_str()) {
            skip(ExcludeReason::NotRead, None);
        } else if bbl.is_some() && BIB.is_match(&f.path) {
            skip(ExcludeReason::BibliographyInBbl, None);
        } else if f.size > limit {
            skip(
                ExcludeReason::TooLarge,
                Some(format!(
                    "{} MB over the {} MB limit",
                    to_fixed(f.size / 1_048_576.0, 1),
                    to_fixed(limit / 1_048_576.0, 0)
                )),
            );
        } else {
            include.push(PackInclude {
                path: f.path.clone(),
                size: f.size,
                from: None,
            });
        }
    }
    let mut missing: Vec<&str> = read.clone();
    missing.sort_by(|a, b| cmp(a, b));
    for p in missing {
        if !exist.contains_key(p) && !GENERATED.is_match(p) {
            exclude.push(PackExclude {
                path: p.to_string(),
                reason: ExcludeReason::Missing,
                detail: None,
            });
        }
    }
    if let Some(bbl) = bbl {
        let size = exist.get(bbl).copied().unwrap_or(0.0);
        let stem = match TEX.find(&o.main) {
            Some(m) => &o.main[..m.start()],
            None => o.main.as_str(),
        };
        include.push(PackInclude {
            path: format!("{stem}.bbl"),
            size,
            from: Some(bbl.to_string()),
        });
        include.sort_by(|a, b| cmp(&a.path, &b.path));
    }
    PackPlan { include, exclude }
}

/// Size problems of a plan: a file the build read that is left out for its size (the archive
/// will not compile without it), and an upload over `max_total_bytes` (arXiv takes 50 MB).
pub fn size_warnings(plan: &PackPlan, max_total_bytes: f64) -> Vec<PackWarning> {
    let mb = |bytes: f64| to_fixed(bytes / 1_048_576.0, 1);
    let mut out: Vec<PackWarning> = plan
        .exclude
        .iter()
        .filter(|e| e.reason == ExcludeReason::TooLarge)
        .map(|e| PackWarning {
            rule: PackWarningRule::FileTooLarge,
            path: e.path.clone(),
            message: format!(
                "The build reads {}, which is left out ({}), so the archive will not compile. Make it smaller (lower the image resolution) or raise --max-file-mb.",
                e.path,
                e.detail.as_deref().unwrap_or("too large")
            ),
        })
        .collect();
    let total: f64 = plan.include.iter().map(|f| f.size).sum();
    if total > max_total_bytes {
        let largest = plan.include.iter().max_by(|a, b| a.size.total_cmp(&b.size));
        out.push(PackWarning {
            rule: PackWarningRule::UploadTooLarge,
            path: largest.map(|f| f.path.clone()).unwrap_or_default(),
            message: format!(
                "The sources are {} MB before compression, over the {} MB limit; the largest is {}.",
                mb(total),
                mb(max_total_bytes),
                largest.map_or_else(String::new, |f| format!("{} ({} MB)", f.path, mb(f.size)))
            ),
        });
    }
    out
}

/// Remove LaTeX comments, which are public in arXiv source. Whole-line comments are
/// dropped; trailing comments become a bare `%` so a line break is still ignored where it
/// was. Escaped `\%`, verbatim-like environments and the `\begin{comment}` environment are
/// left as they are except that `comment` blocks are removed.
pub fn strip_comments(src: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut verb: Option<String> = None;
    let mut block = false;
    for line in src.split('\n') {
        if block {
            if END_COMMENT.is_match(line) {
                block = false;
            }
            continue;
        }
        if let Some(name) = &verb {
            out.push(line.to_string());
            if line.contains(&format!("\\end{{{name}}}")) {
                verb = None;
            }
            continue;
        }
        if BEGIN_COMMENT.is_match(line) {
            block = true;
            continue;
        }
        if line.starts_with("%&") {
            out.push(line.to_string()); // a format line: `%&latex`
            continue;
        }
        if let Some(c) = VERBATIM.captures(line) {
            let name = c[1].to_string();
            if !line.contains(&format!("\\end{{{name}}}")) {
                verb = Some(name);
            }
            out.push(line.to_string());
            continue;
        }
        match cut_at(line) {
            None => out.push(line.to_string()),
            Some(cut) => {
                if trim(&line[..cut]).is_empty() {
                    continue;
                }
                out.push(format!("{}%", line[..cut].trim_end_matches(is_space)));
            }
        }
    }
    out.join("\n")
}

/// Byte offset of the first unescaped `%`.
fn cut_at(line: &str) -> Option<usize> {
    let mut chars = line.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == '%' {
            return Some(i);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackWarningRule {
    PdfoutputPlacement,
    CaseMismatch,
    CaseCollision,
    CommentAuthorName,
    UnusedFile,
    MissingBbl,
    AbsolutePath,
    FlattenMissing,
    FileTooLarge,
    UploadTooLarge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackWarning {
    pub rule: PackWarningRule,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SourceFile {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackWarningInput {
    pub main: String,
    /// Text of the main .tex file.
    pub main_text: String,
    /// Files the build read (see [`parse_fls`]).
    pub read: Vec<String>,
    /// Files that exist in the project.
    pub files: Vec<PackCandidate>,
    /// Person names to look for in comments (from `\author` and git `user.name`).
    #[serde(default)]
    pub names: Option<Vec<String>>,
    /// Text of the source files that go into the archive, comments still in them.
    #[serde(default)]
    pub sources: Option<Vec<SourceFile>>,
}

const MAX_COMMENT_WARNINGS: usize = 10;

/// Comment text of a LaTeX file: after an unescaped `%`, and inside `\begin{comment}`
/// blocks.
fn comment_lines(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut block = false;
    let mut verb: Option<String> = None;
    for (i, line) in src.split('\n').enumerate() {
        if block {
            if END_COMMENT.is_match(line) {
                block = false;
            } else {
                out.push((i + 1, line.to_string()));
            }
            continue;
        }
        if let Some(name) = &verb {
            if line.contains(&format!("\\end{{{name}}}")) {
                verb = None;
            }
            continue;
        }
        if BEGIN_COMMENT.is_match(line) {
            block = true;
            continue;
        }
        if let Some(c) = VERBATIM.captures(line) {
            let name = c[1].to_string();
            if !line.contains(&format!("\\end{{{name}}}")) {
                verb = Some(name);
            }
        }
        if let Some(cut) = cut_at(line) {
            out.push((i + 1, line[cut + 1..].to_string()));
        }
    }
    out
}

/// `comment-author-name`: an author's name in a comment of a file that goes into the
/// archive. arXiv and supplementary archives publish comments as written, and a
/// double-blind reviewer who opens the archive reads them. Each file is reported once per
/// name; one-word names are ignored.
fn comment_name_warnings(names: &[String], sources: &[SourceFile]) -> Vec<PackWarning> {
    let mut needles: Vec<(String, Fancy)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for n in names {
        let name = trim(n)
            .split(is_space)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !name.contains(' ') || !seen.insert(name.clone()) {
            continue;
        }
        let words: Vec<String> = name.split(' ').map(regex::escape).collect();
        let pattern = format!(
            r"(?i)(?<![\p{{L}}\p{{N}}]){}(?![\p{{L}}\p{{N}}])",
            words.join(&format!("[{WS}]+"))
        );
        needles.push((name, Fancy::new(&pattern).expect("valid pattern")));
    }
    let mut out = Vec::new();
    let mut ordered: Vec<&SourceFile> = sources.iter().collect();
    ordered.sort_by(|a, b| cmp(&a.path, &b.path));
    for f in ordered {
        let comments = comment_lines(&f.content);
        for (name, re) in &needles {
            let hit = comments
                .iter()
                .find(|(_, text)| re.is_match(text).unwrap_or(false));
            let Some((line, _)) = hit else { continue };
            out.push(PackWarning {
                rule: PackWarningRule::CommentAuthorName,
                path: f.path.clone(),
                message: format!(
                    "{}:{line} names \"{name}\" in a comment; the archive publishes comments. Remove it or pack with --strip-comments.",
                    f.path
                ),
            });
            if out.len() >= MAX_COMMENT_WARNINGS {
                return out;
            }
        }
    }
    out
}

/// Upload problems a plan can show before arXiv does: `\pdfoutput=1` outside the first
/// five lines of the main file (arXiv ignores it there), a file the build read under a
/// different letter case than the one on disk (works on macOS and Windows, fails on
/// arXiv's Linux), and two files whose names differ only in case (one overwrites the other
/// when unpacked on a case-insensitive disk).
pub fn pack_warnings(o: &PackWarningInput) -> Vec<PackWarning> {
    let mut out = Vec::new();
    if let Some(at) = o.main_text.split('\n').position(|l| PDFOUTPUT.is_match(l))
        && at >= 5
    {
        out.push(PackWarning {
            rule: PackWarningRule::PdfoutputPlacement,
            path: o.main.clone(),
            message: format!(
                "\\pdfoutput=1 is on line {}; arXiv only honours it in the first 5 lines. Move it above \\documentclass.",
                at + 1
            ),
        });
    }
    let exact: HashSet<&str> = o.files.iter().map(|f| f.path.as_str()).collect();
    let mut order: Vec<String> = Vec::new();
    let mut by_lower: HashMap<String, Vec<&str>> = HashMap::new();
    for f in &o.files {
        let k = f.path.to_lowercase();
        if !by_lower.contains_key(&k) {
            order.push(k.clone());
        }
        by_lower.entry(k).or_default().push(&f.path);
    }
    let mut reads: Vec<&str> = Vec::new();
    for p in &o.read {
        if !reads.contains(&p.as_str()) {
            reads.push(p);
        }
    }
    reads.sort_by(|a, b| cmp(a, b));
    for p in reads {
        if exact.contains(p) || GENERATED.is_match(p) {
            continue;
        }
        if let Some(hit) = by_lower.get(&p.to_lowercase()).and_then(|v| v.first()) {
            out.push(PackWarning {
                rule: PackWarningRule::CaseMismatch,
                path: p.to_string(),
                message: format!(
                    "The build read {p} but the file is {hit}. Linux (arXiv) is case-sensitive: fix the spelling in the source."
                ),
            });
        }
    }
    let mut groups: Vec<Vec<&str>> = order
        .iter()
        .map(|k| by_lower[k].clone())
        .filter(|n| n.len() > 1)
        .collect();
    groups.sort_by(|a, b| cmp(&a.join(","), &b.join(",")));
    for mut names in groups {
        names.sort_by(|a, b| cmp(a, b));
        out.push(PackWarning {
            rule: PackWarningRule::CaseCollision,
            path: names[0].to_string(),
            message: format!(
                "{} differ only in letter case; they collide on case-insensitive disks.",
                names.join(" and ")
            ),
        });
    }
    if let (Some(names), Some(sources)) = (&o.names, &o.sources)
        && !names.is_empty()
        && !sources.is_empty()
    {
        out.extend(comment_name_warnings(names, sources));
    }
    out
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn a_left_out_figure_and_a_large_upload_are_warned_about() {
        let file = |path: &str, size: f64| PackCandidate {
            path: path.into(),
            size,
        };
        let plan = plan_pack(&PackOptions {
            main: "main.tex".into(),
            read: vec!["a.png".into(), "b.png".into()],
            files: vec![
                file("main.tex", 100.0),
                file("a.png", 3_000_000.0),
                file("b.png", 20_000_000.0),
            ],
            bbl: None,
            max_file_bytes: None,
        });
        let rules: Vec<_> = size_warnings(&plan, 1_000_000.0)
            .into_iter()
            .map(|w| (w.rule, w.path))
            .collect();
        assert_eq!(
            rules,
            [
                (PackWarningRule::FileTooLarge, "b.png".to_string()),
                (PackWarningRule::UploadTooLarge, "a.png".to_string()),
            ]
        );
        assert_eq!(size_warnings(&plan, 50_000_000.0).len(), 1);
    }
}
