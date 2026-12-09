//! Venue profiles, ported from `packages/core/src/venue`.
//!
//! This slice holds the profile types, the built-in profiles, the venue data generated from
//! `venues/*.yml` (`data/venues.json`, written by `scripts/build-venues.mjs`), profile
//! resolution and the venue guess for a project. The checks that read a profile (page limit,
//! anonymity, arXiv packaging and the rest) and the LaTeX scanning layer follow.

#![allow(clippy::missing_panics_doc, clippy::too_many_lines)]

mod profiles;
mod style;
mod tex;
mod types;

pub use profiles::{
    BUILTIN_NAMES, ProfileError, ProfileRef, Registry, builtin_profile, builtin_profiles,
    resolve_profile, venue_profile_data,
};
pub use style::{
    GuessInput, VenueGuess, builtin_profiles_for_style_file, document_class_name, guess_venue,
    profiles_for_style_file,
};
pub use tex::{
    CiteLocation, CommandUse, Match, TexFile, cite_locations, find_commands, grep_tex, read_group,
    strip_comments,
};
pub use types::{
    AnonymizedByClass, ChecklistSpec, Leftovers, Level, PageLimit, Paper, ProfileData,
    RequiredSection, ReviewRecords, StyleFile, TextBlock, VenueProfile, Year,
};
