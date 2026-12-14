//! `commands/pages.ts`: render PDF pages to PNG. The range, resolution and PNG checks are here;
//! the project and PDF layers it needs are not ported yet.

use crate::args::{Opt, int, parse};
use crate::commands::backend::{UNAVAILABLE, note_project};
use crate::config::{load_config, locate_project, require_main};
use crate::data;
use crate::io::{CliError, EXIT_INTERNAL, Io};
use crate::jspath::join;
use crate::safety::inside_root;
use crate::text::is_js_space;
use regex::Regex;
use std::collections::BTreeSet;
use std::io::Read;
use std::sync::OnceLock;

/// Highest `--dpi`: an A4 page is then about 5000 × 7000 pixels.
pub const MAX_DPI: i64 = 600;

/// Parses a page range into sorted unique page numbers, bounded by `max` when given.
pub fn parse_range(spec: &str, max: Option<u64>) -> Result<Vec<u64>, CliError> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        let ws = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";
        Regex::new(&format!("^([0-9]+)?[{ws}]*(-)?[{ws}]*([0-9]+)?$")).expect("static pattern")
    });
    let mut pages = BTreeSet::new();
    for raw in spec.split(',') {
        let part = raw.trim_matches(is_js_space);
        if part.is_empty() {
            continue;
        }
        let bad = || {
            CliError::Usage(format!(
                "Bad page range \"{part}\". Use e.g. 3, 2-5, 1,4,7 or 8-"
            ))
        };
        let m = re.captures(part).ok_or_else(bad)?;
        if m.get(1).is_none() && m.get(3).is_none() {
            return Err(bad());
        }
        let num = |i: usize| {
            m.get(i)
                .map(|x| x.as_str().parse::<f64>().unwrap_or(f64::INFINITY))
        };
        let start = num(1).unwrap_or(1.0);
        let end = if m.get(2).is_some() {
            num(3).unwrap_or_else(|| {
                #[allow(clippy::cast_precision_loss)]
                max.map_or(start, |x| x as f64)
            })
        } else {
            start
        };
        if start < 1.0 || end < start {
            return Err(CliError::Usage(format!(
                "Bad page range \"{part}\": pages start at 1 and ranges go up"
            )));
        }
        #[allow(clippy::cast_precision_loss)]
        if let Some(mx) = max
            && end > mx as f64
        {
            return Err(CliError::Usage(format!(
                "Page {end} does not exist: the PDF has {mx} page{}",
                if mx == 1 { "" } else { "s" }
            )));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        for p in (start as u64)..=(end as u64) {
            pages.insert(p);
        }
    }
    if pages.is_empty() {
        return Err(CliError::Usage(
            "No pages given. Use e.g. `overfull pages 3`".into(),
        ));
    }
    Ok(pages.into_iter().collect())
}

/// Pixel size of a page rendered at `dpi`, from its crop box and rotation in points.
#[must_use]
pub fn expected_pixels(view: [f64; 4], rotate: i64, dpi: f64) -> (u64, u64) {
    let w = (view[2] - view[0]).abs();
    let h = (view[3] - view[1]).abs();
    let (pw, ph) = if rotate % 180 == 0 { (w, h) } else { (h, w) };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (
        (((pw * dpi) / 72.0).ceil()) as u64,
        (((ph * dpi) / 72.0).ceil()) as u64,
    )
}

