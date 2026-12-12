//! `style-file-modified`, ported from `style-file.ts`: the project's copy of a style file the
//! profile names differs from the recorded SHA-256.

use crate::tex::TexFile;
use crate::types::VenueProfile;
use overfull_model::sha256_hex;
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value};

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `style-file-modified` problems for the style files with a recorded hash.
#[must_use]
pub fn style_file_problems(profile: &VenueProfile, files: &[TexFile]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for sf in profile.style_files.as_deref().unwrap_or(&[]) {
        let Some(want) = sf.sha256.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        let want = want.to_lowercase();
        for f in files {
            if base_name(&f.path) != sf.name || sha256_hex(&f.content) == want {
                continue;
            }
            if f.content.contains("\r\n") && sha256_hex(&f.content.replace("\r\n", "\n")) == want {
                continue;
            }
            let mut data = Map::new();
            data.insert("file".into(), Value::String(f.path.clone()));
            data.insert("styleFile".into(), Value::String(sf.name.clone()));
            data.insert("expected".into(), Value::String(want.clone()));
            problems.push(Problem {
                rule: "style-file-modified".into(),
                check: CheckId::Venue,
                severity: Severity::Warning,
                message: format!(
                    "{} differs from the official {} for {}",
                    f.path, sf.name, profile.name
                ),
                location: Some(Location {
                    file: Some(f.path.clone()),
                    ..Location::default()
                }),
                detail: Some(format!(
                    "Expected SHA-256 {want}. Venues often reject papers built with a changed style file."
                )),
                fix: Some(format!(
                    "Download {} again from the venue's page and keep your changes in your own files",
                    sf.name
                )),
                related: None,
                evidence: None,
                data: Some(data),
            });
        }
    }
    problems
}
