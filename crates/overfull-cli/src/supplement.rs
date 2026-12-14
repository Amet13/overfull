//! `supplement.ts`: the entries of a supplement folder or zip for `check --supplement`.

use overfull_model::{CheckId, Problem, Severity};
use overfull_pack::SupplementEntry;
use regex::Regex;
use std::fs;
use std::io::Read;
use std::sync::OnceLock;

const MAX_ENTRIES: usize = 20_000;
const MAX_TEXT_BYTES: u64 = 200_000;
const MAX_ZIP_BYTES: u64 = 2_000_000_000;
const TEXT_EXT: &str = r"(?i)\.(?:py|ipynb|md|markdown|txt|rst|cfg|ini|toml|ya?ml|json|sh|bash|r|jl|m|c|cc|cpp|h|hpp|cu|java|js|ts|rs|go|tex|bib|csv|tsv|html|xml|bat|ps1)$|(?:^|/)(?:readme|license|makefile|dockerfile|requirements\.txt)[^/]*$";

fn text_ext(path: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(TEXT_EXT).expect("static pattern"))
        .is_match(path)
}

/// Why a supplement could not be read.
#[derive(Debug)]
struct SupplementError(String);

fn unreadable(path: &str, why: &str) -> Problem {
    Problem {
        rule: "supplement-unreadable".into(),
        check: CheckId::Venue,
        severity: Severity::Error,
        message: format!("Cannot open the supplement {path}: {why}"),
        location: None,
        detail: None,
        fix: Some("Check the path and re-create the zip.".into()),
        related: None,
        evidence: None,
        data: None,
    }
}

/// A regular file's size and, when it is at most `max_bytes`, its bytes. `None` for anything that
/// is not a regular file or cannot be read.
fn read_regular(path: &str, max_bytes: Option<u64>) -> Option<(u64, Option<Vec<u8>>)> {
    let mut f = fs::File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let size = meta.len();
    if max_bytes.is_some_and(|m| size <= m) {
        let mut data = Vec::new();
        f.read_to_end(&mut data).ok()?;
        Some((size, Some(data)))
    } else {
        Some((size, None))
    }
}

fn looks_text(buf: &[u8]) -> bool {
    !buf.iter().take(4096).any(|b| *b == 0)
}

