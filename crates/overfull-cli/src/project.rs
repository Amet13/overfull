//! `project.ts`: which files belong to the project, and where the main file, its `.aux` and the
//! figures are.

use crate::io::CliError;
use crate::jspath::{cmp_utf16, join, relative};
use crate::safety::inside_root_or_none;
use overfull_venue::{ImageFile, TexFile};
use pipeline_core::tex::strip_comments;
use regex::Regex;
use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

/// Folders that never hold the paper: version control, dependencies, tool caches.
const SKIP_DIRS: [&str; 18] = [
    ".git",
    "node_modules",
    ".overfull",
    "_minted",
    "dist",
    ".github",
    ".agents",
    ".claude",
    "__pycache__",
    ".venv",
    ".tox",
    ".nox",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".ipynb_checkpoints",
    ".Rproj.user",
    ".direnv",
];

/// Most directory entries the walk looks at; beyond it the listing is `truncated`.
pub const MAX_ENTRIES: usize = 20000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFiles {
    /// Project files relative to the root, forward slashes, sorted.
    pub files: Vec<String>,
    /// The walk stopped at `MAX_ENTRIES`: files in the deepest folders may be missing.
    pub truncated: bool,
}

struct Entry {
    name: String,
    is_symlink: bool,
    is_dir: bool,
}

fn read_entries(dir: &str) -> Vec<Entry> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Entry> = rd
        .filter_map(Result::ok)
        .map(|e| {
            let ft = e.file_type().ok();
            Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                is_symlink: ft.is_some_and(|t| t.is_symlink()),
                is_dir: ft.is_some_and(|t| t.is_dir()),
            }
        })
        .collect();
    out.sort_by(|a, b| cmp_utf16(&a.name, &b.name));
    out
}

/// A Python virtualenv (any name) or a conda environment.
fn is_environment(entries: &[Entry]) -> bool {
    entries
        .iter()
        .any(|e| e.name == "pyvenv.cfg" || e.name == "conda-meta")
}

#[derive(PartialEq, Eq)]
enum Kind {
    Dir,
    File,
    Skip,
}

/// A directory to walk, a file to list, or neither (a link out of the project, a broken link).
fn kind_of(full: &str, entry: &Entry, real_root: &str) -> Kind {
    if !entry.is_symlink {
        return if entry.is_dir { Kind::Dir } else { Kind::File };
    }
    let Ok(meta) = fs::metadata(full) else {
        return Kind::Skip;
    };
    if meta.is_dir() {
        return Kind::Skip;
    }
    match fs::canonicalize(full) {
        Ok(r) if inside_root_or_none(real_root, &r.to_string_lossy()).is_some() => Kind::File,
        _ => Kind::Skip,
    }
}

/// Project files, skipping VCS, dependencies, environments and caches. The walk goes level by
/// level (the files of a folder, then its folders, hidden ones last) and stops after
/// `max_entries` entries with `truncated` set. Symlinked directories are not followed, and
/// symlinked files are listed only when they point inside the project.
#[must_use]
pub fn list_project_files(root: &str, max_entries: usize) -> ProjectFiles {
    let mut files: Vec<String> = Vec::new();
    let real_root = fs::canonicalize(root)
        .map_or_else(|_| root.to_string(), |p| p.to_string_lossy().into_owned());
    let mut seen = 0usize;
    let mut queue: VecDeque<String> = VecDeque::from([root.to_string()]);
    while let Some(dir) = queue.pop_front() {
        let entries = read_entries(&dir);
        if dir != root && is_environment(&entries) {
            continue;
        }
        let mut dirs: Vec<String> = Vec::new();
        for entry in &entries {
            seen += 1;
            if seen > max_entries {
                files.sort_by(|a, b| cmp_utf16(a, b));
                return ProjectFiles {
                    files,
                    truncated: true,
                };
            }
            let full = join(&dir, &entry.name);
            match kind_of(&full, entry, &real_root) {
                Kind::Dir if !SKIP_DIRS.contains(&entry.name.as_str()) => dirs.push(full),
                Kind::File => files.push(relative(root, &full)),
                _ => {}
            }
        }
        let hidden = |p: &String| p.rsplit('/').next().is_some_and(|b| b.starts_with('.'));
        queue.extend(dirs.iter().filter(|d| !hidden(d)).cloned());
        queue.extend(dirs.iter().filter(|d| hidden(d)).cloned());
    }
    files.sort_by(|a, b| cmp_utf16(a, b));
    ProjectFiles {
        files,
        truncated: false,
    }
}

/// The project's file paths (see [`list_project_files`]).
#[must_use]
pub fn list_files(root: &str) -> Vec<String> {
    list_project_files(root, MAX_ENTRIES).files
}

