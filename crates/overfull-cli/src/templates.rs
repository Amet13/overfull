//! `templates.ts`: the project templates (compiled into the binary by `build.rs`), their copy to
//! a new folder, and the agent kit that `init --here` writes.

use regex::Regex;
use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

include!(concat!(env!("OUT_DIR"), "/templates.rs"));

pub const TEMPLATE_NAMES: [&str; 2] = ["thesis", "paper"];

/// Templates that were removed, and where their last version is.
#[must_use]
pub fn removed_template(name: &str) -> Option<&'static str> {
    (name == "slides").then_some("https://github.com/Amet13/overfull/tree/v3.2.0/templates/slides")
}

static BUILD_OUTPUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\.(aux|bbl|bcf|bcf-SAVE-ERROR|blg|fdb_latexmk|fls|lof|lot|lol|log|run\.xml|synctex\.gz|toc|out|xdv|nav|snm|vrb|idx|ilg|ind|glo|gls|glg|ist|xmpi)$|-luamml-mathml\.html$",
    )
    .expect("static pattern")
});

/// True for files that belong in a template copy (sources, not build outputs).
#[must_use]
pub fn is_template_file(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split(['\\', '/']).collect();
    if parts
        .iter()
        .any(|p| matches!(*p, ".overfull" | "node_modules" | ".git") || p.starts_with("_minted"))
    {
        return false;
    }
    let name = parts.last().copied().unwrap_or("");
    if BUILD_OUTPUT.is_match(name) || name.starts_with("overfull-diff") {
        return false;
    }
    // Root-level PDFs are build outputs; figures live in subdirectories.
    !(parts.len() == 1 && name.to_lowercase().ends_with(".pdf"))
}

/// True when the binary carries the named template.
#[must_use]
pub fn has_template(name: &str) -> bool {
    let prefix = format!("{name}/");
    TEMPLATE_FILES.iter().any(|(k, _)| k.starts_with(&prefix))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn symlink_dir(target: &str, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn symlink_dir(target: &str, at: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, at)
}

/// Writes a bundled template to `dest` (build outputs are left out; links are kept, or copied
/// where links are not allowed).
pub fn write_template(name: &str, dest: &str) -> std::io::Result<()> {
    let dest = Path::new(dest);
    fs::create_dir_all(dest)?;
    let prefix = format!("{name}/");
    for (key, bytes) in TEMPLATE_FILES {
        let Some(rel) = key.strip_prefix(&prefix) else {
            continue;
        };
        if !is_template_file(rel) {
            continue;
        }
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, bytes)?;
    }
    for (key, link) in TEMPLATE_LINKS {
        let Some(rel) = key.strip_prefix(&prefix) else {
            continue;
        };
        if !is_template_file(rel) {
            continue;
        }
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        if symlink_dir(link, &target).is_err() {
            let from = target.parent().unwrap_or(dest).join(link);
            copy_dir(&from, &target)?;
        }
    }
    Ok(())
}

/// A file of the agent kit: path relative to the project root, and its bytes.
#[derive(Debug, Clone)]
pub struct AgentFile {
    pub path: String,
    pub content: Vec<u8>,
}

/// What an agent kit holds: AGENTS.md, the pointer files and the skills.
const AGENT_KIT_FILES: [&str; 8] = [
    "AGENTS.md",
    "CLAUDE.md",
    "GEMINI.md",
    ".github/copilot-instructions.md",
    ".cursor/rules/overfull.mdc",
    ".claude/settings.json",
    ".gemini/settings.json",
    ".codex/hooks.json",
];
const AGENT_KIT_PREFIX: &str = ".agents/skills/";

fn is_agent_kit_file(rel: &str) -> bool {
    (AGENT_KIT_FILES.contains(&rel) || rel.starts_with(AGENT_KIT_PREFIX)) && is_template_file(rel)
}

/// The ICU primary weight of the characters that occur in kit paths: punctuation, digits, letters.
fn primary(c: char) -> (u8, u32) {
    match c {
        '_' => (1, 0),
        '-' => (1, 1),
        '.' => (1, 2),
        '/' => (1, 3),
        c if c.is_ascii_digit() => (2, u32::from(c)),
        c => (3, c.to_lowercase().next().map_or(0, u32::from)),
    }
}

/// `String.prototype.localeCompare` for the ASCII paths of the kit: punctuation before digits
/// before letters, letters without regard to case, lower case first on a tie.
fn locale_compare(a: &str, b: &str) -> Ordering {
    let by_primary = a.chars().map(primary).cmp(b.chars().map(primary));
    by_primary.then_with(|| {
        a.chars()
            .map(char::is_uppercase)
            .cmp(b.chars().map(char::is_uppercase))
    })
}

/// The agent kit for `overfull init --here`: AGENTS.md, the pointer files and `.agents/skills/`,
/// read from a bundled template (every template carries the same copy). `None` when no template
/// is bundled.
#[must_use]
pub fn agent_kit() -> Option<Vec<AgentFile>> {
    for name in TEMPLATE_NAMES {
        let prefix = format!("{name}/");
        let mut files: Vec<AgentFile> = TEMPLATE_FILES
            .iter()
            .filter_map(|(key, bytes)| {
                let rel = key.strip_prefix(&prefix)?;
                is_agent_kit_file(rel).then(|| AgentFile {
                    path: rel.to_string(),
                    content: bytes.to_vec(),
                })
            })
            .collect();
        if files.iter().any(|f| f.path == "AGENTS.md") {
            files.sort_by(|a, b| locale_compare(&a.path, &b.path));
            return Some(files);
        }
    }
    None
}
