//! BibTeX and biblatex support, ported from `packages/core/src/bib`
//! (docs/design/rust-rewrite.md, phase 2): the parser, name splitting, TeX-to-text,
//! cited keys from `.aux`/`.bcf` files and entry formatting.

pub mod cited;
pub mod format;
pub mod names;
pub mod parse;
pub mod tex;
mod tex_data;
mod text;

pub use cited::{cited_keys, cites_all};
pub use format::format_bib_entry;
pub use names::{PersonName, parse_names};
pub use parse::{BibEntry, BibParseIssue, BibParseResult, parse_bib, parse_bib_with_issues};
pub use tex::tex_to_plain;

/// Everything the TypeScript reference computes for a text, as JSON: the parse result with its
/// issues, the names, the plain text and the formatted form of every entry, and the cited keys
/// read as an `.aux` file. The shape is fixed by `scripts/bib-fuzz.mjs`; it is the oracle of
/// the differential runs and of `tests/golden/bib`.
pub fn reference_report(text: &str) -> serde_json::Value {
    use serde_json::{Map, Value, json};
    let parsed = parse_bib_with_issues(text);
    let mut names = Vec::new();
    let mut plain = Vec::new();
    let mut formatted = Vec::new();
    for entry in &parsed.entries {
        names.push(json!({
            "author": parse_names(entry.get("author")),
            "editor": parse_names(entry.get("editor")),
        }));
        let mut fields = Map::new();
        for (name, value) in &entry.fields {
            fields.insert(name.clone(), Value::String(tex_to_plain(value)));
        }
        plain.push(Value::Object(fields));
        formatted.push(format_bib_entry(entry));
    }
    json!({
        "parsed": parsed,
        "names": names,
        "plain": plain,
        "formatted": formatted,
        "cited": cited_keys(text),
        "citesAll": cites_all(text),
    })
}
