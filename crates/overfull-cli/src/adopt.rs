//! `adopt.ts`, the part `check` uses: the venue profile `init --here` would choose.

use crate::project::{MAX_TEX_BYTES, list_files, strip_percent_comments};
use overfull_venue::{
    GuessInput, builtin_profiles_for_style_file, document_class_name, guess_venue,
};
use std::fs;
use std::io::Read;

/// Most sources read for the guess.
const MAX_SOURCES: usize = 400;

struct Source {
    path: String,
    text: String,
}

/// All project .tex files, comments removed, with their paths.
fn read_sources(root: &str) -> Vec<Source> {
    let mut out = Vec::new();
    for path in list_files(root) {
        if !path.to_ascii_lowercase().ends_with(".tex") {
            continue;
        }
        if let Ok(f) = fs::File::open(format!("{root}/{path}"))
            && let Ok(meta) = f.metadata()
            && meta.len() <= MAX_TEX_BYTES
        {
            let mut bytes = Vec::new();
            if (&f).read_to_end(&mut bytes).is_ok() {
                let raw = String::from_utf8_lossy(&bytes).into_owned();
                out.push(Source {
                    path,
                    text: strip_percent_comments(&raw),
                });
            }
        }
        if out.len() >= MAX_SOURCES {
            break;
        }
    }
    out
}

/// The profile id and how it was chosen: from the venue's style or class files, `thesis` for a
/// report-like class with chapters, else `generic`.
#[must_use]
pub fn detect_venue(root: &str, main: &str) -> (String, String) {
    let sources = read_sources(root);
    let all = sources
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let class = document_class_name(
        sources
            .iter()
            .find(|s| s.path == main)
            .map_or(all.as_str(), |s| s.text.as_str()),
    );
    let files = list_files(root);
    let g = guess_venue(
        &GuessInput {
            sources: &all,
            file_names: &files,
            document_class: class.as_deref(),
        },
        &builtin_profiles_for_style_file,
    );
    (g.profile, g.how)
}
