//! `anonymity-image-metadata`, ported from `image-metadata.ts`: an included figure whose
//! metadata names a person or holds a home-directory path with a user name.

use crate::context::VenueContext;
use crate::disclosure::{WS, ci, utf16_prefix};
use crate::identity::{HOME_PATH, js_trim};
use overfull_model::{CheckId, Location, Problem, Severity};
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::LazyLock;

/// Most bytes of one image looked at, and most problems reported.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_PROBLEMS: usize = 10;

struct Field {
    field: String,
    value: String,
}

fn field(name: &str, value: String) -> Field {
    Field {
        field: name.to_string(),
        value,
    }
}

fn latin1(b: &[u8], from: usize, to: usize) -> String {
    let to = to.min(b.len());
    if from >= to {
        return String::new();
    }
    b[from..to].iter().map(|&c| char::from(c)).collect()
}

/// `TextDecoder().decode`: UTF-8, a leading byte order mark dropped.
fn utf8(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    s.strip_prefix('\u{feff}').unwrap_or(&s).to_string()
}

fn be32(b: &[u8], at: usize) -> Option<u64> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u64::from(u32::from_be_bytes([s[0], s[1], s[2], s[3]])))
}

fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{WS}", WS)).expect("regex")
}

/// The fields of an iTXt body: `keyword NUL flag NUL language NUL translated NUL text`.
fn itxt(body: &str) -> Option<(&str, &str)> {
    let (key, rest) = body.split_once('\0')?;
    if key.is_empty() {
        return None;
    }
    let mut chars = rest.chars();
    let flag = chars.next()?;
    if flag.len_utf16() != 1 || chars.next()? != '\0' {
        return None;
    }
    let rest = chars.as_str();
    let (_, rest) = rest.split_once('\0')?;
    let (_, text) = rest.split_once('\0')?;
    Some((key, text))
}

fn png_fields(b: &[u8]) -> Vec<Field> {
    let mut out = Vec::new();
    let mut pos = 8usize;
    while pos + 8 <= b.len() {
        let Some(len) = be32(b, pos) else { break };
        let kind = latin1(b, pos + 4, pos + 8);
        let start = pos + 8;
        let Ok(len) = usize::try_from(len) else { break };
        if start + len > b.len() {
            break;
        }
        if kind == "tEXt" {
            let body = &b[start..start + len];
            if let Some(i) = body.iter().position(|&c| c == 0)
                && i > 0
            {
                out.push(field(&latin1(body, 0, i), latin1(body, i + 1, body.len())));
            }
        } else if kind == "iTXt" {
            let body = utf8(&b[start..start + len]);
            if let Some((key, text)) = itxt(&body) {
                if key == "XML:com.adobe.xmp" {
                    out.extend(xmp_fields(text));
                } else {
                    out.push(field(key, text.to_string()));
                }
            }
        } else if kind == "IDAT" || kind == "IEND" {
            break;
        }
        pos = start + len + 4;
    }
    out
}

const XMP_AUTHOR: [&str; 5] = [
    "dc:creator",
    "dc:rights",
    "photoshop:Credit",
    "pdf:Author",
    "xmp:Author",
];
const XMP_OTHER: [&str; 5] = [
    "xmp:CreatorTool",
    "pdf:Producer",
    "dc:title",
    "dc:description",
    "dc:source",
];

/// Text content of an XML fragment: everything outside `<...>` spans.
fn text_of(xml: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in xml.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }
    out
}

static RDF_LI: LazyLock<Regex> = LazyLock::new(|| re(r"<rdf:li[^>]*>((?s:.)*?)</rdf:li>"));

