//! The accessibility source scan, ported from `figureAltSourceProblems` of
//! `packages/core/src/pdf/accessibility.ts`: `\includegraphics` and `tikzpicture` without
//! `alt=` (or `artifact`), with file and line. It lives here because it needs the LaTeX
//! scanning layer of this crate; `overfull-pdf` takes the result as precomputed input.

use crate::tex::{
    LineCounter, TexFile, find_commands, find_in_window, is_js_space, skip_blanks, strip_comments,
};
use fancy_regex::Regex;
use overfull_model::{CheckId, Location, Problem, Severity, code_point_column};
use overfull_pdf::FIGURE_ALT_FIX;
use serde_json::{Map, Value};
use std::sync::LazyLock;

const WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

static ALT_KEY: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(&format!(
        r"(?:^|[,{WS}])(?:alt[{WS}]*=|artifact(?![A-Za-z0-9_]))"
    ))
    .expect("alt key pattern")
});

static BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    crate::fancy::new(&format!(r"\\begin[{WS}]*\{{tikzpicture\}}")).expect("tikzpicture pattern")
});

/// True when a key list such as `width=3cm, alt={A bar chart}` sets `alt` or `artifact`.
fn has_alt_key(options: Option<&str>) -> bool {
    options.is_some_and(|o| ALT_KEY.is_match(o).unwrap_or(false))
}

fn problem(
    severity: Severity,
    message: String,
    location: Location,
    data: Map<String, Value>,
) -> Problem {
    Problem {
        rule: "figure-missing-alt".into(),
        check: CheckId::Accessibility,
        severity,
        message,
        location: Some(location),
        detail: None,
        fix: Some(FIGURE_ALT_FIX.into()),
        related: None,
        evidence: None,
        data: Some(data),
    }
}

fn line_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `\includegraphics` and `tikzpicture` environments without alt text, comments ignored.
#[must_use]
pub fn figure_alt_source_problems(files: &[TexFile], severity: Severity) -> Vec<Problem> {
    let mut problems = Vec::new();
    for u in find_commands(files, &["includegraphics"]) {
        if has_alt_key(u.optional.as_deref()) {
            continue;
        }
        let arg = u.arg.trim_matches(is_js_space);
        let mut data = Map::new();
        data.insert("kind".into(), Value::String("includegraphics".into()));
        data.insert("file".into(), Value::String(arg.to_string()));
        problems.push(problem(
            severity,
            format!("`\\includegraphics{{{arg}}}` has no alt text"),
            Location {
                file: Some(u.file.clone()),
                line: Some(line_u32(u.line)),
                ..Location::default()
            },
            data,
        ));
    }
    for f in files {
        let src = strip_comments(&f.content);
        let b = src.as_bytes();
        let mut lines = LineCounter::new(&src);
        for m in BEGIN.find_iter(&src).map_while(Result::ok) {
            let i = skip_blanks(b, m.end());
            let mut options = None;
            if b.get(i) == Some(&b'[')
                && let Some(close) = find_in_window(&src, i, b']')
                && close > i
            {
                options = Some(&src[i + 1..close]);
            }
            if has_alt_key(options) {
                continue;
            }
            let at = m.start();
            let start = src[..at].rfind('\n').map_or(0, |p| p + 1);
            let nl = src[at..].find('\n').map_or(src.len(), |p| at + p);
            let text = &src[start..nl];
            let end = m.end().min(nl);
            let line = line_u32(lines.at(at));
            let mut data = Map::new();
            data.insert("kind".into(), Value::String("tikzpicture".into()));
            problems.push(problem(
                severity,
                "`tikzpicture` has no alt text".into(),
                Location {
                    file: Some(f.path.clone()),
                    line: Some(line),
                    column: Some(code_point_column(text, at - start)),
                    end_line: Some(line),
                    end_column: Some(code_point_column(text, end - start)),
                    page: None,
                },
                data,
            ));
        }
    }
    problems
}
