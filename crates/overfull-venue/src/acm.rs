//! `acm-front-matter`: `acmart` front matter an author must fill in before camera-ready:
//! the CCS concepts, the rights, and the DOI, ISBN and conference lines left at the template's
//! sample text. Only runs for a profile that requires `acmart.cls`.

use crate::context::VenueContext;
use crate::tex::{CommandUse, find_commands};
use crate::types::VenueProfile;
use overfull_model::{CheckId, Location, Problem, Severity};

/// Text only the `acmart` sample file contains.
const SAMPLE_TEXT: [&str; 4] = [
    "XXXX",
    "Do Not Use This Code",
    "Make sure to enter the correct conference title",
    "Conference acronym 'XX",
];

fn is_sample(text: &str) -> bool {
    SAMPLE_TEXT.iter().any(|s| text.contains(s))
}

fn problem(message: String, fix: &str, at: Option<&CommandUse>) -> Problem {
    Problem {
        rule: "acm-front-matter".into(),
        check: CheckId::Venue,
        severity: Severity::Warning,
        message,
        location: at.map(|c| Location {
            file: Some(c.file.clone()),
            line: Some(u32::try_from(c.line).unwrap_or(u32::MAX)),
            ..Location::default()
        }),
        detail: None,
        fix: Some(fix.into()),
        related: None,
        evidence: None,
        data: None,
    }
}

/// `acm-front-matter` problems (warnings; `venue.leftovers` sets the severity).
#[must_use]
pub fn acm_front_matter_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    let uses_acmart = profile
        .style_files
        .as_ref()
        .is_some_and(|s| s.iter().any(|f| f.name == "acmart.cls"));
    let files = ctx.tex_files.unwrap_or(&[]);
    if !uses_acmart || files.is_empty() {
        return Vec::new();
    }
    let uses = find_commands(
        files,
        &[
            "ccsdesc",
            "setcopyright",
            "acmDOI",
            "acmISBN",
            "acmConference",
        ],
    );
    let of = |name: &'static str| uses.iter().filter(move |u| u.name == name);
    let mut out = Vec::new();
    let concepts: Vec<_> = of("ccsdesc").collect();
    if concepts.is_empty() {
        out.push(problem(
            "No CCS concepts: the paper has no `\\ccsdesc`".into(),
            "Generate the concepts at https://dl.acm.org/ccs and paste the `\\begin{CCSXML}` block and the `\\ccsdesc` lines before `\\maketitle`",
            None,
        ));
    }
    for c in concepts.iter().filter(|c| is_sample(&c.arg)) {
        out.push(problem(
            "`\\ccsdesc` still has the template's sample text".into(),
            "Replace it with the concepts from https://dl.acm.org/ccs",
            Some(c),
        ));
    }
    if of("setcopyright").next().is_none() {
        out.push(problem(
            "No rights: the paper has no `\\setcopyright`".into(),
            "Add `\\setcopyright{...}` with the rights ACM sent in your rights confirmation email",
            None,
        ));
    }
    for (name, what) in [
        ("acmDOI", "DOI"),
        ("acmISBN", "ISBN"),
        ("acmConference", "conference"),
    ] {
        for c in of(name).filter(|c| is_sample(&c.arg)) {
            out.push(problem(
                format!("`\\{name}` still has the template's sample {what}"),
                "Copy the value from your ACM rights confirmation email",
                Some(c),
            ));
        }
    }
    out
}