/// Text of the `<rdf:li>` items (or plain text) inside an XMP property.
fn xmp_fields(xmp: &str) -> Vec<Field> {
    let mut out = Vec::new();
    for tag in XMP_AUTHOR.iter().chain(XMP_OTHER.iter()) {
        let pattern = re(&format!(r"<{tag}(?:{{WS}}[^>]*)?>((?s:.)*?)</{tag}>"));
        for m in pattern.captures_iter(xmp) {
            let inner = m.get(1).map_or("", |g| g.as_str());
            let items: Vec<&str> = RDF_LI
                .captures_iter(inner)
                .map(|x| x.get(1).map_or("", |g| g.as_str()))
                .collect();
            let values: Vec<String> = if items.is_empty() {
                vec![text_of(inner)]
            } else {
                items.iter().map(|s| (*s).to_string()).collect()
            };
            for v in values {
                let t = js_trim(&v);
                if !t.is_empty() {
                    out.push(field(tag, t.to_string()));
                }
            }
        }
    }
    out
}

fn exif_tag(tag: u64) -> Option<&'static str> {
    match tag {
        270 => Some("ImageDescription"),
        305 => Some("Software"),
        315 => Some("Artist"),
        33432 => Some("Copyright"),
        _ => None,
    }
}

fn exif_fields(b: &[u8], start: usize, end: usize) -> Vec<Field> {
    let mut out = Vec::new();
    if end < start + 14 || latin1(b, start, start + 6) != "Exif\0\0" {
        return out;
    }
    let t = start + 6;
    let le = latin1(b, t, t + 2) == "II";
    let u16_at = |o: u64| -> Option<u64> {
        let o = usize::try_from(o).ok()?;
        let s = b.get(o..o.checked_add(2)?)?;
        Some(u64::from(if le {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        }))
    };
    let u32_at = |o: u64| -> Option<u64> {
        let o = usize::try_from(o).ok()?;
        let s = b.get(o..o.checked_add(4)?)?;
        let a = [s[0], s[1], s[2], s[3]];
        Some(u64::from(if le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        }))
    };
    let t64 = u64::try_from(t).unwrap_or(u64::MAX);
    let end64 = u64::try_from(end).unwrap_or(u64::MAX);
    // A truncated EXIF block: report what was read.
    let _ = (|| -> Option<()> {
        let ifd = t64 + u32_at(t64 + 4)?;
        let n = u16_at(ifd)?.min(200);
        for i in 0..n {
            let e = ifd + 2 + i * 12;
            let Some(name) = exif_tag(u16_at(e)?) else {
                continue;
            };
            if u16_at(e + 2)? != 2 {
                continue;
            }
            let count = u32_at(e + 4)?;
            let at = if count <= 4 {
                e + 8
            } else {
                t64 + u32_at(e + 8)?
            };
            if count > 4096 || at + count > end64 {
                continue;
            }
            let value = latin1(
                b,
                usize::try_from(at).ok()?,
                usize::try_from(at + count).ok()?,
            );
            out.push(field(name, value.trim_end_matches('\0').to_string()));
        }
        Some(())
    })();
    out
}

fn jpeg_fields(b: &[u8]) -> Vec<Field> {
    let mut out = Vec::new();
    let mut pos = 2usize;
    while pos + 4 <= b.len() && b[pos] == 0xff {
        let marker = b[pos + 1];
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        let len = usize::from(u16::from_be_bytes([b[pos + 2], b[pos + 3]]));
        let start = pos + 4;
        let end = pos + 2 + len;
        if end > b.len() {
            break;
        }
        if marker == 0xe1 {
            let head = latin1(b, start, end.min(start + 29));
            if head.starts_with("http://ns.adobe.com/xap/1.0/\0") {
                out.extend(xmp_fields(&utf8(&b[start + 29..end])));
            } else {
                out.extend(exif_fields(b, start, end));
            }
        } else if marker == 0xfe {
            out.push(field("Comment", latin1(b, start, end)));
        }
        pos = end;
    }
    out
}

static XMPMETA: LazyLock<Regex> = LazyLock::new(|| re(r"<x:xmpmeta(?s:.)*?</x:xmpmeta>"));
static ESCAPED: LazyLock<Regex> = LazyLock::new(|| re(r"\\([^\n\r])"));

