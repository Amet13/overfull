//! Cache keys and freshness of the reference lookups, ported from
//! `packages/core/src/refs/cache.ts`, plus the hex SHA-256 of `sha256.ts`.

use crate::jsnum::js_string;
use crate::normalize::normalize_title;
use std::fmt::Write;

const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// `doi:<lower-cased DOI>`.
#[must_use]
pub fn doi_cache_key(doi: &str) -> String {
    format!("doi:{}", doi.to_lowercase())
}

/// `arxiv:<id without a trailing version>`; the TypeScript is `replace(/v\d+$/, '')`.
#[must_use]
pub fn arxiv_cache_key(id: &str) -> String {
    let without_digits = id.trim_end_matches(|c: char| c.is_ascii_digit());
    let stripped = if without_digits.len() < id.len() {
        without_digits.strip_suffix('v').unwrap_or(id)
    } else {
        id
    };
    format!("arxiv:{stripped}")
}

/// `title:<normalized title>|<year>`; `is_tex` when the title comes from a .bib file.
#[must_use]
pub fn title_cache_key(title: &str, year: Option<f64>, is_tex: bool) -> String {
    let year = match year {
        None => String::new(),
        Some(y) if y.is_nan() => "NaN".to_string(),
        Some(y) if y.is_infinite() => (if y > 0.0 { "Infinity" } else { "-Infinity" }).to_string(),
        Some(y) => js_string(y),
    };
    format!("title:{}|{year}", normalize_title(title, is_tex))
}

/// Lifetimes in days of cached answers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CacheMaxAge {
    /// A negative answer (DOI missing, no arXiv paper, empty search).
    pub negative: f64,
    /// A positive answer (a record).
    pub positive: f64,
}

/// What `RefsOptions.cacheMaxAgeDays` may hold: a number sets both lifetimes, an object
/// sets the ones it names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MaxAgeOption {
    Unset,
    Days(f64),
    Partial {
        negative: Option<f64>,
        positive: Option<f64>,
    },
}

/// A positive record stays valid 30 days, a "does not exist" answer only 1 day.
#[must_use]
pub fn cache_max_age(option: MaxAgeOption) -> CacheMaxAge {
    let default = CacheMaxAge {
        negative: 1.0,
        positive: 30.0,
    };
    match option {
        MaxAgeOption::Unset => default,
        MaxAgeOption::Days(days) => CacheMaxAge {
            negative: days,
            positive: days,
        },
        MaxAgeOption::Partial { negative, positive } => CacheMaxAge {
            negative: negative.unwrap_or(default.negative),
            positive: positive.unwrap_or(default.positive),
        },
    }
}

/// True when a value stored at `cached_at` (ms since the epoch) is still valid. An entry
/// without a usable timestamp is kept when positive and re-fetched when negative.
#[must_use]
pub fn is_fresh(cached_at: Option<f64>, negative: bool, max_age: CacheMaxAge, now: f64) -> bool {
    let Some(at) = cached_at.filter(|at| at.is_finite()) else {
        return !negative;
    };
    let days = if negative {
        max_age.negative
    } else {
        max_age.positive
    };
    now - at <= days * DAY_MS
}

const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Hex SHA-256 of the UTF-8 bytes of `text`.
#[must_use]
#[allow(clippy::many_single_char_names)]
pub fn sha256_hex(text: &str) -> String {
    let msg = text.as_bytes();
    let bit_len = (msg.len() as u64) * 8;
    let total = (msg.len() + 9).div_ceil(64) * 64;
    let mut buf = vec![0u8; total];
    buf[..msg.len()].copy_from_slice(msg);
    buf[msg.len()] = 0x80;
    buf[total - 8..].copy_from_slice(&bit_len.to_be_bytes());
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    for block in buf.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }
    h.iter().fold(String::new(), |mut hex, x| {
        let _ = write!(hex, "{x:08x}");
        hex
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn arxiv_versions_are_dropped() {
        assert_eq!(arxiv_cache_key("1706.03762v5"), "arxiv:1706.03762");
        assert_eq!(arxiv_cache_key("1706.03762"), "arxiv:1706.03762");
        assert_eq!(arxiv_cache_key("v1v2"), "arxiv:v1");
        assert_eq!(arxiv_cache_key("12"), "arxiv:12");
    }
}
