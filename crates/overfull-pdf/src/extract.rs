//! Facts from a PDF file, ported from `pdf/extract.ts` (which uses pdf.js).
//!
//! The parser is the pure-Rust `pdf_oxide` crate (MIT or Apache-2.0). It gives text spans
//! with font size and position, the XMP packet, the mark info and the object graph. The
//! rest (page boxes, the information dictionary, the structure tree with `Alt` text, the
//! viewer preferences) is read from the object graph, because `pdf_oxide` either hides it
//! or reads it differently from pdf.js. The deviations from pdf.js are listed in
//! `docs/design/rust-rewrite.md` (section "PDF fact extraction").

#![allow(clippy::cast_precision_loss, clippy::doc_markdown)]

use crate::js;
use crate::types::{
    PdfFacts, PdfFigure, PdfInfo, PdfPage, PdfTextItem, PdfXmp, SmallTextItem, TextBox,
};
use pdf_oxide::PdfDocument;
use pdf_oxide::extractors::xmp::XmpExtractor;
use pdf_oxide::object::{Object, ObjectRef};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const PT_TO_MM: f64 = 25.4 / 72.0;
/// Items closer than this (points) on one baseline are one line; a column gap is wider.
const WORD_GAP_PT: f64 = 6.0;
/// Text items below this size are recorded for `figure-text-too-small`.
const SMALL_TEXT_PT: f64 = 7.0;
const SMALL_TEXT_PER_PAGE: usize = 20;
/// Guards against cyclic page trees and structure trees.
const MAX_DEPTH: usize = 64;

/// Why the facts of a PDF could not be read.
#[derive(Debug)]
pub struct ExtractError(pub String);

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot read the PDF: {}", self.0)
    }
}

impl std::error::Error for ExtractError {}

fn err<E: std::fmt::Display>(e: E) -> ExtractError {
    ExtractError(e.to_string())
}

/// JavaScript `Math.round` (halves go up), applied to tenths.
fn tenth(v: f64) -> f64 {
    (v * 10.0 + 0.5).floor() / 10.0
}

type Dict = HashMap<String, Object>;

/// The object behind a reference (references nest at most a few levels in valid files).
fn resolve(doc: &PdfDocument, obj: &Object) -> Object {
    let mut cur = obj.clone();
    for _ in 0..8 {
        match cur.as_reference() {
            Some(r) => match doc.load_object(r) {
                Ok(next) => cur = next,
                Err(_) => return Object::Null,
            },
            None => return cur,
        }
    }
    Object::Null
}

fn dict_of(obj: &Object) -> Option<&Dict> {
    match obj {
        Object::Dictionary(d) | Object::Stream { dict: d, .. } => Some(d),
        _ => None,
    }
}

fn get(doc: &PdfDocument, d: &Dict, key: &str) -> Object {
    d.get(key).map_or(Object::Null, |o| resolve(doc, o))
}

fn number(obj: &Object) -> Option<f64> {
    match obj {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r),
        _ => None,
    }
}

/// PDFDocEncoding differs from Latin-1 in these code points.
fn pdf_doc_char(b: u8) -> char {
    match b {
        0x18 => '\u{02d8}',
        0x19 => '\u{02c7}',
        0x1a => '\u{02c6}',
        0x1b => '\u{02d9}',
        0x1c => '\u{02dd}',
        0x1d => '\u{02db}',
        0x1e => '\u{02da}',
        0x1f => '\u{02dc}',
        0x80 => '\u{2022}',
        0x81 => '\u{2020}',
        0x82 => '\u{2021}',
        0x83 => '\u{2026}',
        0x84 => '\u{2014}',
        0x85 => '\u{2013}',
        0x86 => '\u{0192}',
        0x87 => '\u{2044}',
        0x88 => '\u{2039}',
        0x89 => '\u{203a}',
        0x8a => '\u{2212}',
        0x8b => '\u{2030}',
        0x8c => '\u{201e}',
        0x8d => '\u{201c}',
        0x8e => '\u{201d}',
        0x8f => '\u{2018}',
        0x90 => '\u{2019}',
        0x91 => '\u{201a}',
        0x92 => '\u{2122}',
        0x93 => '\u{fb01}',
        0x94 => '\u{fb02}',
        0x95 => '\u{0141}',
        0x96 => '\u{0152}',
        0x97 => '\u{0160}',
        0x98 => '\u{0178}',
        0x99 => '\u{017d}',
        0x9a => '\u{0131}',
        0x9b => '\u{0142}',
        0x9c => '\u{0153}',
        0x9d => '\u{0161}',
        0x9e => '\u{017e}',
        0xa0 => '\u{20ac}',
        _ => b as char,
    }
}

