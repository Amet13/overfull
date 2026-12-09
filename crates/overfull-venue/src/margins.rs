//! `text-outside-block`, ported from `margins.ts`: text printed outside the venue's text
//! block, measured on every page of the PDF.

use crate::context::VenueContext;
use crate::jsnum;
use crate::types::VenueProfile;
use overfull_model::{CheckId, Location, Problem, Severity};
use serde_json::{Map, Value, json};

/// Text this far past the block edge (mm) is reported; less is rounding and glyph overhang.
pub const TOLERANCE_MM: f64 = 2.0;

fn number(n: &serde_json::Number) -> f64 {
    n.as_f64().unwrap_or(f64::NAN)
}

/// Problems for every page whose text reaches past the profile's `text_block`.
#[must_use]
pub fn margin_problems(profile: &VenueProfile, ctx: &VenueContext) -> Vec<Problem> {
    let (Some(block), Some(facts)) = (&profile.text_block, ctx.facts) else {
        return Vec::new();
    };
    let block_width = number(&block.width_mm);
    let mut out = Vec::new();
    for page in &facts.pages {
        let Some(bx) = &page.text_box else {
            continue;
        };
        let left = block
            .left_mm
            .as_ref()
            .map_or_else(|| (page.width_mm - block_width) / 2.0, number);
        let right = left + block_width;
        let mut past: Vec<String> = Vec::new();
        let mut edge: Option<&str> = None;
        let over = |mm: f64| jsnum::text(jsnum::round(mm * 10.0) / 10.0);
        if bx.left_mm < left - TOLERANCE_MM {
            past.push(format!(
                "{} mm into the left margin",
                over(left - bx.left_mm)
            ));
            edge = edge.or(Some("left"));
        }
        if bx.right_mm > right + TOLERANCE_MM {
            past.push(format!(
                "{} mm into the right margin",
                over(bx.right_mm - right)
            ));
            edge = edge.or(Some("right"));
        }
        if let (Some(top), Some(height)) = (&block.top_mm, &block.height_mm) {
            let top = number(top);
            let bottom = top + number(height);
            if bx.top_mm < top - TOLERANCE_MM {
                past.push(format!("{} mm into the top margin", over(top - bx.top_mm)));
                edge = edge.or(Some("top"));
            }
            if bx.bottom_mm > bottom + TOLERANCE_MM {
                past.push(format!(
                    "{} mm into the bottom margin",
                    over(bx.bottom_mm - bottom)
                ));
                edge = edge.or(Some("bottom"));
            }
        }
        if past.is_empty() {
            continue;
        }
        let item = edge.and_then(|e| page.text_edges.as_ref().and_then(|m| m.get(e)));
        let mut data = Map::new();
        data.insert("page".into(), json!(page.number));
        data.insert(
            "textBox".into(),
            json!({
                "leftMm": jsnum::value(bx.left_mm),
                "rightMm": jsnum::value(bx.right_mm),
                "topMm": jsnum::value(bx.top_mm),
                "bottomMm": jsnum::value(bx.bottom_mm),
            }),
        );
        data.insert(
            "textBlock".into(),
            serde_json::to_value(block).unwrap_or(Value::Null),
        );
        if let Some(item) = item {
            data.insert(
                "rect".into(),
                Value::Array(
                    item.rect
                        .iter()
                        .map(|v| jsnum::value(jsnum::round(v * 100.0) / 100.0))
                        .collect(),
                ),
            );
        }
        out.push(Problem {
            rule: "text-outside-block".into(),
            check: CheckId::Venue,
            severity: Severity::Warning,
            message: format!(
                "Text on page {} reaches {} (text block {} mm wide for {})",
                page.number,
                past.join(" and "),
                jsnum::text(block_width),
                profile.name
            ),
            location: Some(Location {
                page: Some(page.number),
                ..Location::default()
            }),
            detail: None,
            fix: Some("Find the overfull line, table or figure on that page (`overfull pages` renders it) and make it fit; do not change the margins.".into()),
            related: None,
            evidence: item.map(|i| i.text.clone()),
            data: Some(data),
        });
    }
    out
}