/// Width and height from a PNG header, or `None` when the file is not a PNG.
#[must_use]
pub fn png_size(file: &str) -> Option<(u32, u32)> {
    let mut head = [0u8; 24];
    std::fs::File::open(file).ok()?.read_exact(&mut head).ok()?;
    if head[..4] != [0x89, 0x50, 0x4e, 0x47] || &head[12..16] != b"IHDR" {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    Some((be(16), be(20)))
}

/// Why a rendered PNG is not usable (missing, not a PNG, or far from the expected size).
#[must_use]
pub fn bad_render(file: &str, expected: (u64, u64)) -> Option<String> {
    let Some((w, h)) = png_size(file) else {
        return Some("no PNG was written".into());
    };
    #[allow(clippy::cast_precision_loss)]
    let off =
        |got: u32, want: u64| (f64::from(got) - want as f64).abs() > (2f64).max(want as f64 * 0.05);
    if off(w, expected.0) || off(h, expected.1) {
        return Some(format!(
            "the image is {w}×{h} pixels, expected about {}×{}",
            expected.0, expected.1
        ));
    }
    None
}

pub fn pages_command(args: &[String], io: &Io) -> Result<i32, CliError> {
    let p = parse(
        args,
        &[
            Opt::string("pdf"),
            Opt::string("main"),
            Opt::string("out"),
            Opt::string("dpi"),
            Opt::flag("json"),
            Opt::string("config"),
        ],
        "pages",
    )?;
    if p.flag("help") {
        io.out(data::cli().help("pages").unwrap_or_default());
        return Ok(0);
    }
    let spec = p.positionals.join(",");
    if spec.is_empty() {
        return Err(CliError::Usage(
            "Give a page range: `overfull pages 3` or `overfull pages 2-5`".into(),
        ));
    }
    let dpi = int(p.str("dpi"), "dpi")?.unwrap_or(110);
    if dpi > MAX_DPI {
        return Err(CliError::Usage(format!(
            "--dpi must be at most {MAX_DPI}, got {dpi}"
        )));
    }
    // Run from a subfolder, the project is the folder of the nearest overfull.yml above.
    let location = locate_project(&io.cwd, p.str("config"));
    note_project(io, &location);
    let main_arg = p.str("main").filter(|m| !m.is_empty());
    let config = load_config(
        &location.root,
        p.str("config"),
        &io.env,
        main_arg.map(|m| location.rebase(m)).as_deref(),
    )?;
    let pdf_arg = p.str("pdf").filter(|m| !m.is_empty());
    if pdf_arg.is_none() {
        require_main(&config)?;
    }
    let pdf_rel = match pdf_arg {
        Some(a) => location.rebase(a),
        None => join(&config.build.out_dir, &format!("{}.pdf", config.jobname)).replace('\\', "/"),
    };
    // Like `check --pdf`: only a PDF inside the project is read.
    let pdf_at_root = inside_root(&config.root, &pdf_rel, "PDF")?;
    if !std::path::Path::new(&pdf_at_root).exists() {
        return Err(CliError::Usage(match pdf_arg {
            Some(a) => format!("{a} not found."),
            None => format!("{pdf_rel} not found. Build first (`overfull build`) or pass --pdf."),
        }));
    }
    // Counting the pages needs a PDF reader, which is not ported yet.
    io.err(&format!("overfull pages: {UNAVAILABLE}\n"));
    Ok(EXIT_INTERNAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("3", None).unwrap(), [3]);
        assert_eq!(parse_range("2-4,1, 7", None).unwrap(), [1, 2, 3, 4, 7]);
        assert_eq!(parse_range("8-", Some(10)).unwrap(), [8, 9, 10]);
        assert_eq!(parse_range("5 7", None).unwrap(), [5]);
        assert!(parse_range("0", None).is_err());
        assert!(parse_range("4-2", None).is_err());
        assert!(parse_range("x", None).is_err());
        assert!(parse_range(",", None).is_err());
        assert_eq!(
            parse_range("11", Some(10)).unwrap_err(),
            CliError::Usage("Page 11 does not exist: the PDF has 10 pages".into())
        );
    }

    #[test]
    fn pixels() {
        assert_eq!(
            expected_pixels([0.0, 0.0, 595.0, 842.0], 0, 72.0),
            (595, 842)
        );
        assert_eq!(
            expected_pixels([0.0, 0.0, 595.0, 842.0], 90, 72.0),
            (842, 595)
        );
    }
}
