//! `supplement.ts`: reads a supplement folder or zip into the entries the supplement rules
//! (`overfull-pack`) look at.

use flate2::read::DeflateDecoder;
use overfull_model::{CheckId, Problem, Severity};
use overfull_pack::SupplementEntry;
use regex::Regex;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

const MAX_ENTRIES: usize = 20_000;
const MAX_TEXT_BYTES: u64 = 200_000;
const MAX_ZIP_BYTES: u64 = 2_000_000_000;

static TEXT_EXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\.(?:(?i-u:py|ipynb|md|markdown|txt|rst|cfg|ini|toml|ya?ml|json|sh|bash|r|jl|m|c|cc|cpp|h|hpp|cu|java|js|ts|rs|go|tex|bib|csv|tsv|html|xml|bat|ps1))$|(?:^|/)(?i-u:readme|license|makefile|dockerfile|requirements\.txt)[^/]*$",
    )
    .expect("static pattern")
});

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

/// A regular file's bytes (read through one handle), or just its size when it is over
/// `max_bytes`; `None` for anything that is not a regular file. `max_bytes` `None` means no
/// bytes are wanted (the size only).
fn read_regular(path: &str, max_bytes: Option<u64>) -> Option<(u64, Option<Vec<u8>>)> {
    let mut f = fs::File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let size = meta.len();
    match max_bytes {
        Some(max) if size <= max => {
            let mut data = Vec::new();
            f.read_to_end(&mut data).ok()?;
            Some((size, Some(data)))
        }
        _ => Some((size, None)),
    }
}

fn looks_text(buf: &[u8]) -> bool {
    !buf[..buf.len().min(4096)].contains(&0)
}

fn walk(root: &str) -> Result<Vec<SupplementEntry>, String> {
    let mut out = Vec::new();
    visit(root, "", &mut out)?;
    Ok(out)
}

fn visit(dir: &str, rel: &str, out: &mut Vec<SupplementEntry>) -> Result<(), String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    for name in names {
        if out.len() >= MAX_ENTRIES {
            return Err(format!("more than {MAX_ENTRIES} files"));
        }
        let full = format!("{dir}/{name}");
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let st = fs::symlink_metadata(&full).map_err(|e| e.to_string())?;
        if st.file_type().is_symlink() {
            continue;
        }
        if st.is_dir() {
            // A folder entry keeps `.git` and caches visible to the rules without reading inside them.
            if [".git", ".hg", ".svn", "node_modules", ".venv"].contains(&name.as_str()) {
                out.push(SupplementEntry {
                    path: format!("{path}/"),
                    size: 0.0,
                    text: None,
                });
                continue;
            }
            visit(&full, &path, out)?;
        } else if st.is_file() {
            let want = TEXT_EXT.is_match(&path).then_some(MAX_TEXT_BYTES);
            let Some((size, data)) = read_regular(&full, want) else {
                continue;
            };
            let text = data
                .filter(|d| looks_text(d))
                .map(|d| String::from_utf8_lossy(&d).into_owned());
            out.push(SupplementEntry {
                path,
                size: size as f64,
                text,
            });
        }
    }
    Ok(())
}

fn range_error(buf: &[u8], offset: usize, width: usize) -> String {
    if buf.len() < width {
        "Attempt to access memory outside buffer bounds".into()
    } else {
        format!(
            "The value of \"offset\" is out of range. It must be >= 0 and <= {}. Received {offset}",
            buf.len() - width
        )
    }
}

fn u16_at(buf: &[u8], o: usize) -> Result<u16, String> {
    buf.get(o..o + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| range_error(buf, o, 2))
}

fn u32_at(buf: &[u8], o: usize) -> Result<u32, String> {
    buf.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| range_error(buf, o, 4))
}

