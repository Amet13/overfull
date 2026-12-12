//! Cache keys and freshness of the reference lookups, ported from
//! `packages/core/src/refs/cache.ts`, plus the hex SHA-256 of `sha256.ts`.

use crate::jsnum::js_string;
use crate::normalize::normalize_title;

pub use overfull_model::sha256_hex;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arxiv_versions_are_dropped() {
        assert_eq!(arxiv_cache_key("1706.03762v5"), "arxiv:1706.03762");
        assert_eq!(arxiv_cache_key("1706.03762"), "arxiv:1706.03762");
        assert_eq!(arxiv_cache_key("v1v2"), "arxiv:v1");
        assert_eq!(arxiv_cache_key("12"), "arxiv:12");
    }
}
