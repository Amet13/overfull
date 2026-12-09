//! Style-file lookup and venue guessing, ported from `packages/core/src/venue/styles.ts`.

use crate::profiles::{Registry, venue_profile_data};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// `String.prototype.trim`.
fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| {
        matches!(
            c,
            '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    })
}

/// A sort in JavaScript's order (UTF-16 code units).
fn js_sort(items: &mut [String]) {
    items.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}

/// Base name of a path, lower-cased.
fn base_name(file: &str) -> String {
    file.rsplit(['\\', '/'])
        .next()
        .unwrap_or(file)
        .to_lowercase()
}

/// Venue profile ids whose data names `file_name` (a path or base name, case-insensitive) as a
/// required style file. Used to suggest a profile for a project that already contains a
/// venue's style file.
#[must_use]
pub fn profiles_for_style_file(file_name: &str, profiles: &Registry) -> Vec<String> {
    let want = base_name(file_name);
    let mut ids: Vec<String> = profiles
        .0
        .iter()
        .filter(|(_, p)| {
            p.style_files
                .as_ref()
                .is_some_and(|files| files.iter().any(|f| base_name(&f.name) == want))
        })
        .map(|(key, p)| p.id.clone().unwrap_or_else(|| key.clone()))
        .collect();
    js_sort(&mut ids);
    ids
}

/// [`profiles_for_style_file`] over the compiled-in venue profiles.
#[must_use]
pub fn builtin_profiles_for_style_file(file_name: &str) -> Vec<String> {
    profiles_for_style_file(file_name, venue_profile_data())
}

const THESIS_CLASSES: [&str; 5] = ["report", "book", "memoir", "scrreprt", "scrbook"];

static DOCUMENT_CLASS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\documentclass(?:\[[^\[\]]*\])?\{([^{}]+)\}").expect("regex"));
static USE_PACKAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:usepackage|RequirePackage)(?:\[[^\[\]]*\])?\{([^{}]+)\}").expect("regex")
});
static STYLE_EXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u)\.(?:sty|cls|bst)$").expect("regex"));
static CHAPTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\chapter(?-u:\b)").expect("regex"));
static THESIS_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u)thesis|dissertation").expect("regex"));

/// The class `\documentclass` loads in `source` (comments removed), or `None`.
#[must_use]
pub fn document_class_name(source: &str) -> Option<String> {
    DOCUMENT_CLASS
        .captures(source)
        .map(|caps| trim(&caps[1]).to_string())
}

/// The venue profile a project points to, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VenueGuess {
    /// A venue's profile id, `thesis` or `generic`.
    pub profile: String,
    /// How it was chosen, in words.
    pub how: String,
    /// The project's style and class files that belong to a venue.
    pub style_files: Vec<String>,
}

/// What `guess_venue` looks at.
#[derive(Clone, Copy, Debug, Default)]
pub struct GuessInput<'a> {
    /// The `.tex` text with comments removed.
    pub sources: &'a str,
    /// The project's paths (its `.sty`, `.cls` and `.bst` files count).
    pub file_names: &'a [String],
    /// The main file's class.
    pub document_class: Option<&'a str>,
}

/// The venue profile a project points to: the venue whose style or class file the project has
/// or loads, `thesis` for a report-like class with chapters, else `generic`. `lookup` maps a
/// file name to the venue profile ids that require it.
pub fn guess_venue(input: &GuessInput<'_>, lookup: &dyn Fn(&str) -> Vec<String>) -> VenueGuess {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for file in input.file_names {
        if STYLE_EXT.is_match(file) {
            names.insert(file.clone());
        }
    }
    for caps in USE_PACKAGE.captures_iter(input.sources) {
        for package in caps[1].split(',') {
            names.insert(format!("{}.sty", trim(package)));
        }
    }
    let class = input.document_class.filter(|class| !class.is_empty());
    if let Some(class) = class {
        names.insert(format!("{class}.cls"));
    }
    let mut style_files: Vec<String> = names.into_iter().collect();
    js_sort(&mut style_files);
    style_files.retain(|name| !lookup(name).is_empty());
    let mut profiles: Vec<String> = Vec::new();
    for name in &style_files {
        for id in lookup(name) {
            if !profiles.contains(&id) {
                profiles.push(id);
            }
        }
    }
    js_sort(&mut profiles);
    let result = |profile: &str, how: String| VenueGuess {
        profile: profile.to_string(),
        how,
        style_files: style_files.clone(),
    };
    if profiles.len() == 1 {
        let only = &profiles[0];
        return result(
            only,
            format!("the project uses a style file of the \"{only}\" venue"),
        );
    }
    if profiles.len() > 1 {
        return result(
            "generic",
            format!(
                "style files match several venues ({}): choose one",
                profiles.join(", ")
            ),
        );
    }
    if let Some(class) = class {
        let thesis_like = (THESIS_CLASSES.contains(&class) && CHAPTER.is_match(input.sources))
            || THESIS_NAME.is_match(class);
        if thesis_like {
            return result(
                "thesis",
                format!(
                    "no known venue style file; class \"{class}\" with chapters looks like a thesis"
                ),
            );
        }
    }
    result(
        "generic",
        "no known venue style file found, so no venue rules are assumed".to_string(),
    )
}