fn pdf_fields(b: &[u8]) -> Vec<Field> {
    let text = latin1(b, 0, b.len());
    let mut out = Vec::new();
    for key in [
        "Author", "Title", "Subject", "Keywords", "Creator", "Producer",
    ] {
        let pattern = re(&format!(
            r"/{key}{{WS}}*\(((?:\\[^\n\r]|[^\\)]){{1,300}})\)"
        ));
        for m in pattern.captures_iter(&text) {
            let raw = m.get(1).map_or("", |g| g.as_str());
            out.push(field(key, ESCAPED.replace_all(raw, "$1").into_owned()));
        }
    }
    if let Some(m) = XMPMETA.find(&text) {
        out.extend(xmp_fields(m.as_str()));
    }
    out
}

fn ends_with_ci(path: &str, ext: &str) -> bool {
    path.len() >= ext.len()
        && path.is_char_boundary(path.len() - ext.len())
        && path[path.len() - ext.len()..].eq_ignore_ascii_case(ext)
}

fn fields_of(path: &str, b: &[u8]) -> Vec<Field> {
    if ends_with_ci(path, ".png") && latin1(b, 1, 4) == "PNG" {
        return png_fields(b);
    }
    let jpeg = ends_with_ci(path, ".jpg") || ends_with_ci(path, ".jpeg");
    if jpeg && b.first() == Some(&0xff) && b.get(1) == Some(&0xd8) {
        return jpeg_fields(b);
    }
    if ends_with_ci(path, ".pdf") && latin1(b, 0, 5) == "%PDF-" {
        return pdf_fields(b);
    }
    Vec::new()
}

static ANON: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(&format!(
        "{}|{}|{}|{}",
        ci("anonym"),
        ci("blind"),
        ci("withheld"),
        ci("redacted")
    ))
    .expect("regex")
});
static AUTHOR_FIELD: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    let names = [
        "author",
        "artist",
        "copyright",
        "creator",
        "owner",
        "credit",
        "dc:creator",
        "dc:rights",
        "photoshop:credit",
        "pdf:author",
        "xmp:author",
    ];
    fancy_regex::Regex::new(&format!(
        "^(?:{})$",
        names.iter().map(|n| ci(n)).collect::<Vec<_>>().join("|")
    ))
    .expect("regex")
});
static LETTERS2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}{2,}").expect("regex"));

/// `anonymity-image-metadata`.
#[must_use]
pub fn image_metadata_problems(ctx: &VenueContext) -> Vec<Problem> {
    let mut problems = Vec::new();
    for img in ctx.images.unwrap_or(&[]) {
        if img.bytes.len() > MAX_BYTES {
            continue;
        }
        for Field { field, value } in fields_of(&img.path, &img.bytes) {
            let path = HOME_PATH.is_match(&value).unwrap_or(false);
            let author = AUTHOR_FIELD.is_match(&field).unwrap_or(false)
                && LETTERS2.is_match(&value)
                && !ANON.is_match(&value).unwrap_or(false);
            if !path && !author {
                continue;
            }
            let mut data = Map::new();
            data.insert("file".into(), Value::String(img.path.clone()));
            data.insert("field".into(), Value::String(field.clone()));
            problems.push(Problem {
                rule: "anonymity-image-metadata".into(),
                check: CheckId::Venue,
                severity: Severity::Warning,
                message: if path {
                    format!(
                        "{}: metadata field {field} contains a home-directory path",
                        img.path
                    )
                } else {
                    format!(
                        "{}: metadata field {field} names \"{}\"",
                        img.path,
                        utf16_prefix(&value, 40)
                    )
                },
                location: Some(Location {
                    file: Some(img.path.clone()),
                    ..Location::default()
                }),
                detail: None,
                fix: Some(
                    "Strip the metadata before including the figure (`exiftool -all= file`, or re-export it)"
                        .into(),
                ),
                related: None,
                evidence: None,
                data: Some(data),
            });
            if problems.len() >= MAX_PROBLEMS {
                return problems;
            }
        }
    }
    problems
}
