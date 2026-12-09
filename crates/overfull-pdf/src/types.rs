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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdfua: Option<u32>,
}
