//! Mechanical fixes for build problems (`packages/core/src/fix/index.ts`): a fixer turns
//! one problem into exact edits of the source, or says why it cannot.

use overfull_model::Problem;
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::scan::{ALIGN, MATH, RAW, classify};

/// One replacement in one file: `old` must still be at `start` when it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edit {
    /// Path relative to the project root.
    pub file: String,
    /// UTF-16 offsets, `end` exclusive.
    pub start: usize,
    pub end: usize,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Patch {
    pub rule: String,
    pub file: String,
    pub line: u32,
    pub edits: Vec<Edit>,
    /// The edits as a unified diff against the original file.
    pub diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub rule: String,
    /// Why there is no change: `no mechanical fix` or what stopped a fixer.
    pub reason: String,
    pub count: u32,
}

pub const NO_FIX: &str = "no mechanical fix";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Proposal {
    pub patches: Vec<Patch>,
    pub skipped: Vec<Skipped>,
    /// Indices into the problem list that a patch covers.
    pub fixed: Vec<usize>,
}

struct Raw {
    start: usize,
    end: usize,
    text: String,
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn text(src: &[u16], from: usize, to: usize) -> String {
    let to = to.min(src.len());
    let from = from.min(to);
    String::from_utf16_lossy(&src[from..to])
}

/// Offsets of the line `n` (1-based) of `src`, without its line break.
fn line_range(src: &[u16], n: u32) -> Option<(usize, usize)> {
    let nl = |from: usize| src[from..].iter().position(|&c| c == 10).map(|p| p + from);
    let mut from = 0;
    for _ in 1..n {
        from = nl(from)? + 1;
    }
    Some((from, nl(from).unwrap_or(src.len())))
}

/// Escapes each `ch` that is running text on the problem's line.
fn escape_in_text(ch: u8, skip: u8, src: &[u16], line: u32) -> Result<Vec<Raw>, String> {
    let Some((from, to)) = line_range(src, line) else {
        return Err("the line is not in the file".to_string());
    };
    let flags = classify(src);
    let mut edits = Vec::new();
    for k in from..to {
        if src[k] != u16::from(ch) || flags[k] & skip != 0 {
            continue;
        }
        if k > 0 && src[k - 1] == u16::from(b'\\') {
            continue;
        }
        edits.push(Raw {
            start: k,
            end: k + 1,
            text: format!("\\{}", ch as char),
        });
    }
    if edits.is_empty() {
        Err(format!("no `{}` in running text on that line", ch as char))
    } else {
        Ok(edits)
    }
}

fn fixer(rule: &str, src: &[u16], line: u32) -> Option<Result<Vec<Raw>, String>> {
    match rule {
        "misplaced-alignment-tab" => Some(escape_in_text(b'&', RAW | MATH | ALIGN, src, line)),
        "missing-dollar" => Some(escape_in_text(b'_', RAW | MATH, src, line)),
        _ => None,
    }
}

/// The rules that have a fixer.
pub fn fixable_rules() -> Vec<String> {
    vec![
        "misplaced-alignment-tab".to_string(),
        "missing-dollar".to_string(),
    ]
}

/// A unified diff of `from` and `to`, which have the same number of lines.
pub fn unified_diff(file: &str, from: &str, to: &str, context: usize) -> String {
    let mut a: Vec<&str> = from.split('\n').collect();
    let mut b: Vec<&str> = to.split('\n').collect();
    // A final line break is not an empty last line.
    if a.last() == Some(&"") && b.last() == Some(&"") {
        a.pop();
        b.pop();
    }
    let changed: Vec<usize> = (0..a.len()).filter(|&k| a.get(k) != b.get(k)).collect();
    if changed.is_empty() {
        return String::new();
    }
    let mut out = vec![format!("--- a/{file}"), format!("+++ b/{file}")];
    let mut k = 0;
    while k < changed.len() {
        let mut last = changed[k];
        let mut n = k + 1;
        while n < changed.len() && changed[n] - last <= 2 * context {
            last = changed[n];
            n += 1;
        }
        let first = changed[k];
        let start = first.saturating_sub(context);
        let end = (a.len() - 1).min(last + context);
        out.push(format!(
            "@@ -{},{} +{},{} @@",
            start + 1,
            end - start + 1,
            start + 1,
            end - start + 1
        ));
        for r in start..=end {
            if a[r] == b[r] {
                out.push(format!(" {}", a[r]));
            } else {
                out.push(format!("-{}", a[r]));
                out.push(format!("+{}", b[r]));
            }
        }
        k = n;
    }
    format!("{}\n", out.join("\n"))
}

/// The text with `edits` applied (all of one file, not overlapping), or `None` if one no
/// longer fits.
pub fn apply_edits(src: &str, edits: &[Edit]) -> Option<String> {
    let src = units(src);
    apply_units(&src, edits)
}

fn apply_units(src: &[u16], edits: &[Edit]) -> Option<String> {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|e| e.start);
    let mut out = String::new();
    let mut at = 0usize;
    for e in sorted {
        if e.start < at || text(src, e.start, e.end) != e.old {
            return None;
        }
        out.push_str(&text(src, at, e.start));
        out.push_str(&e.new);
        at = e.end;
    }
    out.push_str(&text(src, at, src.len()));
    Some(out)
}

