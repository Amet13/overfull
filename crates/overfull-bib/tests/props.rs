//! Property tests: odd input must never panic the BibTeX and TeX-to-text code.

use overfull_bib::{
    format_bib_entry, parse_bib, parse_bib_with_issues, parse_names, reference_report, tex_to_plain,
};
use proptest::prelude::*;

/// Text that looks like BibTeX: braces, quotes, `@`, `%` and macros, mixed with plain words.
fn bibish() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("@article{".to_string()),
            Just("@string{".to_string()),
            Just("@comment{".to_string()),
            Just("{".to_string()),
            Just("}".to_string()),
            Just("\"".to_string()),
            Just(",".to_string()),
            Just("=".to_string()),
            Just("#".to_string()),
            Just("%".to_string()),
            Just("\\".to_string()),
            Just("\\'e".to_string()),
            Just("\\textbf{".to_string()),
            Just("author".to_string()),
            Just("title".to_string()),
            Just(" and ".to_string()),
            "[a-zA-Z0-9 .:\u{e9}\u{4e2d}]{0,8}",
        ],
        0..40,
    )
    .prop_map(|parts| parts.concat())
}

proptest! {
    #[test]
    fn parse_bib_never_panics(text in bibish()) {
        let result = parse_bib_with_issues(&text);
        prop_assert_eq!(parse_bib(&text).len(), result.entries.len());
        for entry in &result.entries {
            let _ = format_bib_entry(entry);
        }
    }

    #[test]
    fn parse_bib_never_panics_on_any_text(text in any::<String>()) {
        let _ = parse_bib(&text);
    }

    #[test]
    fn reference_report_never_panics(text in bibish()) {
        let _ = reference_report(&text);
    }

    #[test]
    fn names_and_tex_never_panic(text in bibish()) {
        let _ = parse_names(Some(&text));
        let _ = tex_to_plain(&text);
    }

    #[test]
    fn tex_to_plain_is_stable_on_plain_words(words in "[a-zA-Z0-9 ]{0,40}") {
        let once = tex_to_plain(&words);
        prop_assert_eq!(tex_to_plain(&once), once);
    }
}
