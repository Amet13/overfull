//! `safety.ts`: keeping the paths the CLI reads and writes inside the project.

use crate::io::CliError;
use crate::jspath::{dirname, relative, resolve};
use std::path::Path;

fn is_inside(root: &str, target: &str) -> bool {
    let rel = relative(root, target);
    rel.is_empty() || (!rel.starts_with("../") && rel != "..")
}

fn real(p: &str) -> Option<String> {
    std::fs::canonicalize(p)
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
    if ok {
        Ok(abs)
    } else {
        Err(CliError::Usage(format!(
            "{what} \"{path}\" is outside the project directory ({root}). Overfull only reads and writes files inside the project."
        )))
    }
}

/// Like [`inside_root`] for a path about to be written: the nearest existing ancestor must stay
/// inside the project after symlinks, and a dangling symlink on the way is refused.
pub fn inside_root_for_write(root: &str, path: &str, what: &str) -> Result<String, CliError> {
    let abs = inside_root(root, path, what)?;
    let refuse = |why: &str| {
        CliError::Usage(format!(
            "{what} \"{path}\" {why}. Overfull only writes files inside the project directory ({root})."
        ))
    };
    let mut probe = abs.clone();
    loop {
        if let Ok(meta) = std::fs::symlink_metadata(&probe) {
            if meta.file_type().is_symlink() && !Path::new(&probe).exists() {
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
    let (Some(r), Some(p)) = (real(root), real(&probe)) else {
        return Err(refuse("cannot be resolved"));
    };
    if !is_inside(&r, &p) {
        return Err(refuse("leads outside the project through a symlink"));
    }
    Ok(abs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_paths_outside() {
        assert_eq!(inside_root("/a/b", "c/d", "File").unwrap(), "/a/b/c/d");
        assert!(inside_root("/a/b", "../x", "File").is_err());
        assert!(inside_root("/a/b", "/etc/passwd", "File").is_err());
    }
}
