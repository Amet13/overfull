//! `leftover-color` and `placeholder-text`, ported from `leftover-color.ts` and
//! `placeholder-text.ts`: colored or highlighted change text, and filler or markers left in
//! the sources of a paper about to be submitted. Every profile runs them, as warnings.

use crate::allow::is_allowed;
use crate::tex::{TexFile, grep_tex, grep_tex_code};
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity};
use overfull_pdf::PdfPage;
use std::sync::LazyLock;

/// The whitespace set of JavaScript's `\s`.
const WS: &str = "[\\t\\n\\x0b\\x0c\\r \\u{a0}\\u{1680}\\u{2000}-\\u{200a}\\u{2028}\\u{2029}\\u{202f}\\u{205f}\\u{3000}\\u{feff}]";

fn re(pattern: &str) -> Regex {
    crate::fancy::new(&pattern.replace("{WS}", WS)).expect("regex")
}

struct Kind {
    re: Regex,
    what: &'static str,
    fix: &'static str,
    /// Filler that can show in PDF text (commands never do).
    in_pdf: bool,
}

/// A one-line macro definition up to the marker it contains: `\newcommand{\TODO}[1]{TODO: #1}`
/// defines a helper, it does not leave a marker in the paper. A match that starts with it is dropped.
const DEFINITION: &str =
    r"(?:\\(?:(?:re|provide)?newcommand|DeclareRobustCommand|def|let)\*?[^\n]*)?";

fn is_definition(text: &str) -> bool {
    [
        "\\newcommand",
        "\\renewcommand",
        "\\providecommand",
        "\\DeclareRobustCommand",
        "\\def",
        "\\let",
    ]
    .iter()
    .any(|c| text.starts_with(c))
}

const COLORS: &str = "red|blue|green|cyan|magenta|orange|purple|violet|brown|pink|yellow";

static COLOR_KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    vec![
        Kind {
            re: re(&format!(
                r"\\(?:textcolor|color){{WS}}*(?:\[[^\]]*\])?{{WS}}*\{{(?:{COLORS})\}}"
            )),
            what: "text in a plain primary color (`\\textcolor`/`\\color`)",
            fix: "Remove the color markup, or define a named color if the color is meant to stay",
            in_pdf: false,
        },
        Kind {
            re: re(r"\\(?:hl|st|sout)(?![A-Za-z@])"),
            what: "highlighted or struck-through text (`soul`)",
            fix: "Accept the edit and remove the `\\hl`/`\\st` markup",
            in_pdf: false,
        },
        Kind {
            re: re(
                r"\\(?:added|deleted|replaced|highlight|comment)(?![A-Za-z@]){WS}*(?:\[[^\]]*\])?{WS}*\{",
            ),
            what: "tracked-change markup (`changes`)",
            fix: "Accept or reject the change and remove the markup, or load `changes` with the `final` option",
            in_pdf: false,
        },
    ]
});

static PLACEHOLDER_KINDS: LazyLock<Vec<Kind>> = LazyLock::new(|| {
    vec![
        Kind {
            re: re(
                r"(?<![A-Za-z0-9_])[Ll][Oo][Rr][Ee][Mm]{WS}+[Ii][Pp][Ss][Uu][Mm](?![A-Za-z0-9_])",
            ),
            what: "\"Lorem ipsum\" filler text",
            fix: "Replace the filler with the real text or remove it",
            in_pdf: true,
        },
        Kind {
            re: re(r"\\lipsum(?![A-Za-z@])"),
            what: "a `\\lipsum` filler command",
            fix: "Replace `\\lipsum` with the real text or remove it",
            in_pdf: false,
        },
        Kind {
            // A definition (`\newcommand{\todo}[1]{}` silences the note) is not a note: the
            // match then starts at the defining command and is dropped below.
            re: re(
                r"(?:\\(?:(?:re|provide)?newcommand|DeclareRobustCommand|def|let)\*?{WS}*\{?)?\\(?:todo|missingfigure)(?![A-Za-z@])",
            ),
            what: "a `todonotes` note",
            fix: "Resolve the note and delete it, or load `todonotes` with the `disable` option",
            in_pdf: false,
        },
        Kind {
            re: re(&format!(
                r"{DEFINITION}(?:(?<![A-Za-z\\@])(?:TODO|FIXME|XXX)(?![A-Za-z@])|\\(?:TODO|FIXME|XXX)(?![A-Za-z@]))"
            )),
            what: "a TODO/FIXME/XXX marker",
            fix: "Do what the marker says and delete it",
            in_pdf: true,
        },
    ]
});

fn problem(rule: &str, message: String, location: Location, fix: &str) -> Problem {
    Problem {
        rule: rule.into(),
        check: CheckId::Venue,
        severity: Severity::Warning,
        message,
        location: Some(location),
        detail: None,
        fix: Some(fix.into()),
        related: None,
        evidence: None,
        data: None,
    }
}

fn line(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `leftover-color` problems for the sources.
#[must_use]
pub fn leftover_color_problems(files: &[TexFile], allow: &[String]) -> Vec<Problem> {
    let mut out = Vec::new();
    for kind in COLOR_KINDS.iter() {
        for hit in grep_tex_code(files, &kind.re) {
            if is_allowed(&hit.text, allow) {
                continue;
            }
            out.push(problem(
                "leftover-color",
                format!("{} left in the sources", kind.what),
                Location {
                    file: Some(hit.file),
                    line: Some(line(hit.line)),
                    ..Location::default()
                },
                kind.fix,
            ));
        }
    }
    out
}

/// `placeholder-text` problems for the sources, and for the PDF text of pages that show
/// filler no scanned source line explains.
#[must_use]
pub fn placeholder_text_problems(
    files: &[TexFile],
    pages: &[PdfPage],
    allow: &[String],
) -> Vec<Problem> {
    let mut out = Vec::new();
    for kind in PLACEHOLDER_KINDS.iter() {
        let all = grep_tex(files, &kind.re);
        if all.is_empty() && kind.in_pdf {
            for page in pages {
                let Ok(Some(m)) = kind.re.find(&page.text) else {
                    continue;
                };
                if is_allowed(m.as_str(), allow) {
                    continue;
                }
                out.push(problem(
                    "placeholder-text",
                    format!("{} shows on page {} of the PDF", kind.what, page.number),
                    Location {
                        page: Some(page.number),
                        ..Location::default()
                    },
                    kind.fix,
                ));
            }
        }
        for hit in grep_tex_code(files, &kind.re) {
            let defines_the_note = !hit.text.starts_with("\\todo")
                && !hit.text.starts_with("\\missingfigure")
                && kind.what.contains("todonotes");
            let defines_the_marker = kind.what.contains("TODO/FIXME") && is_definition(&hit.text);
            if defines_the_note || defines_the_marker || is_allowed(&hit.text, allow) {
                continue;
            }
            out.push(problem(
                "placeholder-text",
                format!("{} in the sources", kind.what),
                Location {
                    file: Some(hit.file),
                    line: Some(line(hit.line)),
                    ..Location::default()
                },
                kind.fix,
            ));
        }
    }
    out
}