static TEX_FILE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i-u)\.tex$").expect("valid pattern"));

/// Patches for the problems that have a fixer. `read` gives a file's text (`None` when it
/// cannot be read, for a path outside the project or one that is not a plain file). One
/// patch per rule and line; the problems it covers are in `fixed`.
pub fn propose_fixes(problems: &[Problem], read: &dyn Fn(&str) -> Option<String>) -> Proposal {
    let mut patches: Vec<Patch> = Vec::new();
    let mut fixed = Vec::new();
    let mut skipped: Vec<Skipped> = Vec::new();
    let mut skip = |rule: &str, reason: &str| {
        if let Some(have) = skipped
            .iter_mut()
            .find(|s| s.rule == rule && s.reason == reason)
        {
            have.count += 1;
        } else {
            skipped.push(Skipped {
                rule: rule.to_string(),
                reason: reason.to_string(),
                count: 1,
            });
        }
    };
    let mut done: HashMap<(String, String, u32), Option<()>> = HashMap::new();
    for (index, p) in problems.iter().enumerate() {
        let known = matches!(
            p.rule.as_str(),
            "misplaced-alignment-tab" | "missing-dollar"
        );
        if !known {
            skip(&p.rule, NO_FIX);
            continue;
        }
        let loc = p.location.as_ref();
        let file = loc.and_then(|l| l.file.as_deref()).unwrap_or("");
        let line = loc.and_then(|l| l.line).unwrap_or(0);
        if file.is_empty() || line == 0 || !TEX_FILE.is_match(file) {
            skip(&p.rule, "the problem has no line in a .tex file");
            continue;
        }
        let key = (p.rule.clone(), file.to_string(), line);
        if let Some(have) = done.get(&key) {
            if have.is_some() {
                fixed.push(index);
            } else {
                skip(&p.rule, "no change was found");
            }
            continue;
        }
        let Some(source) = read(file) else {
            done.insert(key, None);
            skip(&p.rule, "the file cannot be read");
            continue;
        };
        let src = units(&source);
        let result = fixer(&p.rule, &src, line).expect("a known rule");
        let raws = match result {
            Ok(raws) => raws,
            Err(reason) => {
                done.insert(key, None);
                skip(&p.rule, &reason);
                continue;
            }
        };
        let edits: Vec<Edit> = raws
            .into_iter()
            .map(|r| Edit {
                file: file.to_string(),
                start: r.start,
                end: r.end,
                old: text(&src, r.start, r.end),
                new: r.text,
            })
            .collect();
        let result_text = apply_units(&src, &edits).expect("fixer edits fit");
        patches.push(Patch {
            rule: p.rule.clone(),
            file: file.to_string(),
            line,
            edits,
            diff: unified_diff(file, &source, &result_text, 3),
        });
        done.insert(key, Some(()));
        fixed.push(index);
    }
    Proposal {
        patches,
        skipped,
        fixed,
    }
}
