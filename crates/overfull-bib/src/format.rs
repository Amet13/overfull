//! Entry formatting (ported from `bib/format.ts`).

use crate::parse::BibEntry;
use crate::text::trim;

const FIELD_ORDER: [&str; 14] = [
    "author",
    "editor",
    "title",
    "booktitle",
    "journal",
    "year",
    "volume",
    "number",
    "pages",
    "publisher",
    "doi",
    "url",
    "eprint",
    "archiveprefix",
];

fn order_fields(names: &[String]) -> Vec<String> {
    let mut ordered: Vec<String> = FIELD_ORDER
        .iter()
        .filter(|n| names.iter().any(|x| x == *n))
        .map(|n| (*n).to_string())
        .collect();
    let mut rest: Vec<String> = names
        .iter()
        .filter(|n| !FIELD_ORDER.contains(&n.as_str()))
        .cloned()
        .collect();
    // JavaScript's default sort compares UTF-16 code units.
    rest.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    ordered.extend(rest);
    ordered
}

/// Serializes an entry as clean, deterministic BibTeX: lowercase type and field names, a
/// fixed field order, aligned `=`, braced values, empty fields dropped.
pub fn format_bib_entry(entry: &BibEntry) -> String {
    let names: Vec<String> = entry
        .fields
        .iter()
        .map(|(name, _)| name.to_lowercase())
        .filter(|lower| !trim(entry.get(lower).unwrap_or("")).is_empty())
        .collect();
    let names = order_fields(&names);
    // `padEnd` counts UTF-16 code units.
    let units = |n: &str| n.encode_utf16().count();
    let width = names.iter().map(|n| units(n)).max().unwrap_or(0);
    let lines: Vec<String> = names
        .iter()
        .map(|n| {
            let value = trim(entry.get(n).unwrap_or(""));
            format!("  {n}{} = {{{value}}}", " ".repeat(width - units(n)))
        })
        .collect();
    let body = if lines.is_empty() {
        "\n".to_string()
    } else {
        format!("\n{},\n", lines.join(",\n"))
    };
    format!("@{}{{{},{body}}}\n", entry.kind.to_lowercase(), entry.key)
}
