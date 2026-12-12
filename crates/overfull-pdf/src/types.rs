//! Facts extracted from a PDF, ported from `pdf/types.ts`. The serde names are the
//! TypeScript ones (camel case), so a facts object round-trips as JSON.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextBox {
    pub left_mm: f64,
    pub right_mm: f64,
    pub top_mm: f64,
    pub bottom_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdfTextItem {
    pub text: String,
    pub rect: [f64; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPage {
    /// 1-based page number.
    pub number: u32,
    /// Page text, items joined in content order, lines separated by `\n`.
    pub text: String,
    pub width_mm: f64,
    pub height_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_box: Option<TextBox>,
    /// The item that sets each edge of `text_box` (keys `left`, `right`, `top`, `bottom`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_edges: Option<std::collections::BTreeMap<String, PdfTextItem>>,
    /// Text items set below 7 pt, smallest first, for `figure-text-too-small`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_text: Option<Vec<SmallTextItem>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmallTextItem {
    pub size_pt: f64,
    pub text: String,
}

/// One row of `pdfimages -list`. The numbers are JavaScript numbers, so they stay `f64`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfImage {
    pub page: f64,
    /// `pdfimages` kind: image, mask, smask or stencil.
    pub kind: String,
    pub width: f64,
    pub height: f64,
    pub x_ppi: f64,
    pub y_ppi: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdfFigure {
    pub page: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfFont {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub embedded: bool,
    pub subset: bool,
    pub unicode: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_version: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfXmp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creators: Option<Vec<String>>,
    /// `pdfuaid:part` (1 or 2) when the file claims PDF/UA.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdfua_part: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfFacts {
    pub page_count: u32,
    pub pages: Vec<PdfPage>,
    pub info: PdfInfo,
    pub xmp: PdfXmp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub tagged: bool,
    pub has_struct_tree: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_doc_title: Option<bool>,
    pub figures: Vec<PdfFigure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fonts: Option<Vec<PdfFont>>,
    /// Filled from `pdfimages -list`; absent when not measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<PdfImage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdfua: Option<u32>,
}

/// A JavaScript number: integral values print as integers, non-finite ones as `null`
/// (what `JSON.stringify` does), so a count round-trips with the TypeScript.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct JsNumber(pub f64);

impl JsNumber {
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

impl Serialize for JsNumber {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let n = self.0;
        if !n.is_finite() {
            s.serialize_none()
        } else if n.fract() == 0.0 && n.abs() < 9.0e15 {
            #[allow(clippy::cast_possible_truncation)]
            s.serialize_i64(n as i64)
        } else {
            s.serialize_f64(n)
        }
    }
}

impl<'de> Deserialize<'de> for JsNumber {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        f64::deserialize(d).map(JsNumber)
    }
}

/// One failed veraPDF rule, ported from `VeraPdfFailure`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VeraPdfFailure {
    pub specification: String,
    pub clause: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_number: Option<JsNumber>,
    pub description: String,
    pub failed_checks: JsNumber,
    /// A few failing object contexts, for evidence.
    pub contexts: Vec<String>,
    /// 1-based pages named by the failing contexts, sorted, unique.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<Vec<JsNumber>>,
}

/// A parsed veraPDF validation report, ported from `VeraPdfResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VeraPdfResult {
    pub compliant: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed_rules: Option<JsNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_rules: Option<JsNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_checks: Option<JsNumber>,
    pub failures: Vec<VeraPdfFailure>,
    /// Set when veraPDF could not validate the file (parse error, crash).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
