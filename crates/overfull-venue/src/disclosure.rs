//! `disclosure-missing` and `disclosure-placeholder`, ported from `disclosure.ts`: the AI-use
//! disclosure statement of a paper. The checks only locate the statement and say whether it
//! is still a placeholder; the author writes it.

use crate::context::VenueContext;
use crate::tex::{TexFile, find_commands, grep_tex, is_js_space, strip_comments};
use crate::types::Level;
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity};
use std::sync::LazyLock;

/// The whitespace set of JavaScript's `\s`.
pub(crate) const WS: &str = "[\\t\\n\\x0b\\x0c\\r \\u{a0}\\u{1680}\\u{2000}-\\u{200a}\\u{2028}\\u{2029}\\u{202f}\\u{205f}\\u{3000}\\u{feff}]";
/// JavaScript's `\b` before a word character, for ASCII words.
const B_START: &str = "(?<![A-Za-z0-9_])";
const B_END: &str = "(?![A-Za-z0-9_])";

/// A case-insensitive (ASCII only, like JavaScript without `u`) literal.
pub(crate) fn ci(word: &str) -> String {
    word.chars()
        .map(|c| {
            if c.is_ascii_alphabetic() {
                format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase())
            } else if c == ' ' {
                " ".to_string()
            } else {
                regex_escape(c)
            }
        })
        .collect()
}

fn regex_escape(c: char) -> String {
    if c.is_ascii_alphanumeric() || c == '_' {
        c.to_string()
    } else {
        format!("\\{c}")
    }
}

/// Alternatives of case-insensitive words, as one `\b(...)\b` group; `{WS}` stands for `\s`.
fn words(list: &[&str]) -> String {
    format!("{B_START}(?:{}){B_END}", list.join("|"))
}

fn build(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

static AI: LazyLock<Regex> = LazyLock::new(|| {
    build(&words(&[
        &ci("AI"),
        &format!("{}s?", ci("LLM")),
        &format!(
            "{}{{WS}}+{}{{WS}}+{}s?",
            ci("large"),
            ci("language"),
            ci("model")
        ),
        &ci("generative"),
        &format!("{}{{WS}}+{}", ci("artificial"), ci("intelligence")),
        &ci("GenAI"),
        &ci("ChatGPT"),
    ]))
});

static USE: LazyLock<Regex> = LazyLock::new(|| {
    build(&words(&[
        &ci("use"),
        &ci("usage"),
        &ci("used"),
        &ci("disclosure"),
        &ci("statement"),
        &ci("declaration"),
        &format!("{}[A-Za-z0-9_]*", ci("assist")),
        &ci("tool"),
        &ci("tools"),
    ]))
});

/// Text that marks an unfinished statement.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    // `fill (this|in)` and the bracketed prompts are written out here.
    let fill = format!("{}(?:{}|{})", ci("fill "), ci("this"), ci("in"));
    let simple = words(&[
        &ci("placeholder"),
        &ci("todo"),
        &ci("tbd"),
        &ci("tbc"),
        &ci("lorem ipsum"),
        &format!("{}x+", ci("xx")),
        &fill,
    ]);
    let bracket = format!(
        "\\[(?:{}|{}|{})[^\\]]*\\]",
        ci("describe"),
        ci("write"),
        ci("insert")
    );
    build(&format!("{simple}|{bracket}"))
});

static LABEL: LazyLock<Regex> = LazyLock::new(|| build(r"\\label{WS}*\{overfull:disclosure\}"));

static NEXT_SECTION: LazyLock<Regex> = LazyLock::new(|| {
    build(
        r"\\(?:section|subsection|subsubsection|paragraph|chapter|addsec|appendix|printbibliography|bibliography)(?![A-Za-z0-9_])|\\end\{document\}",
    )
});
static RE_LABEL: LazyLock<Regex> = LazyLock::new(|| build(r"\\label{WS}*\{[^}]*\}"));
static RE_COMMAND: LazyLock<Regex> = LazyLock::new(|| build(r"\\[a-zA-Z@]+\*?"));
static RE_SPACE: LazyLock<Regex> = LazyLock::new(|| build(r"{WS}+"));

const HEADINGS: [&str; 6] = [
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "chapter",
    "addsec",
];
/// A real statement says at least this much (UTF-16 units of plain text).
const MIN_STATEMENT_CHARS: usize = 40;

fn is_disclosure_title(title: &str) -> bool {
    AI.is_match(title).unwrap_or(false) && USE.is_match(title).unwrap_or(false)
}

pub(crate) fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

struct Found {
    file: String,
    line: usize,
    /// Plain-ish text of the section body; `None` when only the PDF was available.
    body: Option<String>,
}

