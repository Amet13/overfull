//! Built-in profiles and profile resolution, ported from `packages/core/src/venue/profiles.ts`.

use crate::types::{ProfileData, VenueProfile};
use serde_json::Value;
use std::fmt;
use std::sync::OnceLock;

/// The venue profile data generated from `venues/*.yml` by `scripts/build-venues.mjs`.
const VENUES_JSON: &str = include_str!("../data/venues.json");

const ALL_CHECKS: [&str; 5] = ["build", "output", "references", "accessibility", "venue"];

/// Names of the built-in profiles, in the order the TypeScript lists them.
pub const BUILTIN_NAMES: [&str; 5] = ["generic", "thesis", "paper", "arxiv", "double-blind"];

/// An ordered set of venue profiles by name (insertion order is the listing order).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registry(pub Vec<(String, ProfileData)>);

impl Registry {
    /// Parses `{ "<id>": { …profile… }, … }`, keeping the order of the keys.
    ///
    /// # Errors
    /// When the text is not such an object.
    pub fn from_json(text: &str) -> Result<Registry, serde_json::Error> {
        let map: serde_json::Map<String, Value> = serde_json::from_str(text)?;
        let mut entries = Vec::with_capacity(map.len());
        for (key, value) in map {
            entries.push((key, serde_json::from_value(value)?));
        }
        Ok(Registry(entries))
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&ProfileData> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, data)| data)
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(key, _)| key.as_str())
    }

    pub fn values(&self) -> impl Iterator<Item = &ProfileData> {
        self.0.iter().map(|(_, data)| data)
    }
}

/// The venue profiles compiled into the binary (`venueProfileData`).
///
/// # Panics
/// Never for the committed data; `scripts/build-venues.mjs --check` keeps it valid.
#[must_use]
pub fn venue_profile_data() -> &'static Registry {
    static DATA: OnceLock<Registry> = OnceLock::new();
    DATA.get_or_init(|| Registry::from_json(VENUES_JSON).expect("data/venues.json is valid"))
}

fn builtin(name: &str) -> Option<VenueProfile> {
    use crate::Level::{Off, Recommended, Required};
    // (name, description, disclosure, accessibility)
    let (display, description, disclosure, accessibility) = match name {
        "generic" => (
            "Generic",
            "Any LaTeX document: build, output, references; accessibility as advice.",
            Off,
            Recommended,
        ),
        "thesis" => (
            "Thesis",
            "Theses and dissertations: accessible PDF/UA output required, no page limit.",
            Off,
            Required,
        ),
        "paper" => (
            "Paper",
            "Conference or journal paper: AI-use disclosure recommended, accessible (tagged) PDF required.",
            Recommended,
            Required,
        ),
        "arxiv" => (
            "arXiv",
            "arXiv submission: no absolute paths, no shell escape, .bib or a matching .bbl included, pdfLaTeX-safe figures.",
            Off,
            Recommended,
        ),
        "double-blind" => (
            "Double-blind review",
            "Anonymous submission: no author names in the PDF metadata or source, no acknowledgments.",
            Recommended,
            Recommended,
        ),
        _ => return None,
    };
    Some(VenueProfile {
        id: name.to_string(),
        name: display.to_string(),
        description: description.to_string(),
        paper: Some(crate::Paper::Any),
        disclosure: Some(disclosure),
        accessibility: Some(accessibility),
        anonymous: (name == "double-blind").then_some(true),
        arxiv: (name == "arxiv").then_some(true),
        checks: Some(ALL_CHECKS.iter().map(|c| (*c).to_string()).collect()),
        ..empty()
    })
}

fn empty() -> VenueProfile {
    VenueProfile {
        id: String::new(),
        name: String::new(),
        description: String::new(),
        page_limit: None,
        paper: None,
        anonymous: None,
        disclosure: None,
        accessibility: None,
        arxiv: None,
        required_sections: None,
        checklist: None,
        review_records: None,
        leftovers_allow: None,
        leftovers: None,
        figures: None,
        checks: None,
        year: None,
        source: None,
        checked_on: None,
        deadline: None,
        style_files: None,
        text_block: None,
        anonymized_by_class: None,
        notes: None,
    }
}

/// The built-in profile `name`, if there is one.
#[must_use]
pub fn builtin_profile(name: &str) -> Option<VenueProfile> {
    builtin(name)
}

/// All built-in profiles, in listing order.
#[must_use]
pub fn builtin_profiles() -> Vec<VenueProfile> {
    BUILTIN_NAMES
        .iter()
        .filter_map(|name| builtin(name))
        .collect()
}