/// The text of one zip entry, when it is a stored or deflated text file; `None` for anything else
/// (an entry that cannot be read is simply not scanned).
fn entry_text(buf: &[u8], local: usize, method: u16, csize: usize) -> Option<String> {
    let start = local
        + 30
        + usize::from(u16_at(buf, local + 26).ok()?)
        + usize::from(u16_at(buf, local + 28).ok()?);
    let end = (start + csize).min(buf.len());
    let data = buf.get(start.min(buf.len())..end)?;
    let raw: Vec<u8> = match method {
        0 => data.to_vec(),
        8 => {
            let mut out = Vec::new();
            DeflateDecoder::new(data).read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    looks_text(&raw).then(|| String::from_utf8_lossy(&raw).into_owned())
}

/// Entries of a zip, from its central directory. Stored and deflated entries only.
pub fn read_zip(buf: &[u8]) -> Result<Vec<SupplementEntry>, String> {
    let mut eocd: Option<usize> = None;
    if buf.len() >= 22 {
        let low = (buf.len() - 22).saturating_sub(65_535);
        let mut i = buf.len() - 22;
        loop {
            if u32_at(buf, i)? == 0x0605_4b50 {
                eocd = Some(i);
                break;
            }
            if i == low {
                break;
            }
            i -= 1;
        }
    }
    let Some(eocd) = eocd else {
        return Err("not a zip file (no end-of-archive record)".into());
    };
    let count = u16_at(buf, eocd + 10)?;
    let mut p = u32_at(buf, eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if p + 46 > buf.len() || u32_at(buf, p)? != 0x0201_4b50 {
            return Err("damaged zip (bad central directory)".into());
        }
        let method = u16_at(buf, p + 10)?;
        let csize = u32_at(buf, p + 20)? as usize;
        let size = u32_at(buf, p + 24)?;
        let nlen = usize::from(u16_at(buf, p + 28)?);
        let xlen = usize::from(u16_at(buf, p + 30)?);
        let clen = usize::from(u16_at(buf, p + 32)?);
        let local = u32_at(buf, p + 42)? as usize;
        let name_end = (p + 46 + nlen).min(buf.len());
        let path =
            String::from_utf8_lossy(&buf[(p + 46).min(name_end)..name_end]).replace('\\', "/");
        p += 46 + nlen + xlen + clen;
        if out.len() >= MAX_ENTRIES {
            return Err(format!("more than {MAX_ENTRIES} files"));
        }
        let text = if !path.ends_with('/')
            && u64::from(size) <= MAX_TEXT_BYTES
            && TEXT_EXT.is_match(&path)
        {
            entry_text(buf, local, method, csize)
        } else {
            None
        };
        out.push(SupplementEntry {
            path,
            size: f64::from(size),
            text,
        });
    }
    Ok(out)
}

/// The entries of a supplement folder or zip, or the problem that stops it from being read.
pub fn read_supplement(path: &str) -> Result<Vec<SupplementEntry>, Box<Problem>> {
    let bad = |why: &str| Box::new(unreadable(path, why));
    if !Path::new(path).exists() {
        return Err(bad("no such file or folder"));
    }
    let st = fs::symlink_metadata(path).map_err(|e| bad(&e.to_string()))?;
    if st.is_dir() {
        return walk(path).map_err(|e| bad(&e));
    }
    if !st.is_file() {
        return Err(bad("not a folder or a zip file"));
    }
    if st.len() > MAX_ZIP_BYTES {
        return Err(bad("zip file is too large to read"));
    }
    let Some((_, data)) = read_regular(path, Some(MAX_ZIP_BYTES)) else {
        return Err(bad("not a folder or a zip file"));
    };
    let Some(data) = data else {
        return Err(bad("zip file is too large to read"));
    };
    read_zip(&data).map_err(|e| bad(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip with one stored entry `a.py` holding `print(1)`.
    fn stored_zip() -> Vec<u8> {
        let name = b"a.py";
        let data = b"print(1)";
        let mut z = Vec::new();
        z.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        z.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(name);
        z.extend_from_slice(data);
        let cd = z.len() as u32;
        z.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        z.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(data.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&[0; 12]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(name);
        let size = z.len() as u32 - cd;
        z.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        z.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
        z.extend_from_slice(&size.to_le_bytes());
        z.extend_from_slice(&cd.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z
    }

    #[test]
    fn reads_a_stored_entry() {
        let e = read_zip(&stored_zip()).expect("zip");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].path, "a.py");
        assert_eq!(e[0].text.as_deref(), Some("print(1)"));
    }

    #[test]
    fn rejects_other_data() {
        assert_eq!(
            read_zip(b"nope").unwrap_err(),
            "not a zip file (no end-of-archive record)"
        );
        let mut z = stored_zip();
        let n = z.len();
        z[n - 6] = 9;
        assert!(read_zip(&z).unwrap_err().starts_with("damaged zip"));
    }
}
