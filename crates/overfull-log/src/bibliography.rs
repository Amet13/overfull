//! Errors in typeset bibliography entries, ported from `packages/core/src/log/bibliography.ts`.
//!
//! LaTeX reports them at the `.bbl` line (BibTeX) or at a `.tex` line near
//! `\printbibliography` (biblatex), where the author cannot fix anything.
//! [`attribute_bibliography`] points them at the `.bib` entry instead.

use crate::text::{WS, is_js_space, re, trim};
use overfull_bib::parse_bib;
use overfull_model::{Location, Problem};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// A `.tex` source: project-relative path and text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TexFile {
    pub path: String,
    pub content: String,
}

/// What attribution reads besides the problems.
#[derive(Debug, Clone, Default)]
pub struct BibliographySources {
    /// The `.bbl` LaTeX read: project-relative path and text.
    pub bbl: Option<(String, String)>,
    /// The project's `.bib` files as (file, text).
    pub bibs: Vec<(String, String)>,
    /// The `.tex` sources, to find where the bibliography is printed.
    pub tex_files: Option<Vec<TexFile>>,
}

struct BblEntry {
    key: String,
    line: u32,
    offset: usize,
}

/// Entries in the order of the file; line numbers are counted in one pass.
fn bbl_entries(text: &str) -> Vec<BblEntry> {
    // Bounds count characters here and UTF-16 units in the TypeScript; they differ only for
    // a label over 2000 or a key over 1000 characters containing astral characters.
    let pattern = format!(
        r"\\(?:bibitem[{WS}]*(?:\[[^\[\]]{{0,2000}}\][{WS}]*)?\{{([^{{}}\\]{{1,1000}})\}}|entry[{WS}]*\{{([^{{}}\\]{{1,1000}})\}})"
    );
    let regex = Regex::new(&pattern).expect("valid pattern");
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0;
    let mut line = 1u32;
    for caps in regex.captures_iter(text) {
        let whole = caps.get(0).expect("whole match");
        let raw = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map_or("", |m| m.as_str());
        let key = trim(raw);
        if key.is_empty() {
            continue;
        }
        while pos < whole.start() {
            if bytes[pos] == b'\n' {
                line += 1;
            }
            pos += 1;
        }
        out.push(BblEntry {
            key: key.to_string(),
            offset: whole.start(),
            line,
        });
    }
    out
}

/// The last entry whose position is at most `value` (entries are sorted by it).
fn last_at_or_before(entries: &[BblEntry], value: usize, by_line: bool) -> Option<&BblEntry> {
    let n = entries.partition_point(|e| {
        if by_line {
            e.line as usize <= value
        } else {
            e.offset <= value
        }
    });
    n.checked_sub(1).map(|i| &entries[i])
}