fn diff_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)-diff[0-9a-f]{4,40}\.tex$").expect("static pattern"))
}

/// latexdiff output (`main-diff1a2b3c4.tex`) and Overfull's own diff files are not the paper.
#[must_use]
pub fn is_diff_artifact(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.starts_with("overfull-diff") || diff_re().is_match(name)
}

/// Largest source file read for the venue checks.
pub const MAX_TEX_BYTES: u64 = 20 * 1024 * 1024;

/// A file that was left out of a read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

fn ext_re(pattern: &'static str, cell: &'static OnceLock<Regex>) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("static pattern"))
}

fn open_nonblocking(path: &str) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NONBLOCK);
    }
    o.open(path)
}

fn read_text(mut f: File) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads the project's .tex/.sty/.cls files. Non-regular files and files over `MAX_TEX_BYTES`
/// are skipped and listed in `skipped` with the reason.
pub fn read_tex_files(root: &str, files: &[String], skipped: &mut Vec<Skipped>) -> Vec<TexFile> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = ext_re(r"(?i)\.(tex|sty|cls)$", &RE);
    let mut out = Vec::new();
    for path in files {
        if !re.is_match(path) || is_diff_artifact(path) {
            continue;
        }
        let Ok(f) = open_nonblocking(&join(root, path)) else {
            continue;
        };
        let Ok(meta) = f.metadata() else { continue };
        if !meta.is_file() {
            skipped.push(Skipped {
                path: path.clone(),
                reason: "not a regular file".into(),
            });
            continue;
        }
        if meta.len() > MAX_TEX_BYTES {
            skipped.push(Skipped {
                path: path.clone(),
                reason: format!("larger than {} MB", MAX_TEX_BYTES / 1024 / 1024),
            });
            continue;
        }
        match read_text(f) {
            Ok(content) => out.push(TexFile {
                path: path.clone(),
                content,
            }),
            Err(e) => skipped.push(Skipped {
                path: path.clone(),
                reason: e.to_string(),
            }),
        }
    }
    out
}

/// Reads a file when it exists. A path that exists but is not a regular file is a usage error.
pub fn read_if_exists(path: &str) -> Result<Option<String>, CliError> {
    if !Path::new(path).exists() {
        return Ok(None);
    }
    require_regular_file(path)?;
    fs::read(path)
        .map(|b| Some(String::from_utf8_lossy(&b).into_owned()))
        .map_err(|e| CliError::Internal(e.to_string()))
}

/// Errors with a usage error unless `path` is a regular file.
pub fn require_regular_file(path: &str) -> Result<(), CliError> {
    let st = fs::metadata(path)
        .map_err(|e| CliError::Usage(format!("Cannot read {path}: {}", describe(&e))))?;
    if !st.is_file() {
        return Err(CliError::Usage(format!(
            "{path} is not a file ({}).",
            if st.is_dir() {
                "it is a directory"
            } else {
                "it is a pipe, socket or device"
            }
        )));
    }
    Ok(())
}

/// The message Node gives for a failed system call, as far as the plain cases go.
fn describe(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "ENOENT: no such file or directory".into(),
        std::io::ErrorKind::PermissionDenied => "EACCES: permission denied".into(),
        _ => e.to_string(),
    }
}

/// Main .aux plus aux files of `\include`d chapters. Paths outside the project are ignored.
pub fn read_aux(root: &str, jobname: &str, aux_dir: &str) -> Result<Option<String>, CliError> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = ext_re(r"\\@input\{([^}]+\.aux)\}", &RE);
    let dir = join(root, aux_dir);
    let main_path = inside_root_or_none(root, &join(&dir, &format!("{jobname}.aux")));
    let main = match main_path {
        Some(p) => read_if_exists(&p)?,
        None => None,
    };
    let Some(main) = main else { return Ok(None) };
    let mut parts = vec![main.clone()];
    for m in re.captures_iter(&main) {
        if let Some(p) = inside_root_or_none(root, &join(&dir, &m[1]))
            && let Some(extra) = read_if_exists(&p)?.filter(|t| !t.is_empty())
        {
            parts.push(extra);
        }
    }
    Ok(Some(parts.join("\n")))
}

/// How the main file was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    MainTex,
    OnlyDocument,
    MatchingBuildOutput,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MainDetection {
    /// The chosen main file, or `None` when there is none or it is ambiguous.
    pub main: Option<String>,
    pub how: Option<How>,
    /// Every root-level .tex file with an uncommented `\documentclass`.
    pub candidates: Vec<String>,
}