/// A PDF text string (UTF-16 with a byte order mark, UTF-8 with one, else PDFDocEncoding).
#[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
fn text_string(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    bytes.iter().map(|&b| pdf_doc_char(b)).collect()
}

/// A string value, trimmed; `None` when empty or not a string (`str()` of the TypeScript).
fn str_of(obj: &Object) -> Option<String> {
    let text = match obj {
        Object::String(b) => text_string(b),
        _ => return None,
    };
    let t = js::trim(&text);
    (!t.is_empty()).then(|| t.to_string())
}

fn non_empty(s: &str) -> Option<String> {
    let t = js::trim(s);
    (!t.is_empty()).then(|| t.to_string())
}

/// One page of the page tree with the attributes it inherits.
struct PageNode {
    id: Option<ObjectRef>,
    dict: Dict,
    media_box: Option<[f64; 4]>,
    crop_box: Option<[f64; 4]>,
    rotate: i64,
}

fn rect_of(doc: &PdfDocument, obj: &Object) -> Option<[f64; 4]> {
    let arr = obj.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    let mut out = [0.0; 4];
    for (slot, item) in out.iter_mut().zip(arr) {
        *slot = number(&resolve(doc, item))?;
    }
    Some([
        out[0].min(out[2]),
        out[1].min(out[3]),
        out[0].max(out[2]),
        out[1].max(out[3]),
    ])
}

#[derive(Clone, Copy, Default)]
struct Inherited {
    media_box: Option<[f64; 4]>,
    crop_box: Option<[f64; 4]>,
    rotate: Option<i64>,
}

fn walk_pages(
    doc: &PdfDocument,
    node: &Object,
    id: Option<ObjectRef>,
    inherited: Inherited,
    depth: usize,
    out: &mut Vec<PageNode>,
    seen: &mut BTreeSet<u32>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let Some(dict) = dict_of(node) else { return };
    if let Some(r) = id
        && !seen.insert(r.id)
    {
        return;
    }
    let mut here = inherited;
    if let Some(b) = rect_of(doc, &get(doc, dict, "MediaBox")) {
        here.media_box = Some(b);
    }
    if let Some(b) = rect_of(doc, &get(doc, dict, "CropBox")) {
        here.crop_box = Some(b);
    }
    if let Some(r) = number(&get(doc, dict, "Rotate")) {
        #[allow(clippy::cast_possible_truncation)]
        {
            here.rotate = Some(r as i64);
        }
    }
    let kids = get(doc, dict, "Kids");
    let is_pages = matches!(get(doc, dict, "Type").as_name(), Some("Pages"));
    if let (Some(kids), true) = (kids.as_array(), is_pages || dict.contains_key("Kids")) {
        for kid in kids {
            let kid_id = kid.as_reference();
            let obj = resolve(doc, kid);
            walk_pages(doc, &obj, kid_id, here, depth + 1, out, seen);
        }
        return;
    }
    out.push(PageNode {
        id,
        dict: dict.clone(),
        media_box: here.media_box,
        crop_box: here.crop_box,
        rotate: here.rotate.unwrap_or(0),
    });
}

/// pdf.js normalises `/Rotate` to 0, 90, 180 or 270 and ignores other values.
fn normal_rotate(r: i64) -> i64 {
    if r % 90 != 0 { 0 } else { r.rem_euclid(360) }
}

/// The page box (`view` of pdf.js): the crop box clipped to the media box.
fn view_of(page: &PageNode) -> [f64; 4] {
    let media = page.media_box.unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let Some(crop) = page.crop_box else {
        return media;
    };
    let v = [
        crop[0].max(media[0]),
        crop[1].max(media[1]),
        crop[2].min(media[2]),
        crop[3].min(media[3]),
    ];
    if v[2] - v[0] <= 0.0 || v[3] - v[1] <= 0.0 {
        media
    } else {
        v
    }
}

