//! The path half of `safety.ts`: refuse paths outside the project (also through symlinks), and
//! write report files without following a symlink.

use crate::io::CliError;
use crate::jspath::{dirname, is_absolute, relative, resolve};
use std::fs;
use std::path::Path;

fn usage(message: String) -> CliError {
    CliError::Usage(message)
}

fn is_inside(root: &str, target: &str) -> bool {
    let rel = relative(root, target);
    rel.is_empty() || (!rel.starts_with("../") && rel != ".." && !is_absolute(&rel))
}

fn real(path: &str) -> Option<String> {
    fs::canonicalize(path)
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Resolves `path` against the project root and refuses anything outside it, including through
/// symlinks. `what` names the path in the error.
pub fn inside_root(root: &str, path: &str, what: &str) -> Result<String, CliError> {
    let abs = resolve(root, path);
    let mut ok = is_inside(root, &abs);
    if ok
        && Path::new(&abs).exists()
        && let (Some(r), Some(a)) = (real(root), real(&abs))
    {
        ok = is_inside(&r, &a);
    }
    if !ok {
        return Err(usage(format!(
            "{what} \"{path}\" is outside the project directory ({root}). Overfull only reads and writes files inside the project."
        )));
    }
    Ok(abs)
}

/// Like [`inside_root`], but `None` instead of an error (for paths found inside files).
#[must_use]
pub fn inside_root_or_none(root: &str, path: &str) -> Option<String> {
    inside_root(root, path, "path").ok()
}

/// Resolves a path the CLI is about to write and refuses it unless it stays inside `root` after
/// symlinks: the nearest existing ancestor is resolved, and a dangling symlink anywhere on the
/// way is refused.
pub fn inside_root_for_write(root: &str, path: &str, what: &str) -> Result<String, CliError> {
    let abs = inside_root(root, path, what)?;
    let refuse = |why: &str| {
        usage(format!(
            "{what} \"{path}\" {why}. Overfull only writes files inside the project directory ({root})."
        ))
    };
    let mut probe = abs.clone();
    loop {
        if let Ok(st) = fs::symlink_metadata(&probe) {
            if st.file_type().is_symlink() && !Path::new(&probe).exists() {
                return Err(refuse("goes through a dangling symlink"));
            }
            break;
        }
        let parent = dirname(&probe);
        if parent == probe {
            break;
        }
        probe = parent;
    }
    let (Some(real_root), Some(real_probe)) = (real(root), real(&probe)) else {
        return Err(refuse("cannot be resolved"));
    };
    if !is_inside(&real_root, &real_probe) {
        return Err(refuse("leads outside the project through a symlink"));
    }
    Ok(abs)
}

/// Where a report file goes, and whether that place is inside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportTarget {
    pub path: String,
    pub in_project: bool,
}

/// Resolves a report file to write (`check --write`, the Action's `sarif` input): inside the
/// project it must stay there after symlinks and must not be a symlink itself; an absolute path
/// outside the project is the caller's own choice and is kept.
pub fn report_target(root: &str, path: &str, what: &str) -> Result<ReportTarget, CliError> {
    let abs = resolve(root, path);
    let real_root = real(root).unwrap_or_else(|| root.to_string());
    if is_absolute(path) && !is_inside(root, &abs) && !is_inside(&real_root, &abs) {
        return Ok(ReportTarget {
            path: abs,
            in_project: false,
        });
    }
    if fs::symlink_metadata(&abs).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(usage(format!(
            "{what} \"{path}\" is a symlink. Overfull does not write reports through symlinks inside the project; remove it or choose another file."
        )));
    }
    Ok(ReportTarget {
        path: inside_root_for_write(root, path, what)?,
        in_project: true,
    })
}

/// Writes a report file, creating its folder. Inside the project the file is opened without
/// following a symlink, so a link created after [`report_target`] checked is not followed.
pub fn write_report(target: &ReportTarget, text: &str) -> Result<(), CliError> {
    let io_err = |e: std::io::Error| CliError::Internal(e.to_string());
    fs::create_dir_all(dirname(&target.path)).map_err(io_err)?;
    if !target.in_project {
        return fs::write(&target.path, text).map_err(io_err);
    }
    use std::io::Write;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc_o_nofollow());
    }
    match opts.open(&target.path) {
        Ok(mut f) => f.write_all(text.as_bytes()).map_err(io_err),
        Err(e) if e.raw_os_error() == Some(ELOOP) => Err(usage(format!(
            "Report file \"{}\" is a symlink; not written.",
            target.path
        ))),
        Err(e) => Err(io_err(e)),
    }
}

#[cfg(target_os = "linux")]
const ELOOP: i32 = 40;
#[cfg(not(target_os = "linux"))]
const ELOOP: i32 = 62;

#[cfg(all(unix, target_os = "linux"))]
const fn libc_o_nofollow() -> i32 {
    0o400_000
}
#[cfg(all(unix, not(target_os = "linux")))]
const fn libc_o_nofollow() -> i32 {
    0x100
}

/// True when `path` is a symlink whose target does not exist.
#[must_use]
pub fn is_dangling_symlink(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
        && !Path::new(path).exists()
}