fn is_regular(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// Finds the main file when nothing names it: `main.tex` if present, else the root-level .tex
/// files with an uncommented `\documentclass`. One candidate is the main file. Several: the
/// one with a matching .log or .pdf (in the root or the given output directories), if exactly
/// one has; otherwise `main` is `None` and `candidates` lists them. A `main.tex` that is no
/// document and that one of those files `\input`s is a part of the paper, and is passed over.
#[must_use]
pub fn detect_main(root: &str, output_dirs: &[String]) -> MainDetection {
    static TEX: OnceLock<Regex> = OnceLock::new();
    static DOC: OnceLock<Regex> = OnceLock::new();
    static OWN: OnceLock<Regex> = OnceLock::new();
    static PART: OnceLock<Regex> = OnceLock::new();
    let tex = ext_re(r"(?i)\.tex$", &TEX);
    let doc = ext_re(r"\\documentclass(?-u:\b)", &DOC);
    let own = ext_re(r"\\documentclass(?-u:\b)|\\begin\{document\}", &OWN);
    let main_tex = || MainDetection {
        main: Some("main.tex".into()),
        how: Some(How::MainTex),
        candidates: vec![],
    };
    let has_main_tex = is_regular(&join(root, "main.tex"));
    if has_main_tex
        && File::open(join(root, "main.tex"))
            .ok()
            .and_then(|f| read_text(f).ok())
            .is_some_and(|text| own.is_match(&strip_comments(&text)))
    {
        return main_tex();
    }
    let Ok(rd) = fs::read_dir(root) else {
        return if has_main_tex {
            main_tex()
        } else {
            MainDetection::default()
        };
    };
    let mut names: Vec<String> = rd
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_by(|a, b| cmp_utf16(a, b));
    let part = ext_re(
        r"\\(?:input|include)\s*\{\s*(?:\./)?main(?:\.tex)?\s*\}",
        &PART,
    );
    let mut includes_main = false;
    let mut candidates: Vec<String> = Vec::new();
    for name in names {
        if !tex.is_match(&name) || is_diff_artifact(&name) {
            continue;
        }
        let Ok(f) = File::open(join(root, &name)) else {
            continue;
        };
        let Ok(meta) = f.metadata() else { continue };
        if !meta.is_file() || meta.len() > MAX_TEX_BYTES {
            continue;
        }
        let Ok(text) = read_text(f) else { continue };
        let code = strip_comments(&text);
        if doc.is_match(&code) {
            includes_main |= part.is_match(&code);
            candidates.push(name);
        }
    }
    if has_main_tex && !includes_main {
        return main_tex();
    }
    if candidates.len() == 1 {
        return MainDetection {
            main: Some(candidates[0].clone()),
            how: Some(How::OnlyDocument),
            candidates,
        };
    }
    if candidates.len() > 1 {
        let built: Vec<&String> = candidates
            .iter()
            .filter(|c| {
                let stem = tex.replace(c, "").into_owned();
                output_dirs.iter().any(|d| {
                    ["log", "pdf"]
                        .iter()
                        .any(|ext| is_regular(&join(&join(root, d), &format!("{stem}.{ext}"))))
                })
            })
            .collect();
        if built.len() == 1 {
            return MainDetection {
                main: Some(built[0].clone()),
                how: Some(How::MatchingBuildOutput),
                candidates,
            };
        }
    }
    MainDetection {
        main: None,
        how: None,
        candidates,
    }
}

/// The usage error for several possible main files.
#[must_use]
pub fn ambiguous_main_error(candidates: &[String]) -> CliError {
    let first = candidates.first().map_or("paper.tex", String::as_str);
    CliError::Usage(format!(
        "More than one .tex file here has a \\documentclass: {}.\nSay which is the main file: `overfull check --main {first}`, or set `main: {first}` in overfull.yml.",
        candidates.join(", ")
    ))
}

/// Most figure files read for the metadata check, and the size limit of each.
const MAX_IMAGES: usize = 200;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// The PNG, JPEG and PDF figures in the project (not the built PDF), for
/// `anonymity-image-metadata`.
#[must_use]
pub fn read_images(root: &str, files: &[String], exclude: &str) -> Vec<ImageFile> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = ext_re(r"(?i)\.(png|jpe?g|pdf)$", &RE);
    let mut out = Vec::new();
    for path in files {
        if out.len() >= MAX_IMAGES {
            break;
        }
        if path == exclude || !re.is_match(path) {
            continue;
        }
        if let Ok(bytes) = fs::read(join(root, path))
            && bytes.len() <= MAX_IMAGE_BYTES
        {
            out.push(ImageFile {
                path: path.clone(),
                bytes,
            });
        }
    }
    out
}

/// The distinct values of `items`, first occurrence first (`[...new Set(items)]`).
#[must_use]
pub fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|i| seen.insert(i.clone()))
        .collect()
}
