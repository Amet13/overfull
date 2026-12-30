//! Venue profiles, ported from `packages/core/src/venue`.
//!
//! This slice holds the profile types, the built-in profiles, the venue data generated from
//! `venues/*.yml` (`data/venues.json`, written by `scripts/build-venues.mjs`), profile
//! resolution and the venue guess for a project. The checks that read a profile (page limit,
//! anonymity, arXiv packaging and the rest) and the LaTeX scanning layer follow.

#![allow(
    clippy::missing_panics_doc,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::cast_precision_loss,
    clippy::unnecessary_wraps,
    clippy::format_push_string
)]

mod acm;
mod allow;
mod anonymity;
mod arxiv;
mod aux_labels;
mod check;
mod context;
mod disclosure;
mod draft;
mod fancy;
mod figure_alt;
mod hidden;
mod identity;
mod image_metadata;
mod jsnum;
mod layout;
mod leftover;
mod links;
mod main_end;
mod margins;
mod pages;
mod profiles;
mod required;
mod review;
mod stale;
mod style;
mod style_file;
mod tex;
mod types;

pub use acm::acm_front_matter_problems;
pub use allow::is_allowed;
pub use anonymity::{
    ClassAnonymity, anonymity_problems, author_names, class_anonymity, simple_macros,
};
pub use arxiv::{
    ARXIV_CHECKED_ON, ARXIV_DEFAULT_YEAR, ARXIV_SOURCE, ARXIV_VERSIONS, ArxivTexLive, Engine,
    arxiv_problems, bbl_format_version, detect_engine,
};
pub use aux_labels::{AuxLabel, parse_aux_labels};
pub use check::{has_venue_rules, venue_check};
pub use context::{Bbl, ImageFile, ReviewRound, VenueContext};
pub use disclosure::disclosure_problems;
pub use draft::draft_leftover_problems;
pub use figure_alt::figure_alt_source_problems;
pub use hidden::hidden_text_problems;
pub use identity::{
    figure_filename_problems, git_identity_problems, pdf_path_problems, pdfauthor_source_problems,
};
pub use image_metadata::image_metadata_problems;
pub use layout::layout_problems;
pub use leftover::{leftover_color_problems, placeholder_text_problems};
pub use links::{USER_HOSTS, anonymity_link_problems};
pub use main_end::{MainTextEnd, infer_main_text_end};
pub use margins::{TOLERANCE_MM as MARGIN_TOLERANCE_MM, margin_problems};
pub use pages::{page_limit_problems, page_limit_text, paper_size_problems};
pub use profiles::{
    BUILTIN_NAMES, ProfileError, ProfileRef, Registry, builtin_profile, builtin_profiles,
    resolve_profile, venue_profile_data,
};
pub use required::{checklist_problems, has_required_sections, required_section_problems};
pub use review::{
    MAX_ROUND_BYTES, is_review_round_file, review_record_paths, review_record_problems,
    round_names_reviewers,
};
pub use stale::{
    DEADLINE_GRACE_DAYS, STALE_AFTER_MONTHS, days_past_edition, past_edition_limits,
    stale_profile_problems,
};
pub use style::{
    GuessInput, VenueGuess, builtin_profiles_for_style_file, document_class_name, guess_venue,
    profiles_for_style_file,
};
pub use style_file::style_file_problems;
pub use tex::{
    CiteLocation, CommandUse, Match, TexFile, cite_locations, find_commands, grep_tex, read_group,
    strip_comments,
};
pub use types::{
    AnonymizedByClass, ChecklistSpec, FigureSettings, Leftovers, Level, PageLimit, Paper,
    ProfileData, RequiredSection, ReviewRecords, StyleFile, TextBlock, VenueProfile, Year,
};