/// Text from `start` to the next heading, `\end{document}` or end of file, markup removed.
fn section_body(src: &str, start: usize) -> String {
    let rest = &src[start..];
    let raw = match NEXT_SECTION.find(rest) {
        Ok(Some(m)) => &rest[..m.start()],
        _ => rest,
    };
    let s = RE_LABEL.replace_all(raw, " ");
    let s = RE_COMMAND.replace_all(&s, " ");
    let s: String = s
        .chars()
        .map(|c| if matches!(c, '{' | '}' | '~') { ' ' } else { c })
        .collect();
    let s = RE_SPACE.replace_all(&s, " ");
    s.trim_matches(is_js_space).to_string()
}

fn body_after_heading(f: &TexFile, line: usize) -> String {
    let src = strip_comments(&f.content);
    // The end of the line before the heading, as the joined length of the earlier lines.
    let mut offset = 0;
    for (i, l) in src.split('\n').take(line.saturating_sub(1)).enumerate() {
        offset += l.len() + usize::from(i > 0);
    }
    let heading_end = src[offset..].find('}').map(|i| offset + i);
    section_body(&src, heading_end.map_or(offset, |e| e + 1))
}

/// Locates the AI-use disclosure: a `\label{overfull:disclosure}` or a heading naming it.
fn find_disclosure(ctx: &VenueContext) -> Option<Found> {
    let files = ctx.tex_files.unwrap_or(&[]);
    let label = grep_tex(files, &LABEL).into_iter().next();
    let heading = find_commands(files, &HEADINGS)
        .into_iter()
        .find(|h| is_disclosure_title(&h.arg));
    let hit = heading
        .map(|h| (h.file, h.line))
        .or_else(|| label.map(|l| (l.file, l.line)));
    if let Some((file, line)) = hit {
        let body = files
            .iter()
            .find(|x| x.path == file)
            .map(|f| body_after_heading(f, line));
        return Some(Found { file, line, body });
    }
    if files.is_empty()
        && let Some(facts) = ctx.facts
        && facts.pages.iter().any(|p| {
            p.text
                .split('\n')
                .any(|l| utf16_len(l) < 80 && is_disclosure_title(l))
        })
    {
        return Some(Found {
            file: String::new(),
            line: 0,
            body: None,
        });
    }
    None
}

const AUTHOR_FIX: &str = "The author writes the statement: which AI tools were used and for what, and that the authors checked the output. Only the author can say whether none were used.";

/// First `n` UTF-16 units of `s` (a split surrogate pair is dropped).
pub(crate) fn utf16_prefix(s: &str, n: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        used += c.len_utf16();
        if used > n {
            break;
        }
        out.push(c);
    }
    out
}

/// Disclosure problems for the sources or, without sources, the PDF text.
#[must_use]
pub fn disclosure_problems(level: Option<Level>, ctx: &VenueContext) -> Vec<Problem> {
    let Some(level) = level else {
        return Vec::new();
    };
    if level == Level::Off
        || (ctx.tex_files.is_none_or(<[TexFile]>::is_empty) && ctx.facts.is_none())
    {
        return Vec::new();
    }
    let required = level == Level::Required;
    let problem = |rule: &str,
                   severity: Severity,
                   message: &str,
                   location: Option<Location>,
                   detail: Option<String>,
                   fix: &str| Problem {
        rule: rule.into(),
        check: CheckId::Venue,
        severity,
        message: message.into(),
        location,
        detail,
        fix: Some(fix.into()),
        related: None,
        evidence: None,
        data: None,
    };
    let Some(found) = find_disclosure(ctx) else {
        return vec![problem(
            "disclosure-missing",
            if required {
                Severity::Error
            } else {
                Severity::Info
            },
            if required {
                "No AI-use disclosure statement found (required by this venue)"
            } else {
                "No AI-use disclosure statement found (many venues now ask for one)"
            },
            None,
            None,
            "Add a short section such as `\\section*{Use of Generative AI}\\label{overfull:disclosure}`. The author writes the statement: which AI tools were used and for what, and that the authors checked the output. Only the author can say whether none were used.",
        )];
    };
    let Some(body) = found.body else {
        return Vec::new();
    };
    let unfinished =
        PLACEHOLDER.is_match(&body).unwrap_or(false) || utf16_len(&body) < MIN_STATEMENT_CHARS;
    if !unfinished {
        return Vec::new();
    }
    let ellipsis = if utf16_len(&body) > 120 { "…" } else { "" };
    vec![problem(
        "disclosure-placeholder",
        if required {
            Severity::Error
        } else {
            Severity::Warning
        },
        "The AI-use disclosure is still a placeholder or nearly empty",
        Some(Location {
            file: Some(found.file),
            line: Some(u32::try_from(found.line).unwrap_or(u32::MAX)),
            ..Location::default()
        }),
        Some(format!(
            "The section reads: \"{}{ellipsis}\"",
            utf16_prefix(&body, 120)
        )),
        AUTHOR_FIX,
    )]
}
