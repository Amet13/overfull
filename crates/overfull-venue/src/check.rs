//! The venue check, ported from `check.ts`: runs the venue rules a profile enables.

use crate::acm::acm_front_matter_problems;
use crate::anonymity::anonymity_problems;
use crate::arxiv::arxiv_problems;
use crate::context::VenueContext;
use crate::disclosure::disclosure_problems;
use crate::draft::draft_leftover_problems;
use crate::hidden::hidden_text_problems;
use crate::layout::layout_problems;
use crate::leftover::{leftover_color_problems, placeholder_text_problems};
use crate::links::anonymity_link_problems;
use crate::margins::margin_problems;
use crate::pages::{page_limit_problems, page_limit_text, paper_size_problems};
use crate::required::{checklist_problems, has_required_sections, required_section_problems};
use crate::review::review_record_problems;
use crate::stale::{past_edition_limits, stale_profile_problems};
use crate::style_file::style_file_problems;
use crate::tex::loaded_files;
use crate::types::{Leftovers, Level, Paper, VenueProfile};
use overfull_model::{CheckId, CheckResult, CheckStatus, Problem, Severity, status_of};
use serde_json::{Map, Value};

/// True when the profile sets something a venue rule checks. Generic and Thesis set none,
/// so their venue check has nothing to pass.
#[must_use]
pub fn has_venue_rules(profile: &VenueProfile) -> bool {
    profile.page_limit.is_some()
        || profile.paper.is_some_and(|p| p != Paper::Any)
        || profile.anonymous == Some(true)
        || profile.disclosure.is_some_and(|d| d != Level::Off)
        || profile.arxiv == Some(true)
        || has_required_sections(profile)
        || profile.style_files.as_ref().is_some_and(|s| !s.is_empty())
        || profile.text_block.is_some()
}

/// Applies `venue.leftovers`, or `default` when the profile does not set it.
fn leftover_severity(
    profile: &VenueProfile,
    default: Leftovers,
    problems: Vec<Problem>,
) -> Vec<Problem> {
    let mode = profile.leftovers.unwrap_or(default);
    let severity = match mode {
        Leftovers::Off => return Vec::new(),
        Leftovers::Error => Severity::Error,
        Leftovers::Warn => Severity::Warning,
    };
    problems
        .into_iter()
        .map(|p| Problem { severity, ..p })
        .collect()
}

/// Runs the venue rules a profile enables; `now_ms` is the current time in milliseconds.
#[must_use]
pub fn venue_check(profile: &VenueProfile, ctx: &VenueContext, now_ms: f64) -> CheckResult {
    let skipped = |reason: String, stats: Option<Map<String, Value>>| CheckResult {
        check: CheckId::Venue,
        status: CheckStatus::Skipped,
        problems: Vec::new(),
        summary: None,
        skipped_reason: Some(reason),
        stats,
        omitted: None,
    };
    if ctx.facts.is_none() && ctx.tex_files.is_none_or(<[_]>::is_empty) && ctx.aux.is_none() {
        return skipped("No PDF or .tex sources to check".into(), None);
    }
    // Only with a main file is there a paper to load styles from.
    let loaded = ctx.tex_files.map(|files| match ctx.main {
        Some(_) => loaded_files(files),
        None => files.to_vec(),
    });
    let ctx = &VenueContext {
        tex_files: loaded.as_deref(),
        ..*ctx
    };
    let anonymous = profile.anonymous == Some(true);
    let files = ctx.tex_files.unwrap_or(&[]);
    let allow = profile.leftovers_allow.as_deref().unwrap_or(&[]);
    let pages = ctx.facts.map_or(&[][..], |f| f.pages.as_slice());
    let mut problems = Vec::new();
    problems.extend(past_edition_limits(
        profile,
        now_ms,
        page_limit_problems(profile, ctx),
    ));
    problems.extend(paper_size_problems(profile, ctx));
    if anonymous {
        problems.extend(anonymity_problems(ctx, Some(profile)));
        problems.extend(anonymity_link_problems(ctx));
    }
    problems.extend(style_file_problems(profile, files));
    problems.extend(layout_problems(profile, ctx));
    problems.extend(margin_problems(profile, ctx));
    problems.extend(disclosure_problems(profile.disclosure, ctx));
    problems.extend(required_section_problems(
        profile.required_sections.as_deref(),
        ctx,
    ));
    problems.extend(checklist_problems(profile.checklist.as_ref(), ctx));
    if profile.arxiv == Some(true) {
        problems.extend(arxiv_problems(ctx));
    }
    problems.extend(review_record_problems(profile, ctx));
    problems.extend(hidden_text_problems(profile, files));
    let mut leftovers = placeholder_text_problems(files, pages, allow);
    leftovers.extend(draft_leftover_problems(profile, ctx));
    leftovers.extend(acm_front_matter_problems(profile, ctx));
    let default = if profile.arxiv == Some(true) {
        Leftovers::Error
    } else {
        Leftovers::Warn
    };
    problems.extend(leftover_severity(profile, default, leftovers));
    // Finished papers color text on purpose, so color alone never blocks an arXiv upload.
    problems.extend(leftover_severity(
        profile,
        Leftovers::Warn,
        leftover_color_problems(files, allow),
    ));
    problems.extend(stale_profile_problems(profile, now_ms));

    let mut stats = Map::new();
    if let Some(facts) = ctx.facts {
        stats.insert("pages".into(), Value::from(facts.page_count));
    }
    if let Some(max) = profile.page_limit.as_ref().and_then(|l| l.max.as_ref()) {
        stats.insert("pageLimit".into(), Value::Number(max.clone()));
    }
    if problems.is_empty() && !has_venue_rules(profile) {
        return skipped(
            format!(
                "The {} profile sets no page limit, paper size, anonymity, disclosure or style file to check: choose a venue profile",
                profile.name
            ),
            Some(stats),
        );
    }
    let count = |s: Severity| problems.iter().filter(|p| p.severity == s).count();
    let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
    let mut parts = vec![format!("profile {}", profile.id)];
    if let Some(text) = page_limit_text(profile, ctx) {
        parts.push(text);
    } else if let Some(facts) = ctx.facts {
        parts.push(format!("{} pages", facts.page_count));
    }
    if errors > 0 {
        parts.push(format!("{errors} to fix"));
    }
    if warnings > 0 {
        parts.push(format!("{warnings} to review"));
    }
    CheckResult {
        check: CheckId::Venue,
        status: status_of(&problems),
        summary: Some(parts.join(", ")),
        skipped_reason: None,
        stats: Some(stats),
        omitted: None,
        problems,
    }
}