/// Why a profile could not be resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileError {
    /// `UnknownProfileError`: the message lists the built-in and venue profiles.
    Unknown { name: String, message: String },
    /// The `extends` chain loops (the TypeScript overflows the stack on this).
    Cycle { name: String },
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileError::Unknown { message, .. } => f.write_str(message),
            ProfileError::Cycle { name } => write!(f, "Profile \"{name}\" extends itself"),
        }
    }
}

impl std::error::Error for ProfileError {}

fn unknown(name: &str, extra: &Registry) -> ProfileError {
    let mut names: Vec<&str> = venue_profile_data().names().collect();
    for key in extra.names() {
        if !names.contains(&key) {
            names.push(key);
        }
    }
    let mut message = format!(
        "Unknown profile \"{name}\". Built-in profiles: {}",
        BUILTIN_NAMES.join(", ")
    );
    if !names.is_empty() {
        message.push_str(". Venue profiles: ");
        message.push_str(&names.join(", "));
    }
    ProfileError::Unknown {
        name: name.to_string(),
        message,
    }
}

macro_rules! overlay {
    ($merged:ident, $inline:ident, $($field:ident),+) => {
        $(if let Some(value) = &$inline.$field { $merged.$field = Some(value.clone()); })+
    };
}

/// Merges `inline` over `parent`; `page_limit` merges field by field.
fn merge(parent: VenueProfile, inline: &ProfileData) -> VenueProfile {
    let mut merged = parent;
    if let Some(id) = inline.id.as_ref().filter(|id| !id.is_empty()) {
        merged.id.clone_from(id);
    }
    if let Some(name) = &inline.name {
        merged.name.clone_from(name);
    }
    if let Some(description) = &inline.description {
        merged.description.clone_from(description);
    }
    if let Some(limit) = &inline.page_limit {
        let mut combined = merged.page_limit.take().unwrap_or_default();
        overlay!(combined, limit, max, end_label, counts, excludes);
        merged.page_limit = Some(combined);
    }
    overlay!(
        merged,
        inline,
        paper,
        anonymous,
        disclosure,
        accessibility,
        arxiv,
        required_sections,
        checklist,
        review_records,
        leftovers_allow,
        leftovers,
        figures,
        checks,
        year,
        source,
        checked_on,
        deadline,
        style_files,
        text_block,
        anonymized_by_class,
        notes
    );
    merged
}

const MAX_DEPTH: usize = 64;

fn lookup(name: &str, venues: &Registry, depth: usize) -> Result<VenueProfile, ProfileError> {
    if let Some(built) = builtin(name) {
        return Ok(built);
    }
    if depth > MAX_DEPTH {
        return Err(ProfileError::Cycle {
            name: name.to_string(),
        });
    }
    let data = venues.get(name).ok_or_else(|| unknown(name, venues))?;
    let parent = lookup(
        data.extends.as_deref().unwrap_or("generic"),
        venues,
        depth + 1,
    )?;
    let mut fields = data.clone();
    if fields.description.is_none() {
        let year = data
            .year
            .as_ref()
            .map(|year| format!(" ({})", year.display()));
        fields.description = Some(format!(
            "{}{}",
            data.name.as_deref().unwrap_or("undefined"),
            year.unwrap_or_default()
        ));
    }
    Ok(merge(parent, &fields))
}

/// What to resolve: a profile by name, or an inline profile over a built-in or venue profile.
#[derive(Clone, Copy, Debug)]
pub enum ProfileRef<'a> {
    Name(&'a str),
    Inline(&'a ProfileData),
}

/// Resolves a profile by name, or an inline profile whose fields override a built-in or venue
/// profile (`extends`, default `generic`; or `id` when it names one). `venues` is the venue
/// set, [`venue_profile_data`] unless a test passes another.
///
/// # Errors
/// [`ProfileError::Unknown`] for an unknown name.
pub fn resolve_profile(
    profile: ProfileRef<'_>,
    venues: &Registry,
) -> Result<VenueProfile, ProfileError> {
    match profile {
        ProfileRef::Name(name) => lookup(name, venues, 0),
        ProfileRef::Inline(inline) => {
            let base = match (&inline.extends, &inline.id) {
                (Some(base), _) => base.as_str(),
                (None, Some(id))
                    if !id.is_empty() && (builtin(id).is_some() || venues.contains(id)) =>
                {
                    id.as_str()
                }
                _ => "generic",
            };
            Ok(merge(lookup(base, venues, 0)?, inline))
        }
    }
}
