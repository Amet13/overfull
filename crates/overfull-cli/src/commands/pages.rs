//! `commands/pages.ts`: render PDF pages to PNG with pdftoppm (or Docker).

use crate::args::{Opt, int, parse};
use crate::commands::backend::note_project;
use crate::config::{load_config, locate_project, require_main};
use crate::data;
use crate::io::json_out;
use crate::io::{CliError, Io};
use crate::jspath::{join, relative};
use crate::safety::{inside_root, inside_root_for_write};
use crate::text::is_js_space;
use crate::text::js_trim;
use crate::tools::{RunOptions, WhichOptions, docker_available, docker_run_args, run, which};
use overfull_pdf::extract_pdf_facts;
use regex::Regex;
use serde_json::{Map, Value};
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
    let rebased = main_arg.map(|m| location.rebase(m));
    let config = load_config(&location.root, p.str("config"), &io.env, rebased.as_deref())?;
    let pdf_arg = p.str("pdf").filter(|m| !m.is_empty());
    if pdf_arg.is_none() {
        require_main(&config)?;
    }
    let pdf_rel = pdf_arg.map_or_else(
        || join(&config.build.out_dir, &format!("{}.pdf", config.jobname)).replace('\\', "/"),
        |a| location.rebase(a),
    );
    // Like `check --pdf`: only a PDF inside the project is read.
    let pdf_at_root = inside_root(&config.root, &pdf_rel, "PDF")?;
    if !std::path::Path::new(&pdf_at_root).exists() {
        return Err(CliError::Usage(match pdf_arg {
            Some(a) => format!("{a} not found."),
            None => format!("{pdf_rel} not found. Build first (`overfull build`) or pass --pdf."),
        }));
    }
    let data = std::fs::read(&pdf_at_root).map_err(|e| CliError::Internal(e.to_string()))?;
    let facts = extract_pdf_facts(&data).map_err(|e| CliError::Internal(e.0))?;
    let nums = parse_range(&spec, Some(u64::from(facts.page_count)))?;
    #[allow(clippy::cast_precision_loss)]
    let dpi_f = dpi as f64;
    let mut plan: Vec<(u64, (u64, u64))> = Vec::new();
    for n in nums {
        let page = facts
            .pages
            .get(usize::try_from(n - 1).unwrap_or(usize::MAX));
        let (w, h) = page.map_or((0.0, 0.0), |q| (q.width_mm, q.height_mm));
        plan.push((
            n,
            expected_pixels([0.0, 0.0, w / MM_PER_PT, h / MM_PER_PT], 0, dpi_f),
        ));
    }
    let out_dir = inside_root_for_write(
        &config.root,
        &p.str("out")
            .filter(|o| !o.is_empty())
            .map_or_else(|| ".overfull/pages".to_string(), |o| location.rebase(o)),
        "Output directory",
    )?;
    std::fs::create_dir_all(&out_dir).map_err(|e| CliError::Internal(e.to_string()))?;

    let local = which("pdftoppm", &io.env, WhichOptions::default()).is_some();
    if !local && !docker_available(&io.env) {
        return Err(CliError::Usage(
            "pdftoppm not found and Docker is not running. Install poppler (`brew install poppler` / `apt install poppler-utils`) or start Docker.".into(),
        ));
    }
    let json = p.flag("json");
    let mut written: Vec<(u64, String)> = Vec::new();
    for (page, size) in plan {
        let prefix = join(&out_dir, &format!("page-{page}"));
        let tail = |pdf: &str, out: &str| -> Vec<String> {
            [
                "-png",
                "-r",
                &dpi.to_string(),
                "-f",
                &page.to_string(),
                "-l",
                &page.to_string(),
                "-singlefile",
                pdf,
                out,
            ]
            .iter()
            .map(|s| (*s).to_string())
            .collect()
        };
        let r = if local {
            run(
                "pdftoppm",
                &tail(&pdf_at_root, &prefix),
                RunOptions::default(),
            )
        } else {
            let in_root = |abs: &str| relative(&config.root, abs);
            if in_root(&out_dir).starts_with("..") || in_root(&pdf_at_root).starts_with("..") {
                return Err(CliError::Usage(
                    "With Docker, the PDF must be inside the project directory.".into(),
                ));
            }
            let mut cmd = vec!["pdftoppm".to_string()];
            cmd.extend(tail(&in_root(&pdf_at_root), &in_root(&prefix)));
            run(
                "docker",
                &docker_run_args(&config.build.image, &config.root, &cmd, None, &[]),
                RunOptions::default(),
            )
        };
        let bad = if r.code == 0 {
            bad_render(&format!("{prefix}.png"), size)
        } else {
            None
        };
        if r.code != 0 || bad.is_some() {
            let message = match bad {
                Some(b) => format!("Could not render page {page}: {b}."),
                None => format!(
                    "{}\nCould not render page {page}.",
                    js_trim(r.error.as_deref().unwrap_or(&r.stderr))
                ),
            };
            if json {
                let mut e = Map::new();
                e.insert("code".into(), "render-failed".into());
                e.insert("message".into(), message.into());
                e.insert("page".into(), page.into());
                let mut m = Map::new();
                m.insert("error".into(), Value::Object(e));
                io.out(&json_out(m));
            } else {
                io.err(&format!("{message}\n"));
            }
            return Ok(1);
        }
        let png = format!("{prefix}.png");
        let rel = relative(&io.cwd, &png);
        written.push((page, if rel.is_empty() { png } else { rel }));
    }
    if json {
        let mut m = Map::new();
        m.insert(
            "pages".into(),
            Value::Array(
                written
                    .iter()
                    .map(|(page, file)| serde_json::json!({"page": page, "file": file}))
                    .collect(),
            ),
        );
        io.out(&json_out(m));
    } else {
        io.out(&format!(
            "{}\n",
            written
                .iter()
                .map(|w| w.1.clone())
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    Ok(0)
}

const MM_PER_PT: f64 = 25.4 / 72.0;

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