/// A text item placed on the page: text and rectangle in PDF points.
#[derive(Clone)]
struct Placed {
    s: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn is_line_number(s: &str) -> bool {
    let t = js::trim(s);
    !t.is_empty() && t.len() <= 5 && t.bytes().all(|b| b.is_ascii_digit())
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn line_around(all: &[Placed], at: usize) -> PdfTextItem {
    let anchor = &all[at];
    let mut row: Vec<&Placed> = all
        .iter()
        .filter(|p| (p.y - anchor.y).abs() <= 1.0)
        .collect();
    row.sort_by(|a, b| a.x.total_cmp(&b.x));
    let gap = |k: usize| row[k + 1].x - (row[k].x + row[k].w);
    let pos = row
        .iter()
        .position(|p| std::ptr::eq(*p, anchor))
        .unwrap_or(0);
    let (mut i, mut j) = (pos, pos);
    while i > 0 && gap(i - 1) < WORD_GAP_PT {
        i -= 1;
    }
    while j + 1 < row.len() && gap(j) < WORD_GAP_PT {
        j += 1;
    }
    let run = &row[i..=j];
    let mut text = String::new();
    for (k, p) in run.iter().enumerate() {
        if k > 0 {
            let prev = run[k - 1];
            let space = p.x - (prev.x + prev.w);
            let ends_ws = text.chars().last().is_some_and(js::is_js_space);
            let starts_ws = p.s.chars().next().is_some_and(js::is_js_space);
            if space > 0.5 && !ends_ws && !starts_ws {
                text.push(' ');
            }
        }
        text.push_str(&p.s);
    }
    let first = run[0];
    let last = run[run.len() - 1];
    let top = run.iter().map(|p| p.y + p.h).fold(f64::MIN, f64::max);
    let collapsed: Vec<u16> = js::collapse_space(&text.encode_utf16().collect::<Vec<_>>());
    PdfTextItem {
        text: js::lossy(js::trim_units(&collapsed)),
        rect: [first.x, anchor.y, last.x + last.w, top],
    }
}

type TextBoxAndEdges = (TextBox, BTreeMap<String, PdfTextItem>);

fn text_box_of(items: &[Placed], view: [f64; 4]) -> Option<TextBoxAndEdges> {
    let (x0, y1) = (view[0], view[3]);
    let counted: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, p)| !js::trim(&p.s).is_empty() && !is_line_number(&p.s))
        .map(|(i, _)| i)
        .collect();
    let first = *counted.first()?;
    let (mut left, mut right, mut top, mut bottom) = (first, first, first, first);
    for &i in &counted {
        let p = &items[i];
        if p.x < items[left].x {
            left = i;
        }
        if p.x + p.w > items[right].x + items[right].w {
            right = i;
        }
        if p.y + p.h > items[top].y + items[top].h {
            top = i;
        }
        if p.y < items[bottom].y {
            bottom = i;
        }
    }
    let mm = |v: f64| tenth(v * PT_TO_MM);
    let (l, r, t, b) = (&items[left], &items[right], &items[top], &items[bottom]);
    let edges = BTreeMap::from([
        ("left".to_string(), line_around(items, left)),
        ("right".to_string(), line_around(items, right)),
        ("top".to_string(), line_around(items, top)),
        ("bottom".to_string(), line_around(items, bottom)),
    ]);
    Some((
        TextBox {
            left_mm: mm(l.x - x0),
            right_mm: mm(r.x - x0 + r.w),
            top_mm: mm(y1 - (t.y + t.h)),
            bottom_mm: mm(y1 - b.y),
        },
        edges,
    ))
}

/// Items set in a font size below 7 pt (words of two or more characters), smallest first.
fn small_text_of(spans: &[(Placed, f64)]) -> Option<Vec<SmallTextItem>> {
    let mut out: Vec<SmallTextItem> = Vec::new();
    for (p, size) in spans {
        let text = js::trim(&p.s);
        if utf16_len(text) < 2 {
            continue;
        }
        if !size.is_finite() || *size <= 0.5 || *size >= SMALL_TEXT_PT {
            continue;
        }
        let units: Vec<u16> = text.encode_utf16().take(40).collect();
        out.push(SmallTextItem {
            size_pt: tenth(*size),
            text: js::lossy(&units),
        });
    }
    if out.is_empty() {
        return None;
    }
    out.sort_by(|a, b| a.size_pt.total_cmp(&b.size_pt));
    out.truncate(SMALL_TEXT_PER_PAGE);
    Some(out)
}

