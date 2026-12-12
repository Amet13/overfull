//! Text helpers of `@overfull/core/text` (`report/shared.ts`): `oneLine`, `safeLines` and the
//! GitHub Actions neutralizer.

use regex::Regex;
use std::sync::OnceLock;

/// Characters `UNSAFE_CHARS` removes: C0/C1 controls (not TAB or LF), DEL and bidi overrides.
fn is_unsafe(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_break(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Line breaks become spaces (a run becomes one space); other control characters and bidi
/// overrides are removed.
#[must_use]
pub fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_break = false;
    for c in s.chars() {
        if is_break(c) {
            if !in_break {
                out.push(' ');
            }
            in_break = true;
            continue;
        }
        in_break = false;
        if !is_unsafe(c) {
            out.push(c);
        }
    }
    out
}

/// Splits on CRLF or any single line break, each line made safe.
#[must_use]
pub fn safe_lines(s: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if is_break(c) {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            lines.push(one_line(&cur));
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    lines.push(one_line(&cur));
    lines
}

const RUNNER_WS: &str = r"[ \t\n\x0B\x0C\r\x{85}\x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

fn command_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(r"(^|[\r\n])({RUNNER_WS}*?)(::|##\[)")).expect("static pattern")
    })
}

/// A line may not start with `::` or `##[` (a workflow command): a zero-width space goes in front.
#[must_use]
pub fn neutralize_workflow_commands(text: &str) -> String {
    let mut out = text.to_string();
    loop {
        let next = command_re()
            .replace_all(&out, |c: &regex::Captures| {
                format!("{}{}\u{200b}{}", &c[1], &c[2], &c[3])
            })
            .into_owned();
        if next == out {
            return out;
        }
        out = next;
    }
}

/// Leading whitespace the Actions runner trims before it looks for a command.
pub(crate) fn runner_trim_start(s: &str) -> &str {
    s.trim_start_matches(|c: char| {
        matches!(
            c,
            ' ' | '\t'
                | '\n'
                | '\u{0B}'
                | '\u{0C}'
                | '\r'
                | '\u{85}'
                | '\u{A0}'
                | '\u{1680}'
                | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    })
}

/// JavaScript whitespace (`\s`).
#[must_use]
pub fn is_js_space(c: char) -> bool {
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

/// `String.prototype.trim`.
#[must_use]
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| {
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_collapses_breaks_and_drops_controls() {
        assert_eq!(one_line("a\r\n\nb\u{1b}[31mc\u{202e}"), "a b[31mc");
    }

    #[test]
    fn neutralizes_markers_at_line_starts() {
        assert_eq!(
            neutralize_workflow_commands("::warning::x\n  ##[error]y"),
            "\u{200b}::warning::x\n  \u{200b}##[error]y"
        );
        assert_eq!(neutralize_workflow_commands("a ::b"), "a ::b");
    }

    #[test]
    fn splits_lines() {
        assert_eq!(safe_lines("a\r\nb\rc"), ["a", "b", "c"]);
    }
}
