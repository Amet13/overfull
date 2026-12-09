//! `pdffonts` output (poppler) to fonts, ported from `pdf/fonts.ts`.
//!
//! Name and type come from the fixed-width columns given by the dashed separator; the
//! yes/no flags are read from the right so an over-long font name cannot shift them.

use crate::js::{is_js_space, lossy, trim, trim_units};
use crate::types::PdfFont;
use regex::Regex;

fn tokens(text: &str) -> Vec<&str> {
    trim(text)
        .split(is_js_space)
        .filter(|t| !t.is_empty())
        .collect()
}

/// Splits like JavaScript's `/\r?\n/`.
fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

pub fn parse_pdffonts(text: &str) -> Vec<PdfFont> {
    let sep_re = Regex::new(&format!(r"^-{{4,}}( -+)+[{}]*$", crate::js::WS)).expect("pattern");
    let lines = split_lines(text);
    let Some(sep_index) = lines.iter().position(|l| sep_re.is_match(l)) else {
        return Vec::new();
    };
    let starts: Vec<usize> = Regex::new("-+")
        .expect("pattern")
        .find_iter(lines[sep_index])
        .map(|m| m.start())
        .collect();
    let type_start = starts.get(1).copied().unwrap_or(37);
    let enc_start = starts.get(2).copied().unwrap_or(55);
    let mut fonts = Vec::new();
    for line in &lines[sep_index + 1..] {
        if trim(line).is_empty() {
            continue;
        }
        let toks = tokens(line);
        let n = toks.len();
        if n < 6 {
            continue;
        }
        let flag = |i: usize| toks[n - i] == "yes";
        let units: Vec<u16> = line.encode_utf16().collect();
        let overflow = units.len() > type_start && units[type_start - 1] != u16::from(b' ');
        let slice = |from: usize, to: usize| {
            let to = to.min(units.len());
            if from >= to {
                String::new()
            } else {
                lossy(trim_units(&units[from..to]))
            }
        };
        let (name, kind) = if overflow {
            (toks[0].to_string(), String::new())
        } else {
            (slice(0, type_start), slice(type_start, enc_start))
        };
        fonts.push(PdfFont {
            name,
            kind,
            embedded: flag(5),
            subset: flag(4),
            unicode: flag(3),
        });
    }
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_pdffonts_output() {
        let text = include_str!("../tests/fixtures/tagged.pdffonts.txt");
        let fonts = parse_pdffonts(text);
        assert_eq!(fonts.len(), 5);
        assert_eq!(
            fonts[0],
            PdfFont {
                name: "AJQHRP+LMRoman17-Regular".into(),
                kind: "CID Type 0C".into(),
                embedded: true,
                subset: true,
                unicode: true,
            }
        );
        assert!(
            !fonts
                .iter()
                .find(|f| f.name.contains("LMSans"))
                .unwrap()
                .unicode
        );
    }

    #[test]
    fn returns_nothing_for_unrelated_text() {
        assert_eq!(parse_pdffonts("Syntax Error: something").len(), 0);
    }
}