/// The span as pdf.js would see it: the visible text, with its leading and trailing white
/// space as items of their own (pdf.js emits spaces as separate items).
fn split_white_space(p: &Placed, widths: &[f32]) -> Vec<Placed> {
    let chars: Vec<char> = p.s.chars().collect();
    let width_of = |range: std::ops::Range<usize>| -> f64 {
        if widths.len() == chars.len() {
            widths[range].iter().map(|w| f64::from(*w)).sum()
        } else {
            p.w * range.len() as f64 / chars.len().max(1) as f64
        }
    };
    let lead = chars.iter().take_while(|c| js::is_js_space(**c)).count();
    if lead == chars.len() {
        return vec![p.clone()];
    }
    let trail = chars
        .iter()
        .rev()
        .take_while(|c| js::is_js_space(**c))
        .count();
    let lead_w = width_of(0..lead);
    let trail_w = width_of(chars.len() - trail..chars.len());
    let visible: String = chars[lead..chars.len() - trail].iter().collect();
    let mut out = Vec::new();
    if lead > 0 {
        out.push(Placed {
            s: chars[..lead].iter().collect(),
            x: p.x,
            y: p.y,
            w: lead_w,
            h: p.h,
        });
    }
    out.push(Placed {
        s: visible,
        x: p.x + lead_w,
        y: p.y,
        w: (p.w - lead_w - trail_w).max(0.0),
        h: p.h,
    });
    if trail > 0 {
        out.push(Placed {
            s: chars[chars.len() - trail..].iter().collect(),
            x: p.x + p.w - trail_w,
            y: p.y,
            w: trail_w,
            h: p.h,
        });
    }
    out
}

/// A space item of pdf.js reaches to the next item on its line, so a wide gap after a space
/// (a `\quad` after a section number) still joins the two words into one line. Spaces at the
/// start or the end of a line are dropped (pdf.js has no item for them).
fn close_gaps(items: &[Placed]) -> Vec<Placed> {
    let blank = |p: &Placed| js::trim(&p.s).is_empty();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        if !blank(it) {
            out.push(it.clone());
            continue;
        }
        let same_line = |q: &&Placed| !blank(q) && (q.y - it.y).abs() <= 1.0;
        let has_left = items
            .iter()
            .filter(same_line)
            .any(|q| q.x + q.w <= it.x + 0.01);
        let next = items
            .iter()
            .filter(same_line)
            .filter(|q| q.x >= it.x - 0.01)
            .map(|q| q.x)
            .fold(f64::MAX, f64::min);
        if has_left && next < f64::MAX {
            let mut spaced = it.clone();
            spaced.w = spaced.w.max(next - it.x);
            out.push(spaced);
        }
    }
    out
}

/// Page text: the spans in reading order, a new line when the baseline moves and a space
/// where a gap is left between two spans (pdf.js does the same with `hasEOL`).
fn page_text(items: &[Placed]) -> String {
    let mut text = String::new();
    let mut prev: Option<&Placed> = None;
    for p in items {
        if let Some(q) = prev {
            let size = q.h.max(p.h).max(1.0);
            if (p.y - q.y).abs() > size * 0.3 || p.x + 1.0 < q.x {
                text.push('\n');
            } else if p.x - (q.x + q.w) > size * 0.1
                && !text.ends_with(js::is_js_space)
                && !p.s.starts_with(js::is_js_space)
            {
                text.push(' ');
            }
        }
        text.push_str(&p.s);
        prev = Some(p);
    }
    text
}

/// The role of a structure element: one `RoleMap` step, as pdf.js does (a role mapped to
/// a role that is itself mapped stays the second one).
fn role_of(map: &HashMap<String, String>, name: &str) -> String {
    map.get(name).cloned().unwrap_or_else(|| name.to_string())
}

struct Figures<'a> {
    doc: &'a PdfDocument,
    pages: HashMap<u32, u32>,
    roles: HashMap<String, String>,
    /// (order, alt, pages with content)
    found: Vec<(usize, Option<String>, BTreeSet<u32>)>,
    visited: BTreeSet<u32>,
}

