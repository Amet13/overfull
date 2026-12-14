//! Venue profile types, ported from `packages/core/src/venue/types.ts`.
//!
//! `ProfileData` is a profile as written in `venues/<id>.yml` (every field optional, plus
//! `extends`); `VenueProfile` is a resolved one with `id`, `name` and `description` set.
//! Both serialize with the TypeScript field names and leave out unset fields, so the JSON is
//! the JSON the TypeScript prints.

use serde::{Deserialize, Serialize};
use serde_json::Number;

/// How strongly a venue wants a feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Required,
    Recommended,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    A4,
    Letter,
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewRecords {
    Check,
    Ignore,
}

/// Severity of the leftover checks (`warn`, `error` or `off`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Leftovers {
    Warn,
    Error,
    Off,
}

/// A venue year, or `rolling`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Year {
    Number(Number),
    Rolling(String),
}

impl Year {
    /// The year as JavaScript's template literal prints it.
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            Year::Rolling(text) => text.clone(),
            Year::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
                (Some(i), _, _) => i.to_string(),
                (_, Some(u), _) => u.to_string(),
                (_, _, Some(f)) if f.fract() == 0.0 && f.abs() < 1e21 => format!("{f:.0}"),
                (_, _, Some(f)) if f.abs() >= 1e21 || (f != 0.0 && f.abs() < 1e-6) => {
                    // JavaScript switches to exponent form: 1e+21, 1.5e-7.
                    let text = format!("{f:e}");
                    match text.split_once('e') {
                        Some((m, e)) if e.starts_with('-') => format!("{m}e{e}"),
                        Some((m, e)) => format!("{m}e+{e}"),
                        None => text,
                    }
                }
                (_, _, Some(f)) => f.to_string(),
                _ => n.to_string(),
            },
        }
    }
}

/// Thresholds and severity of `low-resolution-image` and `figure-text-too-small`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FigureSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_dpi: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_text_pt: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Leftovers>,
}

/// Page limit. `end_label` counts pages up to the page of `\label{end_label}`; `counts` and
/// `excludes` describe in words what the venue counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLimit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excludes: Option<Vec<String>>,
}

/// A section the venue's author instructions require.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RequiredSection {
    pub title: String,
    /// Case-insensitive regular expression tested against the heading text.
    #[serde(rename = "match")]
    pub pattern: String,
    /// `required` (the default, an error) or `recommended` (a warning).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A paper checklist the venue requires.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecklistSpec {
    pub title: String,
    #[serde(rename = "match")]
    pub pattern: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A style or class file the venue requires, with the SHA-256 of the official copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleFile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// The venue's text block in mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextBlock {
    pub width_mm: Number,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_mm: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_mm: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_mm: Option<Number>,
}

/// When a venue class or package prints "Anonymous" instead of the authors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnonymizedByClass {
    pub package: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_options: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unless_options: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unless_commands: Option<Vec<String>>,
}

/// Fields shared by `ProfileData` and `VenueProfile`, declared once per struct below. The
/// two structs differ only in `id`, `name`, `description` and `extends`.
macro_rules! define_profile {
    ($(#[$meta:meta])* $name:ident { $($head:tt)* }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $name {
            $($head)*
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub page_limit: Option<PageLimit>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub paper: Option<Paper>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub anonymous: Option<bool>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub disclosure: Option<Level>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub accessibility: Option<Level>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub arxiv: Option<bool>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub required_sections: Option<Vec<RequiredSection>>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub checklist: Option<ChecklistSpec>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub review_records: Option<ReviewRecords>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub leftovers_allow: Option<Vec<String>>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub leftovers: Option<Leftovers>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub figures: Option<FigureSettings>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub checks: Option<Vec<String>>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub year: Option<Year>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub source: Option<Vec<String>>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub checked_on: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub deadline: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub style_files: Option<Vec<StyleFile>>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub text_block: Option<TextBlock>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub anonymized_by_class: Option<AnonymizedByClass>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub notes: Option<String>,
        }
    };
}

define_profile! {
    /// A profile as written in `venues/<id>.yml`, or an inline profile of `overfull.yml`.
    /// `extends` names a built-in or venue profile (default `generic`).
    ProfileData {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub extends: Option<String>,
    }
}

define_profile! {
    /// A resolved venue profile.
    VenueProfile {
        pub id: String,
        pub name: String,
        pub description: String,
    }
}
