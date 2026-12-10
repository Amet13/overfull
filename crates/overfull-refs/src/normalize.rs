//! Text normalization and similarity used to compare bib entries with index records.
//! Port of `packages/core/src/refs/normalize.ts`; JavaScript's `\s`, `\d`, `length` and
//! case-insensitive matching are spelled out where they differ from Rust's.

use overfull_bib::tex_to_plain;
use regex::{Captures, Regex};
use std::collections::HashMap;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// The JavaScript whitespace class body (`\s`).
const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

fn re(pattern: &str) -> Regex {
    Regex::new(&pattern.replace("{WS}", WS)).expect("valid pattern")
}

fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

fn greek_name(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "alpha",
        'β' => "beta",
        'γ' => "gamma",
        'δ' => "delta",
        'ε' => "epsilon",
        'ζ' => "zeta",
        'η' => "eta",
        'θ' | 'ϑ' => "theta",
        'ι' => "iota",
        'κ' => "kappa",
        'λ' => "lambda",
        'μ' => "mu",
        'ν' => "nu",
        'ξ' => "xi",
        'π' => "pi",
        'ρ' => "rho",
        'σ' | 'ς' => "sigma",
        'τ' => "tau",
        'υ' => "upsilon",
        'φ' | 'ϕ' => "phi",
        'χ' => "chi",
        'ψ' => "psi",
        'ω' => "omega",
        _ => return None,
    })
}

fn fold_letter(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' => "ss",
        'ø' => "o",
        'æ' => "ae",
        'œ' => "oe",
        'ł' => "l",
        'ð' => "d",
        'þ' => "th",
        'ı' => "i",
        'ŋ' => "ng",
        _ => return None,
    })
}

fn entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    })
}

/// `/[α-ωϑϕς]/g` replaced by the letter's name between spaces (the letter itself when it
/// has no name, as `ο` has not).
fn spell_greek(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ('α'..='ω').contains(&c) || matches!(c, 'ϑ' | 'ϕ' | 'ς') {
            out.push(' ');
            match greek_name(c) {
                Some(name) => out.push_str(name),
                None => out.push(c),
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

fn fold_latin(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match fold_letter(c) {
            Some(r) => out.push_str(r),
            None => out.push(c),
        }
    }
    out
}

static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"<[^<>]*>"));

/// Removes tags (`<i>`, `<sub>`, …) until none is left: one pass can leave a tag behind
/// when tags are nested inside each other (`<<b>i>`).
pub fn strip_tags(s: &str) -> String {
    let mut out = s.to_string();
    loop {
        let next = TAG.replace_all(&out, "").into_owned();
        if next == out {
            return out;
        }
        out = next;
    }
}

/// The character for a numeric entity, or U+FFFD when the number is not a code point.
pub fn code_point_text(n: u64) -> String {
    match u32::try_from(n).ok().and_then(char::from_u32) {
        Some(c) => c.to_string(),
        None => '\u{FFFD}'.to_string(),
    }
}

/// Replaces each `<![CDATA[…]]>` section with its content, in one linear pass. An unclosed
/// section is left as it is.
pub fn strip_cdata(s: &str) -> String {
    let open = "<![CDATA[";
    let mut out = String::new();
    let mut i = 0;
    while let Some(start) = s[i..].find(open).map(|p| p + i) {
        let Some(end) = s[start + open.len()..]
            .find("]]>")
            .map(|p| p + start + open.len())
        else {
            break;
        };
        out.push_str(&s[i..start]);
        out.push_str(&s[start + open.len()..end]);
        i = end + 3;
    }
    out.push_str(&s[i..]);
    out
}

static HEX_ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"&#[xX]([0-9a-fA-F]+);"));
static DEC_ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"&#([0-9]+);"));
static NAMED_ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"&([a-zA-Z]+);"));

