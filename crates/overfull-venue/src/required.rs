//! `required-section-missing`, `checklist-missing` and `checklist-unfinished`, ported from
//! `required-sections.ts`: sections and checklists a venue's author instructions require.
//! The checks look for the headings and the template's unanswered markers, never at answers.

use crate::context::VenueContext;
use crate::disclosure::{WS, ci};
use crate::tex::{TexFile, find_commands, grep_tex, is_js_space};
use crate::types::{ChecklistSpec, Level, RequiredSection, VenueProfile};
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity};
use std::sync::LazyLock;

const HEADINGS: [&str; 6] = [
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "chapter",
    "addsec",
];

static ANSWER_MACROS: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(r"\\answer(?:Yes|No|NA|TODO)(?![A-Za-z0-9_])").expect("regex")
});
static ANSWER_TODO: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\\answerTODO(?![A-Za-z0-9_])").expect("regex"));
static JUSTIFICATION_TODO: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\\justificationTODO(?![A-Za-z0-9_])").expect("regex"));
static INSTRUCTION_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(&ci("Delete this instruction block")).expect("regex"));
static COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(r"\\[a-zA-Z@]+\*?").expect("regex"));
static SPACES: LazyLock<Regex> =
    LazyLock::new(|| crate::fancy::new(&format!("{WS}+")).expect("regex"));
static PLAIN_BRACES: LazyLock<Regex> = LazyLock::new(|| crate::fancy::new("[{}~]").expect("regex"));

/// Heading text with markup removed.
fn plain(arg: &str) -> String {
    let a = COMMAND.replace_all(arg, " ");
    let a = PLAIN_BRACES.replace_all(&a, " ");
    let a = SPACES.replace_all(&a, " ");
    a.trim_matches(is_js_space).to_string()
}

/// `new RegExp(source, 'i')`, or `None` when it does not compile.
fn compile(source: &str) -> Option<Regex> {
    crate::fancy::new(&format!("(?i:{source})")).ok()
}

fn has_heading(files: &[TexFile], re: &Regex) -> bool {
    find_commands(files, &HEADINGS)
        .iter()
        .any(|h| re.is_match(&plain(&h.arg)).unwrap_or(false))
}

fn pdf_has_heading(ctx: &VenueContext, re: &Regex) -> bool {
    ctx.facts.is_some_and(|f| {
        f.pages.iter().any(|p| {
            p.text.split('\n').any(|l| {
                if l.encode_utf16().count() >= 80 {
                    return false;
                }
                let rest = l
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || is_js_space(c));
                re.is_match(rest.trim_matches(is_js_space)).unwrap_or(false)
            })
        })
    })
}

fn problem(rule: &str, severity: Severity, message: String, fix: String) -> Problem {
    Problem {
        rule: rule.into(),
        check: CheckId::Venue,
        severity,
        message,
        location: None,
        detail: None,
        fix: Some(fix),
        related: None,
        evidence: None,
        data: None,
    }
}

/// `required-section-missing` problems for the sections a venue requires.
#[must_use]
pub fn required_section_problems(
    sections: Option<&[RequiredSection]>,
    ctx: &VenueContext,
) -> Vec<Problem> {
    let Some(sections) = sections.filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let files = ctx.tex_files.unwrap_or(&[]);
    if files.is_empty() && ctx.facts.is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for s in sections {
        let Some(re) = compile(&s.pattern) else {
            continue;
        };
        let found = if files.is_empty() {
            pdf_has_heading(ctx, &re)
        } else {
            has_heading(files, &re)
        };
        if found {
            continue;
        }
        let recommended = s.level == Some(Level::Recommended);
        let mut p = problem(
            "required-section-missing",
            if recommended {
                Severity::Warning
            } else {
                Severity::Error
            },
            format!(
                "No \"{}\" section found{}",
                s.title,
                if recommended {
                    ""
                } else {
                    " (required by this venue)"
                }
            ),
            format!(
                "Add an unnumbered section such as `\\section*{{{}}}`. The author writes it; Overfull only checks that it exists.",
                s.title
            ),
        );
        // A note is `detail` unless it is empty (JavaScript truthiness).
        p.detail = s.note.clone().filter(|n| !n.is_empty());
        out.push(p);
    }
    out
}

/// `checklist-missing` and `checklist-unfinished` problems for a venue's paper checklist.
#[must_use]
pub fn checklist_problems(spec: Option<&ChecklistSpec>, ctx: &VenueContext) -> Vec<Problem> {
    let Some(spec) = spec else {
        return Vec::new();
    };
    let files = ctx.tex_files.unwrap_or(&[]);
    if files.is_empty() && ctx.facts.is_none() {
        return Vec::new();
    }
    let re = compile(&spec.pattern)
        .unwrap_or_else(|| crate::fancy::new(&format!("(?i:{})", "checklist")).expect("regex"));
    let present = if files.is_empty() {
        pdf_has_heading(ctx, &re)
    } else {
        has_heading(files, &re) || !grep_tex(files, &ANSWER_MACROS).is_empty()
    };
    if !present {
        let mut p = problem(
            "checklist-missing",
            Severity::Error,
            format!("No \"{}\" found (required by this venue)", spec.title),
            format!(
                "Add the venue's checklist from the official kit, under `\\section*{{{}}}`, after the references or appendix as the instructions say. Do not remove or reword its questions.",
                spec.title
            ),
        );
        p.detail = spec.note.clone().filter(|n| !n.is_empty());
        return vec![p];
    }
    if files.is_empty() {
        return Vec::new();
    }
    let markers: [(&Regex, &str); 3] = [
        (&ANSWER_TODO, "an unanswered item (`\\answerTODO`)"),
        (
            &JUSTIFICATION_TODO,
            "an unfilled justification (`\\justificationTODO`)",
        ),
        (
            &INSTRUCTION_BLOCK,
            "the template instruction block (\"Delete this instruction block\")",
        ),
    ];
    let mut out = Vec::new();
    for (marker, what) in markers {
        let Some(hit) = grep_tex(files, marker).into_iter().next() else {
            continue;
        };
        let mut p = problem(
            "checklist-unfinished",
            Severity::Error,
            format!("The {} still contains {what}", spec.title),
            "Answer every question with the provided macros and write a justification; delete the template instruction block but keep the section heading. The authors decide the answers.".into(),
        );
        p.location = Some(Location {
            file: Some(hit.file),
            line: Some(u32::try_from(hit.line).unwrap_or(u32::MAX)),
            ..Location::default()
        });
        out.push(p);
    }
    out
}

/// True when the profile requires sections or a checklist.
#[must_use]
pub fn has_required_sections(profile: &VenueProfile) -> bool {
    profile
        .required_sections
        .as_ref()
        .is_some_and(|s| !s.is_empty())
        || profile.checklist.is_some()
}