impl Figures<'_> {
    fn page_of(&self, obj: Option<&Object>) -> Option<u32> {
        obj?.as_reference()
            .and_then(|r| self.pages.get(&r.id).copied())
    }

    /// Walks one structure element; the pages with marked content under it.
    fn walk(&mut self, obj: &Object, inherited: Option<u32>, depth: usize) -> BTreeSet<u32> {
        let mut pages = BTreeSet::new();
        if depth > MAX_DEPTH {
            return pages;
        }
        let Some(dict) = dict_of(obj).cloned() else {
            return pages;
        };
        let page = self.page_of(dict.get("Pg")).or(inherited);
        let role = match get(self.doc, &dict, "S").as_name() {
            Some(s) => role_of(&self.roles, s),
            None => String::new(),
        };
        let slot = (role == "Figure").then(|| {
            self.found.push((self.found.len(), None, BTreeSet::new()));
            self.found.len() - 1
        });
        if let Some(slot) = slot {
            self.found[slot].1 = str_of(&get(self.doc, &dict, "Alt"));
        }
        let kids = get(self.doc, &dict, "K");
        let list: Vec<Object> = match &kids {
            Object::Array(a) => a.clone(),
            Object::Null => Vec::new(),
            other => vec![other.clone()],
        };
        for kid in &list {
            let kid_ref = kid.as_reference();
            let resolved = resolve(self.doc, kid);
            match &resolved {
                Object::Integer(_) => {
                    pages.extend(page);
                }
                Object::Dictionary(d) => {
                    let ty = get(self.doc, d, "Type");
                    match ty.as_name() {
                        Some("MCR") => {
                            pages.extend(self.page_of(d.get("Pg")).or(page));
                        }
                        Some("OBJR") => {}
                        _ => {
                            if let Some(r) = kid_ref
                                && !self.visited.insert(r.id)
                            {
                                continue;
                            }
                            pages.extend(self.walk(&resolved, page, depth + 1));
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(slot) = slot {
            self.found[slot].2.clone_from(&pages);
        }
        pages
    }
}

/// The figures of the structure tree, page by page, with their alternative text.
fn figures_of(doc: &PdfDocument, catalog: &Dict, pages: &[PageNode]) -> (bool, Vec<PdfFigure>) {
    let root = get(doc, catalog, "StructTreeRoot");
    let Some(root_dict) = dict_of(&root) else {
        return (false, Vec::new());
    };
    // pdf.js reports a structure tree for every page of a file that has a root.
    let has_root = !pages.is_empty();
    let mut roles = HashMap::new();
    if let Some(map) = dict_of(&get(doc, root_dict, "RoleMap")) {
        for (k, v) in map {
            if let Some(name) = resolve(doc, v).as_name() {
                roles.insert(k.clone(), name.to_string());
            }
        }
    }
    let page_ids: HashMap<u32, u32> = pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            p.id.map(|r| (r.id, u32::try_from(i + 1).unwrap_or(u32::MAX)))
        })
        .collect();
    let mut walker = Figures {
        doc,
        pages: page_ids,
        roles,
        found: Vec::new(),
        visited: BTreeSet::new(),
    };
    let top = get(doc, root_dict, "K");
    let list: Vec<Object> = match &top {
        Object::Array(a) => a.clone(),
        Object::Null => Vec::new(),
        other => vec![other.clone()],
    };
    for kid in &list {
        if let Some(r) = kid.as_reference()
            && !walker.visited.insert(r.id)
        {
            continue;
        }
        let resolved = resolve(doc, kid);
        walker.walk(&resolved, None, 0);
    }
    let mut figures = Vec::new();
    for number in 1..=pages.len() {
        let page = u32::try_from(number).unwrap_or(u32::MAX);
        for (_, alt, on) in &walker.found {
            if on.contains(&page) {
                figures.push(PdfFigure {
                    page,
                    alt: alt.clone(),
                });
            }
        }
    }
    (has_root, figures)
}

fn read_info(doc: &PdfDocument, trailer: &Dict) -> PdfInfo {
    let info = get(doc, trailer, "Info");
    let mut out = PdfInfo::default();
    if let Some(d) = dict_of(&info) {
        let field = |k: &str| str_of(&get(doc, d, k));
        out.title = field("Title");
        out.author = field("Author");
        out.subject = field("Subject");
        out.keywords = field("Keywords");
        out.creator = field("Creator");
        out.producer = field("Producer");
    }
    out
}

/// pdf.js concatenates `rdf:Alt` entries; collapse an exact repetition ("TT" becomes "T").
fn dedupe_repeat(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    for parts in 2..=4 {
        if !units.len().is_multiple_of(parts) {
            continue;
        }
        let unit = &units[..units.len() / parts];
        if unit.repeat(parts) == units {
            return js::lossy(unit);
        }
    }
    s.to_string()
}

fn read_xmp(doc: &PdfDocument) -> PdfXmp {
    let mut out = PdfXmp::default();
    let Ok(Some(md)) = XmpExtractor::extract(doc) else {
        return out;
    };
    out.title = md
        .dc_title
        .as_deref()
        .and_then(non_empty)
        .map(|t| dedupe_repeat(&t));
    out.language = md.dc_language.as_deref().and_then(non_empty);
    let creators: Vec<String> = md
        .dc_creator
        .iter()
        .filter(|c| !js::trim(c).is_empty())
        .cloned()
        .collect();
    if !creators.is_empty() {
        out.creators = Some(creators);
    }
    out.pdfua_part = md.custom.get("pdfuaid:part").and_then(|v| js_parse_int(v));
    out
}

/// `Number.parseInt(s, 10)` for the digits at the start of a string.
fn js_parse_int(s: &str) -> Option<u32> {
    let t = js::trim(s);
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Facts of the PDF in `data`: the Rust counterpart of `extractPdfFacts`.
pub fn extract_pdf_facts(data: &[u8]) -> Result<PdfFacts, ExtractError> {
    let doc = PdfDocument::from_bytes(data.to_vec()).map_err(err)?;
    let catalog_obj = doc.catalog().map_err(err)?;
    let catalog = dict_of(&catalog_obj).cloned().unwrap_or_default();
    let trailer = dict_of(doc.trailer()).cloned().unwrap_or_default();

    let mut pages_nodes = Vec::new();
    let pages_root = get(&doc, &catalog, "Pages");
    let root_ref = catalog.get("Pages").and_then(Object::as_reference);
    walk_pages(
        &doc,
        &pages_root,
        root_ref,
        Inherited::default(),
        0,
        &mut pages_nodes,
        &mut BTreeSet::new(),
    );

    let mut info = read_info(&doc, &trailer);
    let (major, minor) = doc.version();
    info.pdf_version = Some(format!("{major}.{minor}"));
    let xmp = read_xmp(&doc);

    let mut pages = Vec::new();
    for (i, node) in pages_nodes.iter().enumerate() {
        let number = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let view = view_of(node);
        let rotate = normal_rotate(node.rotate);
        let (mut w, mut h) = (
            (view[2] - view[0]).abs() * PT_TO_MM,
            (view[3] - view[1]).abs() * PT_TO_MM,
        );
        if rotate % 180 != 0 {
            std::mem::swap(&mut w, &mut h);
        }
        // Content-stream order, not the reading order `pdf_oxide` sorts them into.
        let mut spans = doc.extract_spans(i).unwrap_or_default();
        spans.sort_by_key(|s| s.sequence);
        let mut sized: Vec<(Placed, f64)> = Vec::new();
        let mut geometry: Vec<Placed> = Vec::new();
        for s in &spans {
            let p = Placed {
                s: s.text.clone(),
                x: f64::from(s.bbox.x),
                y: f64::from(s.bbox.y),
                w: f64::from(s.bbox.width),
                h: f64::from(s.bbox.height),
            };
            if ![p.x, p.y, p.w, p.h].iter().all(|v| v.is_finite()) || p.w <= 0.0 {
                continue;
            }
            geometry.extend(split_white_space(&p, &s.char_widths));
            sized.push((p, f64::from(s.font_size)));
        }
        let items = close_gaps(&geometry);
        let ordered: Vec<Placed> = sized.iter().map(|(p, _)| p.clone()).collect();
        let boxed = if rotate == 0 {
            text_box_of(&items, view)
        } else {
            None
        };
        let _ = &node.dict;
        pages.push(PdfPage {
            number,
            text: page_text(&ordered),
            width_mm: tenth(w),
            height_mm: tenth(h),
            text_box: boxed.as_ref().map(|(b, _)| b.clone()),
            text_edges: boxed.map(|(_, e)| e),
            small_text: small_text_of(&sized),
        });
    }

    let (has_struct_tree, figures) = figures_of(&doc, &catalog, &pages_nodes);
    let mark = get(&doc, &catalog, "MarkInfo");
    let tagged = dict_of(&mark)
        .and_then(|d| get(&doc, d, "Marked").as_bool())
        .unwrap_or(false);
    let prefs = get(&doc, &catalog, "ViewerPreferences");
    let display = dict_of(&prefs).map(|d| get(&doc, d, "DisplayDocTitle").as_bool());
    let language = str_of(&get(&doc, &catalog, "Lang")).or_else(|| xmp.language.clone());
    let title = info.title.clone().or_else(|| xmp.title.clone());
    let pdfua = xmp.pdfua_part;
    Ok(PdfFacts {
        page_count: u32::try_from(pages.len()).unwrap_or(u32::MAX),
        pages,
        info,
        xmp,
        language,
        title,
        tagged,
        has_struct_tree,
        display_doc_title: match display {
            Some(Some(b)) => Some(b),
            Some(None) => None,
            None => Some(false),
        },
        figures,
        fonts: None,
        images: None,
        pdfua,
    })
}