/// Decodes `&#x…;` and `&#…;` without failing on numbers that are not code points.
pub fn decode_numeric_entities(s: &str) -> String {
    let hex = HEX_ENTITY.replace_all(s, |m: &Captures| {
        code_point_text(u64::from_str_radix(&m[1], 16).unwrap_or(u64::MAX))
    });
    DEC_ENTITY
        .replace_all(&hex, |m: &Captures| {
            code_point_text(m[1].parse::<u64>().unwrap_or(u64::MAX))
        })
        .into_owned()
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_js_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// Decodes entities and removes HTML/JATS/MathML tags (CrossRef titles contain `<i>`, `<sub>`…).
pub fn strip_markup(s: &str) -> String {
    let numeric = decode_numeric_entities(s);
    let decoded = NAMED_ENTITY.replace_all(&numeric, |m: &Captures| {
        entity(&m[1].to_ascii_lowercase()).map_or_else(|| m[0].to_string(), str::to_string)
    });
    trim(&collapse_spaces(&strip_tags(&decoded))).to_string()
}

/// Folds plain text for comparison: lowercases, strips diacritics and other combining
/// marks (after NFKD), spells out Greek letters and folds a few Latin letters (ß, ø, æ…).
pub fn fold_text(plain: &str) -> String {
    static MARK: LazyLock<Regex> = LazyLock::new(|| re(r"\p{M}"));
    let decomposed: String = plain.to_lowercase().nfkd().collect();
    let no_marks = MARK.replace_all(&decomposed, "");
    fold_latin(&spell_greek(&no_marks))
}

static NO_SPACE: LazyLock<Regex> = LazyLock::new(|| re(r"(\p{Han}|\p{Hiragana}|\p{Katakana})"));
static NOT_WORD: LazyLock<Regex> = LazyLock::new(|| re(r"[^\p{L}\p{N}]+"));

/// Normalized word list for plain text.
fn words_of(plain: &str) -> Vec<String> {
    let folded = fold_text(plain);
    let spaced = NO_SPACE.replace_all(&folded, " $1 ");
    let cleaned = NOT_WORD.replace_all(&spaced, " ");
    cleaned
        .trim_matches(' ')
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn title_words(title: &str, is_tex: bool) -> Vec<String> {
    if is_tex {
        words_of(&tex_to_plain(title))
    } else {
        words_of(&strip_markup(title))
    }
}

static MATH: LazyLock<Regex> = LazyLock::new(|| re(r"\$\$?[^$]+\$\$?"));

/// A record title as plain text. Some publishers keep the author's TeX math in their
/// metadata (Springer: `$${{\mathrm {Latent}}Out}$$`): that part is read as TeX, like the bib.
fn record_plain(title: &str) -> String {
    MATH.replace_all(&strip_markup(title), |m: &Captures| {
        let inner = m[0].trim_start_matches('$').trim_end_matches('$');
        tex_to_plain(&format!("${inner}$"))
    })
    .into_owned()
}

/// The title normalization used before Unicode letters were kept: ASCII letters and
/// digits only. Provenance hashes written by `overfull cite` until then cover this form.
pub fn ascii_normalize_title(title: &str) -> String {
    static NOT_ASCII_WORD: LazyLock<Regex> = LazyLock::new(|| re(r"[^a-z0-9]+"));
    let lowered = tex_to_plain(title).to_lowercase();
    let folded = fold_latin(&spell_greek(&lowered));
    let stripped: String = folded
        .nfkd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    NOT_ASCII_WORD
        .replace_all(&stripped, " ")
        .trim_matches(' ')
        .to_string()
}

/// Normalized title string: lowercase words (letters and digits of any script) separated
/// by single spaces. Empty when the title has no letter or digit at all.
pub fn normalize_title(title: &str, is_tex: bool) -> String {
    title_words(title, is_tex).join(" ")
}

fn dice(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for w in a {
        *counts.entry(w).or_insert(0) += 1;
    }
    let mut shared = 0usize;
    for w in b {
        if let Some(n) = counts.get_mut(w.as_str())
            && *n > 0
        {
            shared += 1;
            *n -= 1;
        }
    }
    #[allow(clippy::cast_precision_loss)]
    {
        (2 * shared) as f64 / (a.len() + b.len()) as f64
    }
}

static MAIN_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^([^\n\r\x{2028}\x{2029}]+?)(?:[{WS}]*[:?!.][{WS}]+|[{WS}]+[-–—]+[{WS}]+|[{WS}]*—[{WS}]*)[^{WS}]",
    )
});

