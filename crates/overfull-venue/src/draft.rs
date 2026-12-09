//! `draft-leftovers`, ported from `draft-leftovers.ts`: draft-mode markup left in the sources
//! of a paper about to be submitted: a draft watermark and, for arXiv, `lineno` line numbers.

use crate::allow::is_allowed;
use crate::context::VenueContext;
use crate::tex::{Match, find_commands, grep_tex, is_js_space};
use crate::types::VenueProfile;
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity};
use std::sync::LazyLock;

const WATERMARK_PACKAGES: [&str; 3] = ["draftwatermark", "watermark", "wallpaper"];

static WATERMARK_COMMANDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\\(?:SetWatermark(?:Text|Scale|Color|AngleOffset)|DraftwatermarkText)(?![A-Za-z@])",
    )
    .expect("regex")
});
static LINENO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:linenumbers|modulolinenumbers|pagewiselinenumbers)(?![A-Za-z@])")
        .expect("regex")
});

struct Hit {
    file: String,
    line: usize,
}

fn uses_package(ctx: &VenueContext, names: &[&str]) -> Vec<Hit> {
    let files = ctx.tex_files.unwrap_or(&[]);
    find_commands(files, &["usepackage", "RequirePackage"])
        .into_iter()
        .filter(|u| {
            u.arg
                .split(',')
                .map(|n| n.trim_matches(is_js_space))
                .any(|n| names.contains(&n))
        })
        .map(|u| Hit {
            file: u.file,
            line: u.line,
        })
        .collect()
}

fn drop_allowed(hits: Vec<Match>, allow: &[String]) -> Vec<Hit> {
    hits.into_iter()
        .filter(|h| !is_allowed(&h.text, allow))
        .map(|h| Hit {
            file: h.file,
            line: h.line,
        })
        .collect()
}

fn warn(hit: Hit, message: &str, fix: &str) -> Problem {
    Problem {
        rule: "draft-leftovers".into(),
        check: CheckId::Venue,
        severity: Severity::Warning,
        message: message.into(),
        location: Some(Location {
            file: Some(hit.file),
            line: Some(u32::try_from(hit.line).unwrap_or(u32::MAX)),
            ..Location::default()
        }),
        detail: None,
        fix: Some(fix.into()),
        related: None,
        evidence: None,
        data: None,
    }
}

/// `draft-leftovers` problems for the sources.
#[must_use]
pub fn draft_leftover_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    let files = ctx.tex_files.unwrap_or(&[]);
    let allow: &[String] = profile.leftovers_allow.as_deref().unwrap_or(&[]);
    let mark_watermark = |hit: Hit| {
        warn(
            hit,
            "a draft watermark is set up in the sources",
            "Remove the watermark package and its `\\SetWatermark…` settings before submitting",
        )
    };
    let mut out = Vec::new();
    for hit in uses_package(ctx, &WATERMARK_PACKAGES) {
        out.push(mark_watermark(hit));
    }
    for hit in drop_allowed(grep_tex(files, &WATERMARK_COMMANDS), allow) {
        out.push(mark_watermark(hit));
    }
    if profile.arxiv == Some(true) {
        let mut lineno = uses_package(ctx, &["lineno"]);
        lineno.extend(drop_allowed(grep_tex(files, &LINENO), allow));
        for hit in lineno {
            out.push(warn(
                hit,
                "line numbers (`lineno`) are switched on in a version for arXiv",
                "Remove `\\usepackage{lineno}` and `\\linenumbers`, or load `lineno` only in review builds",
            ));
        }
    }
    out
}
