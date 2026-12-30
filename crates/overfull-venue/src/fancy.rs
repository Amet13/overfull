//! Regexes with lookarounds or backreferences.

use fancy_regex::{Error, Regex, RegexBuilder};

/// Such a pattern counts at least one backtrack per position searched, so the default limit
/// (a million) is passed on a long paper and the rule then finds nothing.
const BACKTRACK_LIMIT: usize = 100_000_000;

#[allow(clippy::result_large_err)] // the error type is fancy-regex's
pub(crate) fn new(pattern: &str) -> Result<Regex, Error> {
    RegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_match_after_two_million_characters_is_found() {
        let text = format!("{}\\todo ", "a".repeat(2_000_000));
        let re = super::new(r"\\todo(?![A-Za-z])").expect("pattern");
        assert!(matches!(re.is_match(&text), Ok(true)));
    }
}