fn walk(root: &str) -> Result<Vec<SupplementEntry>, SupplementError> {
    fn visit(dir: &str, rel: &str, out: &mut Vec<SupplementEntry>) -> Result<(), SupplementError> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .map_err(|e| SupplementError(e.to_string()))?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in names {
            if out.len() >= MAX_ENTRIES {
                return Err(SupplementError(format!("more than {MAX_ENTRIES} files")));
            }
            let full = format!("{dir}/{name}");
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let meta = fs::symlink_metadata(&full).map_err(|e| SupplementError(e.to_string()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                // A folder entry keeps `.git` and caches visible to the rules without reading
                // inside them.
                if [".git", ".hg", ".svn", "node_modules", ".venv"].contains(&name.as_str()) {
                    out.push(SupplementEntry {
                        path: format!("{path}/"),
                        size: 0.0,
                        text: None,
                    });
                    continue;
                }
                visit(&full, &path, out)?;
            } else if meta.is_file() {
                let max = text_ext(&path).then_some(MAX_TEXT_BYTES);
                let Some((size, data)) = read_regular(&full, max) else {
                    continue;
                };
                let text = data
                    .filter(|d| looks_text(d))
                    .map(|d| String::from_utf8_lossy(&d).into_owned());
                #[allow(clippy::cast_precision_loss)]
                out.push(SupplementEntry {
                    path,
                    size: size as f64,
                    text,
                });
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    visit(root, "", &mut out)?;
    Ok(out)
}

fn u16le(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32le(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Entries of a zip, from its central directory. Stored and deflated entries only.
fn read_zip(buf: &[u8]) -> Result<Vec<SupplementEntry>, SupplementError> {
    let damaged = || SupplementError("damaged zip (bad central directory)".into());
    let mut eocd = None;
    if buf.len() >= 22 {
        let low = (buf.len() - 22).saturating_sub(65_535);
        for i in (low..=buf.len() - 22).rev() {
            if u32le(buf, i) == Some(0x0605_4b50) {
                eocd = Some(i);
                break;
            }
        }
    }
    let Some(eocd) = eocd else {
        return Err(SupplementError(
            "not a zip file (no end-of-archive record)".into(),
        ));
    };
    let count = u16le(buf, eocd + 10).ok_or_else(damaged)?;
    let mut p = u32le(buf, eocd + 16).ok_or_else(damaged)?;
    let mut out = Vec::new();
    for _ in 0..count {
        if p + 46 > buf.len() || u32le(buf, p) != Some(0x0201_4b50) {
            return Err(damaged());
        }
        let method = u16le(buf, p + 10).ok_or_else(damaged)?;
        let csize = u32le(buf, p + 20).ok_or_else(damaged)?;
        let size = u32le(buf, p + 24).ok_or_else(damaged)?;
        let nlen = u16le(buf, p + 28).ok_or_else(damaged)?;
        let xlen = u16le(buf, p + 30).ok_or_else(damaged)?;
        let clen = u16le(buf, p + 32).ok_or_else(damaged)?;
        let local = u32le(buf, p + 42).ok_or_else(damaged)?;
        let name = buf
            .get(p + 46..(p + 46 + nlen).min(buf.len()))
            .unwrap_or(&[]);
        let path = String::from_utf8_lossy(name).replace('\\', "/");
        p += 46 + nlen + xlen + clen;
        if out.len() >= MAX_ENTRIES {
            return Err(SupplementError(format!("more than {MAX_ENTRIES} files")));
        }
        let mut text = None;
        if !path.ends_with('/') && (size as u64) <= MAX_TEXT_BYTES && text_ext(&path) {
            let start = (|| Some(local + 30 + u16le(buf, local + 26)? + u16le(buf, local + 28)?))();
            if let Some(start) = start {
                let data = buf
                    .get(start.min(buf.len())..(start + csize).min(buf.len()))
                    .unwrap_or(&[]);
                let raw: Option<Vec<u8>> = match method {
                    0 => Some(data.to_vec()),
                    8 => {
                        let mut v = Vec::new();
                        flate2::read::DeflateDecoder::new(data)
                            .read_to_end(&mut v)
                            .ok()
                            .map(|_| v)
                    }
                    _ => None,
                };
                if let Some(raw) = raw.filter(|r| looks_text(r)) {
                    text = Some(String::from_utf8_lossy(&raw).into_owned());
                }
            }
        }
        #[allow(clippy::cast_precision_loss)]
        out.push(SupplementEntry {
            path,
            size: size as f64,
            text,
        });
    }
    Ok(out)
}

/// The entries of a supplement folder or zip, or the problem that stops it from being read.
#[allow(clippy::result_large_err)]
pub fn read_supplement(path: &str) -> Result<Vec<SupplementEntry>, Problem> {
    if !std::path::Path::new(path).exists() {
        return Err(unreadable(path, "no such file or folder"));
    }
    let meta = fs::symlink_metadata(path).map_err(|e| unreadable(path, &e.to_string()))?;
    // `lstat` of a symlink to a folder is not a folder; the TypeScript reports it the same way.
    if meta.is_dir() {
        return walk(path).map_err(|e| unreadable(path, &e.0));
    }
    if !meta.is_file() {
        return Err(unreadable(path, "not a folder or a zip file"));
    }
    if meta.len() > MAX_ZIP_BYTES {
        return Err(unreadable(path, "zip file is too large to read"));
    }
    let Some((_, data)) = read_regular(path, Some(MAX_ZIP_BYTES)) else {
        return Err(unreadable(path, "not a folder or a zip file"));
    };
    let Some(data) = data else {
        return Err(unreadable(path, "zip file is too large to read"));
    };
    read_zip(&data).map_err(|e| unreadable(path, &e.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("overfull-sup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir.to_string_lossy().into_owned()
    }

    #[test]
    fn missing_path_is_a_problem() {
        let p = read_supplement("/nonexistent/overfull-supplement").expect_err("no such path");
        assert_eq!(p.rule, "supplement-unreadable");
        assert!(p.message.ends_with("no such file or folder"));
    }

    #[test]
    fn folder_keeps_git_and_reads_text() {
        let dir = temp("walk");
        fs::create_dir_all(format!("{dir}/.git")).expect("git dir");
        fs::write(format!("{dir}/README.md"), "hello").expect("write");
        fs::write(format!("{dir}/data.bin"), [0u8, 1, 2]).expect("write");
        let entries = read_supplement(&dir).expect("readable");
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, [".git/", "README.md", "data.bin"]);
        assert_eq!(entries[1].text.as_deref(), Some("hello"));
        assert_eq!(entries[2].text, None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn not_a_zip_is_a_problem() {
        let dir = temp("zip");
        fs::write(format!("{dir}/x.zip"), "not a zip").expect("write");
        let p = read_supplement(&format!("{dir}/x.zip")).expect_err("not a zip");
        assert!(p.message.contains("not a zip file"));
        let _ = fs::remove_dir_all(dir);
    }
}