/// The part of a title before its subtitle separator (`:`, `?`, `.`, ` - `, em dash).
fn main_title(plain: &str) -> String {
    MAIN_TITLE
        .captures(plain)
        .map_or_else(|| plain.to_string(), |c| c[1].to_string())
}

/// Title similarity in [0, 1]: Sørensen–Dice on normalized words, plus a subtitle rule:
/// when one title equals the other's main title (the part before `:` etc.) and has at
/// least two words, the score is 0.92. `bib_title` is TeX; `record_title` is plain
/// text/markup from an index.
pub fn title_similarity(bib_title: &str, record_title: &str) -> f64 {
    let bib_plain = tex_to_plain(bib_title);
    let rec_plain = record_plain(record_title);
    let a = words_of(&bib_plain);
    let b = words_of(&rec_plain);
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a.join(" ") == b.join(" ") {
        return 1.0;
    }
    let mut score = dice(&a, &b);
    let a_main = words_of(&strip_markup(&main_title(&bib_plain)));
    let b_main = words_of(&main_title(&rec_plain));
    let subtitle_match =
        (a_main.len() >= 2 && a_main.join(" ") == b.join(" ") && a_main.len() < a.len())
            || (b_main.len() >= 2 && b_main.join(" ") == a.join(" ") && b_main.len() < b.len());
    if subtitle_match {
        score = score.max(0.92);
    }
    // Indexes write a symbol in math their own way ($\varepsilon$ is "ε", "epsilon" or a
    // plain "e"), so with math in the bib title the words outside it are compared too.
    if score < 1.0 && bib_title.contains('$') {
        let a_text = words_of(&tex_to_plain(&MATH.replace_all(bib_title, " ")));
        let b_text = words_of(&MATH.replace_all(&strip_markup(record_title), " "));
        if a_text.len() >= 4 && a_text.len() < a.len() {
            score = score.max(dice(&a_text, &b_text));
        }
    }
    score
}

/// Folded surname for comparison: `Erd{\H{o}}s` gives `erdos`, `van der Aalst` stays
/// `van der aalst`.
pub fn fold_name(name: &str) -> String {
    static NOT_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"[^\p{L}{WS}-]+"));
    static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| re(r"[{WS}-]+"));
    let folded = fold_text(&strip_markup(name));
    let letters = NOT_NAME.replace_all(&folded, "");
    trim(&SEPARATORS.replace_all(&letters, " ")).to_string()
}

const PARTICLES: [&str; 17] = [
    "van", "von", "der", "den", "de", "del", "della", "di", "da", "du", "dos", "la", "le", "ten",
    "ter", "jr", "sr",
];

fn significant(name: &str) -> Vec<&str> {
    name.split(' ')
        .filter(|w| w.encode_utf16().count() > 1 && !PARTICLES.contains(w))
        .collect()
}

/// Two folded surnames match when the significant words (particles dropped) of one are a
/// subset of the other's: `van der aalst` ~ `aalst`, `garcia marquez` ~ `garcia`.
pub fn names_match(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let sa = significant(a);
    let sb = significant(b);
    if sa.is_empty() || sb.is_empty() {
        return false;
    }
    let (small, large) = if sa.len() <= sb.len() {
        (sa, sb)
    } else {
        (sb, sa)
    };
    small.iter().all(|w| large.contains(w))
}
