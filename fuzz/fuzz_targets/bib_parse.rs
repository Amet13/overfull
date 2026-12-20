#![no_main]
use libfuzzer_sys::fuzz_target;
use overfull_bib::{format_bib_entry, parse_bib_with_issues, parse_names, tex_to_plain};

fuzz_target!(|data: &str| {
    let parsed = parse_bib_with_issues(data);
    for entry in &parsed.entries {
        let _ = format_bib_entry(entry);
    }
    let _ = parse_names(Some(data));
    let _ = tex_to_plain(data);
});
