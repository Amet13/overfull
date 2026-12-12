//! The `type3-font` check, ported from `pdf/type3.ts`.

use crate::js::WS;
use crate::types::PdfFacts;
use overfull_model::{CheckId, Problem, RuleInfo, Severity};
use regex::Regex;
use serde_json::{Map, json};
use std::sync::LazyLock;

static TYPE3: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("^[tT][yY][pP][eE][{WS}]*3$")).expect("pattern"));

/// The rule of this check, for `overfull explain`.
#[must_use]
pub fn type3_rules() -> Vec<RuleInfo> {
    vec![RuleInfo {
        id: "type3-font".into(),
        check: CheckId::Output,
        severity: Severity::Warning,
        title: "Type 3 font in the PDF".into(),
        summary: "The PDF contains a Type 3 (bitmap or procedural) font. Camera-ready portals such as IEEE PDF eXpress and several ML venues reject or warn about Type 3 fonts, and they render poorly on screen. They almost always come from figures: matplotlib, dvips or old EPS exports.".into(),
        fix: "In matplotlib set `plt.rcParams[\"pdf.fonttype\"] = 42` (and `\"ps.fonttype\"`) and re-export the figure; for other tools export PDF with fonts embedded as TrueType/Type 1 or convert text to outlines. Rebuild and run `pdffonts main.pdf` to confirm no `Type 3` remains.".into(),
        corpus: None,
    }]
}

/// One `type3-font` problem when `pdffonts` (`facts.fonts`) lists Type 3 fonts.
/// Silent when the fonts were not measured.
#[must_use]
pub fn type3_font_problems(facts: &PdfFacts) -> Vec<Problem> {
    let mut names: Vec<&str> = Vec::new();
    for f in facts
        .fonts
        .iter()
        .flatten()
        .filter(|f| TYPE3.is_match(&f.kind))
    {
        let name = if f.name.is_empty() {
            "(unnamed)"
        } else {
            &f.name
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    let shown = names.iter().take(5).copied().collect::<Vec<_>>().join(", ")
        + if names.len() > 5 { ", …" } else { "" };
    let count = if names.len() == 1 {
        "1 Type 3 font".to_string()
    } else {
        format!("{} Type 3 fonts", names.len())
    };
    let mut data = Map::new();
    data.insert("fonts".into(), json!(names));
    vec![Problem {
        rule: "type3-font".into(),
        check: CheckId::Output,
        severity: Severity::Warning,
        message: format!("{count}: {shown}"),
        location: None,
        detail: Some("Type 3 fonts usually come from figures exported by matplotlib (default), dvips or old EPS tools. Portals such as IEEE PDF eXpress and ACM reject or warn about them.".into()),
        fix: Some("In matplotlib: `plt.rcParams[\"pdf.fonttype\"] = 42`, then re-export the figure. Otherwise export with fonts embedded or as outlines. Check with `pdffonts main.pdf`.".into()),
        related: None,
        evidence: None,
        data: Some(data),
    }]
}