/// `%` comments removed (`\%` kept), line structure preserved.
fn strip_comments(content: &str) -> String {
    content
        .split('\n')
        .map(|line| {
            let mut chars = line.char_indices();
            while let Some((i, c)) = chars.next() {
                if c == '\\' {
                    chars.next();
                } else if c == '%' {
                    return &line[..i];
                }
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where the bibliography is printed in the sources: (file, line).
fn printed_places(files: &[TexFile]) -> Vec<(String, u32)> {
    let regex = re(
        r"\\(?:printbibliography|bibliography[{WS}]*\{|begin[{WS}]*\{thebibliography\}|printbibheading)",
    );
    let mut out = Vec::new();
    for file in files {
        let src = strip_comments(&file.content);
        let bytes = src.as_bytes();
        let mut pos = 0;
        let mut line = 1u32;
        for m in regex.find_iter(&src) {
            // The lookahead `(?![A-Za-z@])` of the TypeScript pattern.
            if src[m.end()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '@')
            {
                continue;
            }
            while pos < m.start() {
                if bytes[pos] == b'\n' {
                    line += 1;
                }
                pos += 1;
            }
            out.push((file.path.clone(), line));
        }
    }
    out
}

fn strip_trailing_specials(s: &str) -> &str {
    let t = s.trim_end_matches(|c: char| {
        is_js_space(c) || matches!(c, '&' | '_' | '^' | '#' | '$' | '%' | '\\')
    });
    trim(t)
}

fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The text TeX showed as the offending argument (`<argument> Speedups in R&`).
fn argument_snippet(evidence: Option<&str>) -> Option<String> {
    let line = evidence?.split(is_line_break).find_map(|l| {
        l.strip_prefix("<argument> ")
            .filter(|rest| !rest.is_empty())
    })?;
    let text = strip_trailing_specials(line);
    (text.encode_utf16().count() >= 8).then(|| text.to_string())
}

fn same_file(a: &str, b: &str) -> bool {
    let strip = |s: &str| s.strip_prefix("./").unwrap_or(s).to_string();
    let last = |s: &str| s.rsplit('/').next().unwrap_or("").to_string();
    strip(a) == strip(b) || last(a) == last(b)
}

/// JavaScript truthiness of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Returns problems whose cause is a bibliography entry rewritten to point at the `.bib`
/// entry: `location` is the entry in its `.bib` file, `data.bibKey` the key, and the message
/// says "in the bibliography entry `<key>`". Other problems are returned unchanged.
#[must_use]
pub fn attribute_bibliography(problems: Vec<Problem>, src: &BibliographySources) -> Vec<Problem> {
    let Some((bbl_path, bbl_text)) = &src.bbl else {
        return problems;
    };
    let entries = bbl_entries(bbl_text);
    if entries.is_empty() {
        return problems;
    }
    let mut bib_index: Option<HashMap<String, (String, u32)>> = None;
    let mut printed: Option<Vec<(String, u32)>> = None;
    problems
        .into_iter()
        .map(|p| {
            if p.data
                .as_ref()
                .and_then(|d| d.get("bibKey"))
                .is_some_and(truthy)
            {
                return p;
            }
            let located = p.location.as_ref().and_then(|l| {
                Some((
                    l.file.as_deref().filter(|f| !f.is_empty())?,
                    l.line.filter(|n| *n != 0)?,
                ))
            });
            let mut key: Option<String> = None;
            if let Some((file, line)) = located {
                if same_file(file, bbl_path) {
                    key = last_at_or_before(&entries, line as usize, true).map(|e| e.key.clone());
                } else {
                    let places = printed.get_or_insert_with(|| {
                        src.tex_files
                            .as_deref()
                            .map(printed_places)
                            .unwrap_or_default()
                    });
                    if places.iter().any(|(f, l)| same_file(f, file) && line >= *l) {
                        // biblatex typesets the entries at \printbibliography, so TeX reports
                        // that line; the argument TeX showed finds the entry.
                        if let Some(at) = argument_snippet(p.evidence.as_deref())
                            .and_then(|snippet| bbl_text.find(&snippet))
                        {
                            key = last_at_or_before(&entries, at, false).map(|e| e.key.clone());
                        }
                    }
                }
            }
            let Some(key) = key else {
                return p;
            };
            let index = bib_index.get_or_insert_with(|| {
                let mut map = HashMap::new();
                for (file, text) in &src.bibs {
                    for e in parse_bib(text) {
                        map.entry(e.key).or_insert((file.clone(), e.line));
                    }
                }
                map
            });
            let mut out = p.clone();
            out.message = format!("{} in the bibliography entry `{key}`", p.message);
            if let Some((file, line)) = index.get(&key) {
                out.location = Some(Location {
                    file: Some(file.clone()),
                    line: Some(*line),
                    ..Location::default()
                });
            }
            let mut data: Map<String, Value> = p.data.clone().unwrap_or_default();
            data.insert("bibKey".into(), Value::String(key));
            if let Some(loc) = &p.location {
                data.insert(
                    "reportedAt".into(),
                    serde_json::to_value(loc).unwrap_or(Value::Null),
                );
            }
            out.data = Some(data);
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use overfull_model::{CheckId, Severity};
    use serde_json::json;

    const BIBTEX_BBL: &str = "\\begin{thebibliography}{2}\n\n\\bibitem{lamport1978time}\nL.~Lamport.\n\\newblock Time, clocks, and the ordering of events.\n\\newblock {\\em CACM}, 1978.\n\n\\bibitem[Smith(2020)]{smith2020speed}\nJ.~Smith.\n\\newblock Speedups in R&D pipelines.\n\\newblock 2020.\n\n\\end{thebibliography}\n";
    const BIBLATEX_BBL: &str = "\\refsection{0}\n  \\datalist[entry]{nty/global//global/global}\n    \\entry{knuth1984}{book}{}\n      \\field{title}{The TeXbook}\n    \\endentry\n    \\entry{smith2020speed}{article}{}\n      \\field{title}{Speedups in R&D pipelines}\n    \\endentry\n  \\enddatalist\n\\endrefsection\n";

    fn bibs() -> Vec<(String, String)> {
        vec![
            ("refs/a.bib".into(), "@article{lamport1978time, title = {Time}, year = {1978}}\n".into()),
            ("refs/b.bib".into(), "\n\n@misc{smith2020speed, title = {Speedups in R\\&D pipelines}, year = {2020}}\n@book{knuth1984, title = {The TeXbook}}\n".into()),
        ]
    }

    fn tex() -> Vec<TexFile> {
        vec![TexFile {
            path: "main.tex".into(),
            content: format!(
                "{}\\printbibliography\n\\end{{document}}\n",
                "\n".repeat(39)
            ),
        }]
    }

    fn problem(file: &str, line: u32, evidence: Option<&str>) -> Problem {
        Problem {
            rule: "misplaced-alignment-tab".into(),
            check: CheckId::Build,
            severity: Severity::Error,
            message: "Misplaced alignment tab character &".into(),
            location: Some(Location {
                file: Some(file.into()),
                line: Some(line),
                ..Location::default()
            }),
            detail: None,
            fix: None,
            related: None,
            evidence: evidence.map(Into::into),
            data: None,
        }
    }

    fn src(bbl: &str, with_tex: bool) -> BibliographySources {
        BibliographySources {
            bbl: Some(("main.bbl".into(), bbl.into())),
            bibs: bibs(),
            tex_files: with_tex.then(tex),
        }
    }

    fn loc(p: &Problem) -> (String, u32) {
        let l = p.location.as_ref().unwrap();
        (l.file.clone().unwrap(), l.line.unwrap())
    }

    #[test]
    fn bibtex_error_moves_to_the_entry_above() {
        let out = attribute_bibliography(
            vec![problem("./main.bbl", 11, None)],
            &src(BIBTEX_BBL, false),
        );
        let p = &out[0];
        assert_eq!(
            p.message,
            "Misplaced alignment tab character & in the bibliography entry `smith2020speed`"
        );
        assert_eq!(loc(p), ("refs/b.bib".into(), 3));
        let data = p.data.as_ref().unwrap();
        assert_eq!(data["bibKey"], "smith2020speed");
        assert_eq!(
            data["reportedAt"],
            json!({"file": "./main.bbl", "line": 11})
        );
    }

    #[test]
    fn bibtex_first_entry() {
        let out =
            attribute_bibliography(vec![problem("main.bbl", 5, None)], &src(BIBTEX_BBL, false));
        assert_eq!(out[0].data.as_ref().unwrap()["bibKey"], "lamport1978time");
        assert_eq!(loc(&out[0]), ("refs/a.bib".into(), 1));
    }

    #[test]
    fn biblatex_matches_through_the_argument() {
        let ev = "! Misplaced alignment tab character &.\n<argument> Speedups in R&\n";
        let out = attribute_bibliography(
            vec![problem("main.tex", 40, Some(ev))],
            &src(BIBLATEX_BBL, true),
        );
        assert_eq!(out[0].data.as_ref().unwrap()["bibKey"], "smith2020speed");
        assert_eq!(loc(&out[0]), ("refs/b.bib".into(), 3));
    }

    #[test]
    fn biblatex_before_print_keeps_its_place() {
        let ev = "! Misplaced alignment tab character &.\n<argument> Speedups in R&\n";
        let body = problem("main.tex", 12, Some(ev));
        assert_eq!(
            attribute_bibliography(vec![body.clone()], &src(BIBLATEX_BBL, true)),
            vec![body]
        );
        let at_print = problem("main.tex", 40, Some(ev));
        assert_eq!(
            attribute_bibliography(vec![at_print.clone()], &src(BIBLATEX_BBL, false)),
            vec![at_print]
        );
        let other = problem("intro.tex", 90, Some(ev));
        assert_eq!(
            attribute_bibliography(vec![other.clone()], &src(BIBLATEX_BBL, true)),
            vec![other]
        );
    }

    #[test]
    fn large_bbl_is_linear() {
        let bbl: String = (0..20_000)
            .map(|i| format!("\\bibitem{{k{i}}}\nA.~Author.\n\\newblock Title {i}.\n"))
            .collect::<Vec<_>>()
            .join("\n");
        let problems: Vec<Problem> = (0..2000)
            .map(|i| problem("main.bbl", 4 * (i * 10) + 2, None))
            .collect();
        let s = BibliographySources {
            bbl: Some(("main.bbl".into(), bbl)),
            ..BibliographySources::default()
        };
        let out = attribute_bibliography(problems, &s);
        assert_eq!(out[1].data.as_ref().unwrap()["bibKey"], "k10");
        assert_eq!(out[1999].data.as_ref().unwrap()["bibKey"], "k19990");
    }

    #[test]
    fn untied_problems_are_left_alone() {
        let input = vec![
            problem("main.tex", 3, Some("<argument> short")),
            problem("main.tex", 9, None),
        ];
        assert_eq!(
            attribute_bibliography(input.clone(), &src(BIBLATEX_BBL, false)),
            input
        );
    }

    #[test]
    fn missing_bib_keeps_the_location_and_no_bbl_changes_nothing() {
        let s = BibliographySources {
            bbl: Some(("main.bbl".into(), BIBTEX_BBL.into())),
            ..BibliographySources::default()
        };
        let out = attribute_bibliography(vec![problem("main.bbl", 11, None)], &s);
        assert_eq!(out[0].data.as_ref().unwrap()["bibKey"], "smith2020speed");
        assert_eq!(loc(&out[0]), ("main.bbl".into(), 11));
        let untouched = vec![problem("main.bbl", 11, None)];
        let no_bbl = BibliographySources {
            bibs: bibs(),
            ..BibliographySources::default()
        };
        assert_eq!(
            attribute_bibliography(untouched.clone(), &no_bbl),
            untouched
        );
        assert_eq!(
            attribute_bibliography(untouched.clone(), &src("no entries", false)),
            untouched
        );
    }

    #[test]
    fn already_attributed_is_kept() {
        let mut once = problem("main.bbl", 11, None);
        once.data = Some(json!({"bibKey": "x"}).as_object().unwrap().clone());
        assert_eq!(
            attribute_bibliography(vec![once.clone()], &src(BIBTEX_BBL, false)),
            vec![once]
        );
    }
}
