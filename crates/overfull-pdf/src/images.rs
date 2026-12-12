//! The `low-resolution-image` check and the `pdfimages -list` parser, ported from
//! `pdf/images.ts`, and the measured problems that join it with `type3-font` and
//! `figure-text-too-small`.
//!
//! The columns are JavaScript numbers (`Number(token)`), so a page or size such as `0x10` or
//! `1e3` parses as in the TypeScript. A location page that is not a whole number cannot be
//! held by `Location::page` (`u32`) and is clamped; `pdfimages` never prints one.

use crate::js::{WS, num_text, num_value, round, split_lines, to_number, tokens};
use crate::small_text::small_text_problems;
use crate::type3::type3_font_problems;
use crate::types::{PdfFacts, PdfImage};
use overfull_model::{CheckId, Location, Problem, RuleInfo, Severity};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::cmp::Ordering;
use std::sync::LazyLock;

/// The rule of this check, for `overfull explain`.
#[must_use]
pub fn image_rules() -> Vec<RuleInfo> {
    vec![RuleInfo {
        id: "low-resolution-image".into(),
        check: CheckId::Output,
        severity: Severity::Warning,
        title: "Raster figure at low resolution".into(),
        summary: "A raster image in the PDF prints at fewer than 150 pixels per inch (its effective resolution on the page). Camera-ready portals and print proofs show it blurry, and some ask for 300 dpi. Screenshots and plots saved as small PNG or JPEG files and scaled up to the column width are the usual cause.".into(),
        fix: "Export the figure again at a higher resolution (for matplotlib, `fig.savefig(\"fig.pdf\")` keeps plots as vectors; for a bitmap use `dpi=300`), or include a vector PDF. Check with `pdfimages -list main.pdf`, where `x-ppi` and `y-ppi` are the effective resolution.".into(),
        corpus: None,
    }]
}

static SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^-{{4,}}(?:[{WS}]+-+)*[{WS}]*$")).expect("pattern"));

/// Parses `pdfimages -list` output (poppler): one row per image with the page, kind, pixel
/// size and effective resolution. Rows that do not parse are skipped.
#[must_use]
pub fn parse_pdfimages(text: &str) -> Vec<PdfImage> {
    let lines = split_lines(text);
    let Some(sep) = lines.iter().position(|l| SEPARATOR.is_match(l)) else {
        return Vec::new();
    };
    let mut images = Vec::new();
    for line in &lines[sep + 1..] {
        let t = tokens(line);
        // page num type width height color comp bpc enc interp object ID x-ppi y-ppi size ratio
        if t.len() < 16 {
            continue;
        }
        let page = to_number(t[0]);
        let width = to_number(t[3]);
        let height = to_number(t[4]);
        let x_ppi = to_number(t[12]);
        let y_ppi = to_number(t[13]);
        if ![page, width, height, x_ppi, y_ppi]
            .iter()
            .all(|n| n.is_finite())
        {
            continue;
        }
        images.push(PdfImage {
            page,
            kind: t[2].to_string(),
            width,
            height,
            x_ppi,
            y_ppi,
        });
    }
    images
}

/// `figures.severity` of a profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FigureSeverity {
    #[default]
    #[serde(rename = "warn")]
    Warn,
    Error,
    Off,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageOptions {
    /// Effective resolution below which an image is reported. Default 150.
    #[serde(default)]
    pub min_dpi: Option<f64>,
    /// Text size in points below which text is reported (`figure-text-too-small`). Default 5.
    #[serde(default)]
    pub min_text_pt: Option<f64>,
    /// `error` makes both problems errors; `off` drops them. Default `warn`.
    #[serde(default)]
    pub severity: Option<FigureSeverity>,
}

/// Images with fewer pixels than this (icons, rules, logos) are not worth reporting.
const MIN_PIXELS: f64 = 10_000.0;

fn page_location(page: f64) -> Location {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let page = page.clamp(0.0, f64::from(u32::MAX)) as u32;
    Location {
        page: Some(page),
        ..Location::default()
    }
}

/// One `low-resolution-image` problem when raster figures print below `min_dpi`.
/// Silent when the images were not measured. Masks and soft masks inherit their
/// parent's size and are ignored.
#[must_use]
pub fn low_resolution_image_problems(facts: &PdfFacts, opts: &ImageOptions) -> Vec<Problem> {
    let min_dpi = opts.min_dpi.unwrap_or(150.0);
    let mut low: Vec<(f64, &PdfImage)> = facts
        .images
        .iter()
        .flatten()
        .filter(|i| i.kind == "image" && i.width * i.height >= MIN_PIXELS)
        .map(|i| (i.x_ppi.min(i.y_ppi), i))
        .filter(|(dpi, _)| *dpi < min_dpi)
        .collect();
    if low.is_empty() {
        return Vec::new();
    }
    low.sort_by(|a, b| {
        let d = a.0 - b.0;
        if d == 0.0 || d.is_nan() {
            a.1.page.partial_cmp(&b.1.page).unwrap_or(Ordering::Equal)
        } else if d < 0.0 {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    });
    let (dpi, worst) = low[0];
    let mut pages: Vec<f64> = Vec::new();
    for (_, i) in &low {
        if !pages.contains(&i.page) {
            pages.push(i.page);
        }
    }
    pages.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let shown = pages
        .iter()
        .take(8)
        .map(|p| num_text(*p))
        .collect::<Vec<_>>()
        .join(", ")
        + if pages.len() > 8 { ", …" } else { "" };
    let count = if low.len() == 1 {
        "1 image".to_string()
    } else {
        format!("{} images", low.len())
    };
    let mut data = Map::new();
    data.insert("minDpi".into(), num_value(min_dpi));
    data.insert(
        "pages".into(),
        Value::Array(pages.iter().map(|p| num_value(*p)).collect()),
    );
    data.insert("lowestDpi".into(), json!(num_value(round(dpi))));
    vec![Problem {
        rule: "low-resolution-image".into(),
        check: CheckId::Output,
        severity: Severity::Warning,
        location: Some(page_location(worst.page)),
        message: format!(
            "{count} below {} dpi (lowest: {} dpi, {}×{} px, page {})",
            num_text(min_dpi),
            num_text(round(dpi)),
            num_text(worst.width),
            num_text(worst.height),
            num_text(worst.page)
        ),
        detail: Some(format!("Pages {shown}. Raster figures at this resolution print blurry; camera-ready portals often ask for 300 dpi.")),
        fix: Some("Re-export the figure at a higher resolution or as a vector PDF (matplotlib: `savefig(\"fig.pdf\")`, or `dpi=300` for a bitmap). Check with `pdfimages -list main.pdf`.".into()),
        related: None,
        evidence: None,
        data: Some(data),
    }]
}

/// Problems from the tools run beside pdf.js (`pdffonts`, `pdfimages`): Type 3 fonts,
/// low-resolution images and tiny text.
#[must_use]
pub fn measured_pdf_problems(facts: &PdfFacts, opts: &ImageOptions) -> Vec<Problem> {
    let mode = opts.severity.unwrap_or_default();
    let mut out = type3_font_problems(facts);
    if mode != FigureSeverity::Off {
        let mut figures = low_resolution_image_problems(facts, opts);
        figures.extend(small_text_problems(facts, opts.min_text_pt));
        for mut p in figures {
            if mode == FigureSeverity::Error {
                p.severity = Severity::Error;
            }
            out.push(p);
        }
    }
    out
}
