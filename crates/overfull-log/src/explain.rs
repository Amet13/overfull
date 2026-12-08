//! Root-cause explanations for TeX errors (ported from `log/explain.ts` and
//! `log/explain-data.ts`).
//!
//! Each explainer recognises one error message and turns TeX's terse report into a
//! plain-language message, the reason, and a concrete fix, quoting the author's own text
//! where the log shows it.

use crate::data::{
    COMMAND_PACKAGES, COMMON_COMMANDS, COMMON_ENVIRONMENTS, ENVIRONMENT_PACKAGES, MATH_COMMANDS,
    NATBIB_TO_BIBLATEX, SIMPLE_EXPLANATIONS, SIUNITX_V3, THEOREM_LIKE, TIKZ_KEYS,
    UNICODE_REPLACEMENTS,
};
use crate::hints::{closest, lookup};
use crate::paths::extension;
use crate::text::{is_js_space, re, trim, truncate_units, utf16_len};
use crate::types::LogError;
use overfull_model::CheckId;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Explanation {
    pub rule: String,
    pub check: CheckId,
    pub message: String,
    pub detail: Option<String>,
    pub fix: Option<String>,
    pub data: Option<Map<String, Value>>,
}

#[derive(Debug, Default)]
pub struct ExplainContext {
    /// Packages loaded in the run (basenames of opened `.sty` files, without extension).
    pub packages: HashSet<String>,
}

type Explainer = fn(&Captures, &LogError, &ExplainContext) -> Explanation;

/// Wraps text in backticks for inline code.
fn code(text: &str) -> String {
    format!("`{text}`")
}

fn explanation(
    rule: &str,
    check: CheckId,
    message: String,
    detail: Option<String>,
    fix: Option<String>,
    data: Option<Value>,
) -> Explanation {
    Explanation {
        rule: rule.to_string(),
        check,
        message,
        detail,
        fix,
        data: data.and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        }),
    }
}

/// A `build` explanation with all parts given.
fn build(
    rule: &str,
    message: String,
    detail: impl Into<Option<String>>,
    fix: impl Into<Option<String>>,
    data: impl Into<Option<Value>>,
) -> Explanation {
    explanation(
        rule,
        CheckId::Build,
        message,
        detail.into(),
        fix.into(),
        data.into(),
    )
}

fn s(text: &str) -> String {
    text.to_string()
}

fn strip_prefix_dots(text: &str) -> &str {
    text.strip_prefix("...").unwrap_or(text)
}

/// The source line TeX was reading, reconstructed from the `l.<n>` context.
fn source_text(error: &LogError) -> String {
    match &error.source {
        None => String::new(),
        Some(src) => trim(&format!("{}{}", strip_prefix_dots(&src.before), src.after)).to_string(),
    }
}

static L_PREFIX: LazyLock<Regex> = LazyLock::new(|| re(r"^l\.[0-9]+ "));
static ARG_PREFIX: LazyLock<Regex> = LazyLock::new(|| re(r"^<[^>]*> ?"));
static TRAILING_CS: LazyLock<Regex> =
    LazyLock::new(|| re(r"\\([A-Za-z@]+|[^A-Za-z@{WS}])[{WS}]*$"));

/// The text of the first context line, without its `<argument> `/`l.12 ` label.
fn first_context_before(error: &LogError) -> String {
    let first = error.context.first().map_or("", String::as_str);
    let first = L_PREFIX.replace(first, "");
    ARG_PREFIX.replace(&first, "").into_owned()
}

/// The last control sequence at the end of `text`, e.g. `textbff` for `Our \textbff`.
fn trailing_control_sequence(text: &str) -> Option<String> {
    TRAILING_CS.captures(text).map(|m| m[1].to_string())
}

fn trailing_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| !is_js_space(*c))
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

fn leading_word(text: &str) -> &str {
    let text = text.trim_start_matches(is_js_space);
    let end = text.find(is_js_space).unwrap_or(text.len());
    &text[..end]
}

/// The whitespace-delimited word around the point where TeX stopped.
fn word_at_stop(error: &LogError) -> String {
    let Some(src) = &error.source else {
        return String::new();
    };
    let word = format!("{}{}", trailing_word(&src.before), leading_word(&src.after));
    word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')'])
        .to_string()
}

/// The tail of the source text before the stop, for "near …" quotes.
fn text_near_stop(error: &LogError) -> String {
    const LENGTH: usize = 40;
    let before = trim(strip_prefix_dots(
        error.source.as_ref().map_or("", |s| s.before.as_str()),
    ));
    let units = utf16_len(before);
    if units > LENGTH {
        let skip = units - LENGTH;
        format!("…{}", crate::text::skip_units(before, skip))
    } else {
        before.to_string()
    }
}

fn escape_specials(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars
                .peek()
                .is_some_and(|n| matches!(n, '_' | '&' | '#' | '%' | '$')) =>
            {
                out.push('\\');
                out.push(chars.next().unwrap_or_default());
            }
            '_' | '&' | '#' | '%' | '$' => {
                out.push('\\');
                out.push(c);
            }
            '^' => out.push_str("\\^{}"),
            _ => out.push(c),
        }
    }
    out
}

static LOAD_ADVICE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^([a-z][A-Za-z0-9_-]*)(.*)$"));

/// "Add `\usepackage{x}` …" for a package description such as `algorithm (or algorithm2e)`.
fn load_advice(pkg: &str) -> String {
    match LOAD_ADVICE.captures(pkg) {
        None => format!("Load {pkg}."),
        Some(m) => format!(
            "Add {}{} to the preamble.",
            code(&format!("\\usepackage{{{}}}", &m[1])),
            &m[2]
        ),
    }
}

fn has_package(ctx: &ExplainContext, name: &str) -> bool {
    ctx.packages.contains(name)
}

// ---------------------------------------------------------------------------
// Undefined control sequence

static BRACED_BACKSLASH: LazyLock<Regex> = LazyLock::new(|| re(r"\{([^{}]*\\[^{}]*)\}"));
static WINDOWS_PATH: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?:^[A-Za-z]:\\|\\[A-Za-z0-9_.-]+\\|\\[A-Za-z0-9_-]+\.[A-Za-z]{2,4}$)"));

fn windows_path_in(text: &str) -> Option<String> {
    let braced = BRACED_BACKSLASH.captures(text)?.get(1)?.as_str();
    WINDOWS_PATH.is_match(braced).then(|| braced.to_string())
}

fn undefined_in_graphics_path(path: &str) -> Explanation {
    let name = path.rsplit('\\').next().unwrap_or(path);
    build(
        "undefined-control-sequence",
        format!(
            "Backslashes in the file path {} are read as commands",
            code(path)
        ),
        "TeX treats every `\\` as the start of a command, so a Windows-style path breaks into \
         undefined commands. TeX paths always use forward slashes."
            .to_string(),
        format!(
            "Use a forward-slash path relative to the main file, e.g. {}, and copy the file into the project.",
            code(&format!("\\includegraphics{{figures/{name}}}"))
        ),
        json!({ "path": path }),
    )
}

fn natbib_advice(cs: &str, ctx: &ExplainContext) -> Option<Explanation> {
    let replacement = lookup(NATBIB_TO_BIBLATEX, cs)?;
    let command = format!("\\{cs}");
    if has_package(ctx, "biblatex") {
        return Some(build(
            "undefined-control-sequence",
            format!("{} is a natbib command, but this document uses biblatex", code(&command)),
            "biblatex has its own citation commands and does not define the natbib ones by default."
                .to_string(),
            format!(
                "Write {} instead, or load biblatex with {} to keep the natbib names.",
                code(&format!("{replacement}{{…}}")),
                code("\\usepackage[natbib=true]{biblatex}")
            ),
            json!({ "command": command, "replacement": replacement }),
        ));
    }
    if has_package(ctx, "natbib") {
        return None;
    }
    Some(build(
        "undefined-control-sequence",
        format!(
            "{} needs a citation package (natbib or biblatex)",
            code(&command)
        ),
        format!(
            "{} is not part of plain LaTeX; it is defined by natbib (and, for some names, by biblatex).",
            code(&command)
        ),
        format!(
            "Add {} to the preamble, or with biblatex write {}.",
            code("\\usepackage{natbib}"),
            code(&format!("{replacement}{{…}}"))
        ),
        json!({ "command": command, "package": "natbib" }),
    ))
}

fn siunitx_advice(cs: &str, ctx: &ExplainContext) -> Option<Explanation> {
    let command = format!("\\{cs}");
    if let Some(v3) = lookup(SIUNITX_V3, cs)
        && !has_package(ctx, "siunitx")
    {
        return Some(build(
            "undefined-control-sequence",
            format!(
                "{} comes from the siunitx package, which is not loaded",
                code(&command)
            ),
            format!(
                "{} is the siunitx version 2 name; siunitx version 3 calls it {}.",
                code(&command),
                code(v3)
            ),
            format!(
                "Add {} to the preamble and prefer the current name {}.",
                code("\\usepackage{siunitx}"),
                code(v3)
            ),
            json!({ "command": command, "package": "siunitx", "replacement": v3 }),
        ));
    }
    if ["qty", "unit", "qtyrange", "qtylist"].contains(&cs) && has_package(ctx, "siunitx") {
        return Some(build(
            "undefined-control-sequence",
            format!("{} needs siunitx version 3, but an older siunitx is installed", code(&command)),
            "siunitx version 3 (2021) introduced `\\qty` and `\\unit`; older versions only have `\\SI` and `\\si`."
                .to_string(),
            "Update TeX Live (or use the Overfull Docker image), or write `\\SI{…}{…}` and `\\si{…}`."
                .to_string(),
            json!({ "command": command, "package": "siunitx" }),
        ));
    }
    None
}

static PACKAGE_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^[a-z][A-Za-z0-9_-]*$"));

fn package_advice(cs: &str, ctx: &ExplainContext) -> Option<Explanation> {
    let command = format!("\\{cs}");
    if cs == "mathbb" || cs == "mathfrak" {
        if has_package(ctx, "amssymb") || has_package(ctx, "unicode-math") {
            return None;
        }
        return Some(build(
            "undefined-control-sequence",
            format!("{} needs the amssymb package", code(&command)),
            format!(
                "{} (blackboard bold letters such as ℝ) is not part of plain LaTeX math.",
                code(&command)
            ),
            format!(
                "Add {} to the preamble. With LuaLaTeX or XeLaTeX, {} also provides it.",
                code("\\usepackage{amssymb}"),
                code("\\usepackage{unicode-math}")
            ),
            json!({ "command": command, "package": "amssymb" }),
        ));
    }
    let pkg = lookup(COMMAND_PACKAGES, cs)?;
    let name = pkg.split(' ').next().unwrap_or(pkg);
    if PACKAGE_NAME.is_match(name) && has_package(ctx, name) {
        return None;
    }
    Some(build(
        "undefined-control-sequence",
        format!("{} needs the {pkg} package", code(&command)),
        format!(
            "{} is defined by {pkg}, which this document does not load.",
            code(&command)
        ),
        load_advice(pkg),
        json!({ "command": command, "package": pkg }),
    ))
}

fn explain_undefined_control_sequence(
    _m: &Captures,
    error: &LogError,
    ctx: &ExplainContext,
) -> Explanation {
    let path =
        windows_path_in(&source_text(error)).or_else(|| windows_path_in(&error.context.join(" ")));
    if let Some(path) = path {
        return undefined_in_graphics_path(&path);
    }
    let cs = trailing_control_sequence(&first_context_before(error));
    let from_bib = extension(error.file.as_deref().unwrap_or("")) == "bbl";
    let Some(cs) = cs else {
        let text = source_text(error);
        return build(
            "undefined-control-sequence",
            "A command on this line is not defined".to_string(),
            (!text.is_empty()).then(|| format!("TeX stopped in {}.", code(&text))),
            s(
                "Check the spelling of each command on the line, and load the package that defines it.",
            ),
            None,
        );
    };
    if let Some(specific) = natbib_advice(&cs, ctx)
        .or_else(|| siunitx_advice(&cs, ctx))
        .or_else(|| package_advice(&cs, ctx))
    {
        return specific;
    }
    let command = format!("\\{cs}");
    let internal = cs.contains('@');
    let suggestion = if internal {
        None
    } else {
        closest(&cs, COMMON_COMMANDS)
    };
    if let Some(suggestion) = suggestion {
        let suggested = format!("\\{suggestion}");
        return build(
            "undefined-control-sequence",
            format!(
                "Unknown command {} (did you mean {}?)",
                code(&command),
                code(&suggested)
            ),
            format!(
                "{} is not defined by LaTeX or any loaded package; it looks like a typo of {}.",
                code(&command),
                code(&suggested)
            ),
            format!("Replace {} with {}.", code(&command), code(&suggested)),
            json!({ "command": command, "suggestion": suggested }),
        );
    }
    let detail = if from_bib {
        "The command comes from a field in your .bib file (via the .bbl file), not from the .tex sources.".to_string()
    } else if internal {
        format!(
            "{} is an internal command of a package or class; this usually follows an earlier error or a package conflict.",
            code(&command)
        )
    } else {
        format!(
            "{} is not defined by LaTeX or by any package this document loads.",
            code(&command)
        )
    };
    let fix = if from_bib {
        format!(
            "Find {} in the .bib file and replace it, or define it in the preamble.",
            code(&command)
        )
    } else if internal {
        "Fix the first error in the log first; if this is the only error, check for two packages that conflict."
            .to_string()
    } else {
        format!(
            "Check the spelling, load the package that defines {}, or define it with {}.",
            code(&command),
            code(&format!("\\newcommand{{{command}}}{{…}}"))
        )
    };
    build(
        "undefined-control-sequence",
        format!("Unknown command {}", code(&command)),
        detail,
        fix,
        json!({ "command": command }),
    )
}

// ---------------------------------------------------------------------------
// Math mode

static MATHY_SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\$?[A-Za-z]{1,2}[_^]\{?[A-Za-z0-9]{1,3}\}?\$?$"));
static TRAILING_SCRIPT: LazyLock<Regex> = LazyLock::new(|| re(r"([_^])[{WS}]*$"));
static PAR_WORD: LazyLock<Regex> = LazyLock::new(|| re(r"\\par\b"));

fn explain_missing_dollar(_m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let before = error.source.as_ref().map_or("", |s| s.before.as_str());
    let word = word_at_stop(error);
    let script = TRAILING_SCRIPT
        .captures(before)
        .map(|m| m[1].chars().next().unwrap_or('_'));
    if let (Some(script), false) = (script, word.is_empty()) {
        let math = MATHY_SCRIPT.is_match(&word) || (script == '^' && !word.contains(['.', '/']));
        let name = if script == '_' {
            "underscore `_`"
        } else {
            "caret `^`"
        };
        let kind = if script == '_' {
            "subscript"
        } else {
            "superscript"
        };
        if math {
            return build(
                "missing-dollar",
                format!(
                    "{} uses {} outside math mode",
                    code(&word),
                    if script == '_' {
                        "a subscript"
                    } else {
                        "a superscript"
                    }
                ),
                format!(
                    "The {name} only works inside a formula, so TeX inserted a {} and continued in math mode.",
                    code("$")
                ),
                format!("Write {}.", code(&format!("${}$", word.replace('$', "")))),
                json!({ "text": word, "char": script.to_string() }),
            );
        }
        let escaped = escape_specials(&word);
        return build(
            "missing-dollar",
            format!("The {name} in {} needs escaping", code(&word)),
            format!(
                "In running text {} starts a {kind}, which only works in math mode, so TeX inserted a {} and typeset the rest as a formula.",
                code(&script.to_string()),
                code("$")
            ),
            format!(
                "Write {}, or for file names and identifiers use {} (url package) or {}.",
                code(&escaped),
                code(&format!("\\path{{{word}}}")),
                code(&format!("\\texttt{{{escaped}}}"))
            ),
            json!({ "text": word, "char": script.to_string(), "replacement": escaped }),
        );
    }
    let cs = trailing_control_sequence(before);
    if let Some(cs) = cs.as_deref().filter(|c| MATH_COMMANDS.contains(c)) {
        return build(
            "missing-dollar",
            format!(
                "{} is a math command used outside math mode",
                code(&format!("\\{cs}"))
            ),
            format!(
                "{} only works inside a formula, so TeX inserted a {}.",
                code(&format!("\\{cs}")),
                code("$")
            ),
            format!(
                "Write {} (or put the whole expression in {}).",
                code(&format!("$\\{cs}$")),
                code("$…$")
            ),
            json!({ "command": format!("\\{cs}") }),
        );
    }
    if error.context.iter().any(|line| PAR_WORD.is_match(line)) || trim(before).is_empty() {
        return build(
            "missing-dollar",
            "A formula is interrupted by a blank line or is not closed".to_string(),
            "Formulas cannot contain blank lines (paragraph breaks), and every `$` or `\\(` must be closed in the same paragraph."
                .to_string(),
            "Remove blank lines inside the equation environment or `\\[ … \\]`, and check that every `$` has a matching `$`."
                .to_string(),
            None,
        );
    }
    build(
        "missing-dollar",
        format!("Math-only text outside math mode near {}", code(&text_near_stop(error))),
        "TeX met a symbol that only works in formulas (such as `_`, `^` or a math command), or a formula that is not closed."
            .to_string(),
        "Put the formula inside `$…$`, escape `_` as `\\_` in text, and check that every `$` is closed."
            .to_string(),
        None,
    )
}

fn explain_double_script(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let which = if &m[1] == "subscript" {
        "subscript"
    } else {
        "superscript"
    };
    let word = word_at_stop(error).replace('$', "");
    let sym = if which == "subscript" { '_' } else { '^' };
    let parts: Vec<&str> = word.split(sym).collect();
    let grouped =
        (parts.len() >= 3).then(|| format!("{}{sym}{{{}}}", parts[0], parts[1..].concat()));
    let fix = if let Some(grouped) = grouped {
        let alt = if which == "subscript" {
            format!(
                " or {}",
                code(&format!("{}_{{{}}}", parts[0], parts[1..].join(",")))
            )
        } else {
            String::new()
        };
        format!("Group them: {}{alt}.", code(&grouped))
    } else {
        format!(
            "Group the {which}s in braces, e.g. {} or {}.",
            code(&format!("x{sym}{{ab}}")),
            code(&format!("{{x{sym}a}}{sym}b"))
        )
    };
    build(
        "double-script",
        if word.is_empty() {
            format!("A symbol has two {which}s")
        } else {
            format!("{} has two {which}s", code(&word))
        },
        format!(
            "TeX allows one {which} per symbol; {} is ambiguous.",
            code(&format!("{sym}a{sym}b"))
        ),
        fix,
        (!word.is_empty()).then(|| json!({ "text": word })),
    )
}

fn explain_alignment_tab(_m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let raw_before = error.source.as_ref().map_or("", |s| s.before.as_str());
    let trimmed = raw_before.trim_end_matches(is_js_space);
    let before = trimmed.strip_suffix('&').unwrap_or(raw_before);
    let prev = trailing_word(before.trim_end_matches(is_js_space));
    let next = leading_word(error.source.as_ref().map_or("", |s| s.after.as_str()));
    let phrase = if !prev.is_empty() && !next.is_empty() {
        format!("{prev} & {next}")
    } else {
        String::new()
    };
    let from_bib = extension(error.file.as_deref().unwrap_or("")) == "bbl";
    build(
        "misplaced-alignment-tab",
        if phrase.is_empty() {
            format!("Unescaped {} outside a table", code("&"))
        } else {
            format!("Unescaped {} in {}", code("&"), code(&phrase))
        },
        if from_bib {
            "`&` separates table columns; this one comes from a .bib field (often a journal or publisher name)."
        } else {
            "`&` separates table columns and cannot appear in running text."
        }
        .to_string(),
        if phrase.is_empty() {
            "Write `\\&` for a literal ampersand.".to_string()
        } else {
            format!(
                "Write {}{}.",
                code(&format!("{prev} \\& {next}")),
                if from_bib { " in the .bib file" } else { "" }
            )
        },
        (!phrase.is_empty()).then(|| json!({ "text": phrase })),
    )
}

static MATH_NEAR: LazyLock<Regex> = LazyLock::new(|| re(r"\$|\\\]|\\\)"));

fn explain_missing_brace(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let near = text_near_stop(error);
    let in_math =
        MATH_NEAR.is_match(&near) || error.source.as_ref().is_some_and(|s| s.after.contains('$'));
    let shown = if near.is_empty() {
        source_text(error)
    } else {
        near
    };
    build(
        "missing-brace",
        format!(
            "A {} is missing near {}",
            code(if &m[1] == "{" { "{" } else { "}" }),
            code(&shown)
        ),
        if in_math {
            "A `{` group opened inside a formula is still open when the formula ends; braces and `$` must nest properly."
        } else {
            "Braces are unbalanced: a group was closed in the wrong order or not at all."
        }
        .to_string(),
        if in_math {
            "Close every `{` before the closing `$`, e.g. write `$x^{2}$` instead of `$x^{2$`."
        } else {
            "Check that every `{` on this line has a matching `}`."
        }
        .to_string(),
        None,
    )
}

fn explain_extra_brace(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let near = text_near_stop(error);
    let forgotten_dollar = m[0].contains("forgotten $");
    build(
        "extra-brace",
        if near.is_empty() {
            format!("A {} has no matching {}", code("}"), code("{"))
        } else {
            format!("A {} has no matching {} near {}", code("}"), code("{"), code(&near))
        },
        if forgotten_dollar {
            "TeX found a `}` that closes nothing, often a typo or a `$` that ends a formula too early."
        } else {
            "There are more closing braces than opening ones, so TeX ignored the extra `}`."
        }
        .to_string(),
        "Delete the extra `}` or add the missing `{`; check that each formula opens and closes with `$`."
            .to_string(),
        None,
    )
}

static RUNAWAY_PAR: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\\par\b.*$"));

fn explain_runaway(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let command = m.get(2).map_or("", |g| g.as_str());
    let runaway = error.runaway.as_deref().unwrap_or("");
    let cut = RUNAWAY_PAR.replace(runaway, "");
    let cut = cut.trim_end_matches(is_js_space);
    let cut = cut.strip_suffix("\\ETC.").unwrap_or(cut);
    let arg = trim(cut);
    let kind = m.get(1).map_or("", |g| g.as_str());
    let file_ended = kind.starts_with("File ended");
    let definition = kind.contains("definition");
    let with_arg = format!("{command}{arg}");
    build(
        "runaway-argument",
        if definition {
            format!("The definition of {} is never closed", code(command))
        } else {
            format!(
                "The argument of {} is never closed{}",
                code(command),
                if arg.is_empty() {
                    String::new()
                } else {
                    format!(": {}", code(&with_arg))
                }
            )
        },
        if file_ended {
            format!(
                "TeX read to the end of the file looking for the {} that closes {}.",
                code("}"),
                code(command)
            )
        } else {
            format!(
                "TeX reached a blank line (paragraph end) while still reading the argument of {}, so a {} is missing before it.",
                code(command),
                code("}")
            )
        },
        if arg.is_empty() {
            format!(
                "Add the missing {} after the argument of {}.",
                code("}"),
                code(command)
            )
        } else {
            format!(
                "Add the missing {}; search for {} in the source.",
                code("}"),
                code(&format!("{command}{}", truncate_units(arg, 30)))
            )
        },
        {
            let mut data = Map::new();
            data.insert("command".into(), json!(command));
            if !arg.is_empty() {
                data.insert("argument".into(), json!(arg));
            }
            Value::Object(data)
        },
    )
}

// ---------------------------------------------------------------------------
// Files and packages

static IMAGE_EXTENSIONS: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)\.(?:pdf|png|jpe?g|eps|ps|svg|gif|tiff?|bmp|webp|jbig2|jb2|mps)$"));
static INCLUDEGRAPHICS: LazyLock<Regex> = LazyLock::new(|| re(r"\\includegraphics|draft setting"));
static TRIED_EXTENSIONS: LazyLock<Regex> = LazyLock::new(|| re(r"^\.[A-Za-z0-9_]+,"));

fn explain_file_not_found(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let file = m.get(1).map_or("", |g| g.as_str());
    let ext = extension(file);
    if ext == "sty" || ext == "cls" {
        let name = file
            .strip_suffix(".sty")
            .or_else(|| file.strip_suffix(".cls"))
            .unwrap_or(file);
        let kind = if ext == "sty" {
            "package"
        } else {
            "document class"
        };
        return build(
            "missing-package",
            format!("The {kind} {} is not installed", code(name)),
            format!(
                "TeX could not find {}. Either the name is misspelled or the {kind} is not part of this TeX installation.",
                code(file)
            ),
            format!(
                "Check the spelling of {}. If it is correct, install it with {} (TeX Live) or the MiKTeX console, or build with the Overfull Docker image, which has the full TeX Live. A custom {kind} must sit next to the main .tex file.",
                code(name),
                code(&format!("tlmgr install {name}"))
            ),
            json!({ "file": file, "package": name }),
        );
    }
    let graphics =
        INCLUDEGRAPHICS.is_match(&format!("{} {}", error.message, error.context.join(" ")))
            || error.help.iter().any(|line| line.contains("extensions:"))
            || IMAGE_EXTENSIONS.is_match(file);
    if graphics {
        let tried = error
            .help
            .iter()
            .find(|line| TRIED_EXTENSIONS.is_match(line));
        let tried_text = tried.map_or(String::new(), |t| {
            format!(
                " with any of the extensions {}…",
                t.split(',').take(4).collect::<Vec<_>>().join(", ")
            )
        });
        return explanation(
            "missing-figure",
            CheckId::Output,
            format!("Figure file {} not found", code(file)),
            Some(format!(
                "{} could not find {}{tried_text}. The PDF has an empty box instead of the figure.",
                code("\\includegraphics"),
                code(file)
            )),
            Some(s(
                "Check the path and the file name, including upper/lower case (CI runs on Linux, where case matters). Paths are relative to the main .tex file or to `\\graphicspath`.",
            )),
            Some(json!({ "file": file })),
        );
    }
    build(
        "missing-file",
        format!("File {} not found", code(file)),
        format!("TeX could not open {}, so the build stopped there.", code(file)),
        "Check the path and spelling in `\\input`/`\\include`. Paths are relative to the main .tex file, and case matters on Linux."
            .to_string(),
        json!({ "file": file }),
    )
}

static CLASH_FIRST: LazyLock<Regex> =
    LazyLock::new(|| re(r"already been loaded with options:[{WS}]*\n?[{WS}]*\[([^\]]*)\]"));
static CLASH_SECOND: LazyLock<Regex> =
    LazyLock::new(|| re(r"load it with options[{WS}]*\n?[{WS}]*\[([^\]]*)\]"));

fn explain_option_clash(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let pkg = m.get(1).map_or("", |g| g.as_str());
    let help = error.help.join("\n");
    let first = CLASH_FIRST.captures(&help).map(|c| c[1].to_string());
    let second = CLASH_SECOND.captures(&help).map(|c| c[1].to_string());
    let mut options: Vec<String> = Vec::new();
    for part in [&first, &second]
        .into_iter()
        .flatten()
        .flat_map(|o| o.split(','))
    {
        let option = trim(part);
        if !option.is_empty() {
            options.push(option.to_string());
        }
    }
    let mut seen = HashSet::new();
    let merged = options
        .iter()
        .filter(|o| seen.insert(o.as_str()))
        .cloned()
        .collect::<Vec<_>>()
        .join(",");
    let shown = match (&first, &second) {
        (Some(a), Some(b)) => format!(
            " ({} and {})",
            code(&format!("[{a}]")),
            code(&format!("[{b}]"))
        ),
        _ => String::new(),
    };
    let arxiv = if pkg == "hyperref" {
        " Note that arXiv and many classes load hyperref themselves; use `\\hypersetup{…}` for options instead of loading it again."
    } else {
        ""
    };
    let mut data = Map::new();
    data.insert("package".into(), json!(pkg));
    if let Some(a) = &first {
        data.insert("firstOptions".into(), json!(a));
    }
    if let Some(b) = &second {
        data.insert("secondOptions".into(), json!(b));
    }
    build(
        "option-clash",
        format!(
            "{} is loaded twice with different options{shown}",
            code(pkg)
        ),
        format!(
            "A package can be loaded only once. It was loaded again (by you, the class, or another package) with options it was not first loaded with.{arxiv}"
        ),
        if merged.is_empty() {
            format!(
                "Remove the second {} and merge its options into the first; use {} before {} if a class loads it.",
                code(&format!("\\usepackage{{{pkg}}}")),
                code("\\PassOptionsToPackage"),
                code("\\documentclass")
            )
        } else {
            format!(
                "Load it once with all options: {}. If the class or another package loads it first, put {} before {}.",
                code(&format!("\\usepackage[{merged}]{{{pkg}}}")),
                code(&format!("\\PassOptionsToPackage{{{merged}}}{{{pkg}}}")),
                code("\\documentclass")
            )
        },
        Value::Object(data),
    )
}

static BRACED_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"\{([^{}]+\.[A-Za-z0-9_]+)\}"));
static WORD_EXT: LazyLock<Regex> = LazyLock::new(|| re(r"\.[A-Za-z0-9_]+$"));

fn explain_graphics_extension(
    m: &Captures,
    error: &LogError,
    _ctx: &ExplainContext,
) -> Explanation {
    let ext = m.get(1).map_or("", |g| g.as_str()).to_lowercase();
    let path = BRACED_FILE
        .captures(&source_text(error))
        .map(|c| c[1].to_string());
    let target = path.as_ref().map_or_else(
        || "figure.pdf".to_string(),
        |p| WORD_EXT.replace(p, ".pdf").into_owned(),
    );
    let shown = path.as_deref();
    let fix = if ext == ".svg" {
        format!(
            "Convert it to PDF (e.g. {}) and include {}, or use the svg package's {}.",
            code(&format!(
                "inkscape {} --export-filename={target}",
                shown.unwrap_or("figure.svg")
            )),
            code(&target),
            code("\\includesvg")
        )
    } else if ext == ".eps" || ext == ".ps" {
        format!(
            "Convert it to PDF with {} and include the .pdf, or load {}.",
            code(&format!("epstopdf {}", shown.unwrap_or("figure.eps"))),
            code("\\usepackage{epstopdf}")
        )
    } else {
        "Convert it to PNG (photos: JPEG, drawings: PDF) and include that file instead.".to_string()
    };
    let mut data = Map::new();
    data.insert("extension".into(), json!(ext));
    if let Some(p) = shown {
        data.insert("file".into(), json!(p));
    }
    build(
        "unknown-graphics-extension",
        format!(
            "{} cannot use {} files{}",
            code("\\includegraphics"),
            code(&ext),
            shown.map_or(String::new(), |p| format!(": {}", code(p)))
        ),
        "pdfLaTeX, LuaLaTeX and XeLaTeX include PDF, PNG and JPEG images (and EPS via conversion). Other formats must be converted first."
            .to_string(),
        fix,
        Value::Object(data),
    )
}

// ---------------------------------------------------------------------------
// Environments and document structure

fn explain_environment_undefined(
    m: &Captures,
    _error: &LogError,
    _ctx: &ExplainContext,
) -> Explanation {
    let env = m.get(1).map_or("", |g| g.as_str());
    let base = json!({ "environment": env });
    if THEOREM_LIKE.contains(&env) {
        let mut chars = env.chars();
        let title: String = chars
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default();
        return build(
            "environment-undefined",
            format!("The {} environment is not defined", code(env)),
            "Theorem-like environments do not exist until you declare them.".to_string(),
            format!(
                "Declare it in the preamble: {} and {}.",
                code("\\usepackage{amsthm}"),
                code(&format!("\\newtheorem{{{env}}}{{{title}}}"))
            ),
            base,
        );
    }
    if let Some(pkg) = lookup(ENVIRONMENT_PACKAGES, env) {
        return build(
            "environment-undefined",
            format!("The {} environment needs the {pkg} package", code(env)),
            format!(
                "{} is defined by {pkg}, which this document does not load.",
                code(env)
            ),
            load_advice(pkg),
            json!({ "environment": env, "package": pkg }),
        );
    }
    let suggestion = closest(env, COMMON_ENVIRONMENTS);
    build(
        "environment-undefined",
        match suggestion {
            Some(sug) => format!(
                "Unknown environment {} (did you mean {}?)",
                code(env),
                code(sug)
            ),
            None => format!("Unknown environment {}", code(env)),
        },
        format!(
            "No loaded package defines {}.",
            code(&format!("\\begin{{{env}}}"))
        ),
        match suggestion {
            Some(sug) => format!(
                "Change {} and its {} to {}.",
                code(&format!("\\begin{{{env}}}")),
                code("\\end"),
                code(sug)
            ),
            None => format!(
                "Check the spelling, load the package that defines {}, or define it with {}.",
                code(env),
                code("\\newenvironment")
            ),
        },
        base,
    )
}

fn explain_environment_mismatch(
    m: &Captures,
    _error: &LogError,
    _ctx: &ExplainContext,
) -> Explanation {
    let opened = m.get(1).map_or("", |g| g.as_str());
    let opened_line = m.get(2).map_or("", |g| g.as_str());
    let closed = m.get(3).map_or("", |g| g.as_str());
    if opened == "document" {
        return build(
            "environment-mismatch",
            format!(
                "{} has no matching {}",
                code(&format!("\\end{{{closed}}}")),
                code(&format!("\\begin{{{closed}}}"))
            ),
            format!(
                "LaTeX found {} while no {} environment was open.",
                code(&format!("\\end{{{closed}}}")),
                code(closed)
            ),
            format!(
                "Remove {} or add the missing {}.",
                code(&format!("\\end{{{closed}}}")),
                code(&format!("\\begin{{{closed}}}"))
            ),
            json!({ "opened": opened, "closed": closed }),
        );
    }
    build(
        "environment-mismatch",
        format!(
            "{} (line {opened_line}) is closed by {}",
            code(&format!("\\begin{{{opened}}}")),
            code(&format!("\\end{{{closed}}}"))
        ),
        "Environments must be closed in the reverse order they were opened.".to_string(),
        format!(
            "Change {} to {}, or add the missing {} of an inner environment.",
            code(&format!("\\end{{{closed}}}")),
            code(&format!("\\end{{{opened}}}")),
            code("\\end{…}")
        ),
        json!({ "opened": opened, "closed": closed, "openedLine": crate::text::js_number(opened_line) }),
    )
}

fn explain_missing_begin_document(
    _m: &Captures,
    error: &LogError,
    _ctx: &ExplainContext,
) -> Explanation {
    let text = source_text(error);
    build(
        "missing-begin-document",
        if text.is_empty() {
            format!("Text appears before {}", code("\\begin{document}"))
        } else {
            format!(
                "Text in the preamble before {}: {}",
                code("\\begin{document}"),
                code(truncate_units(&text, 60))
            )
        },
        "Only definitions and package settings may appear in the preamble. Typeset text (or a stray character, often from a broken package or a byte-order mark) starts the document too early."
            .to_string(),
        "Move the text after `\\begin{document}` or comment it out with `%`.".to_string(),
        (!text.is_empty()).then(|| json!({ "text": text })),
    )
}

static PREAMBLE_ARGS: LazyLock<Regex> = LazyLock::new(|| re(r"^[{WS}]*(\[[^\]]*\])?\{[^}]*\}"));

fn explain_preamble_only(_m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let source = error.source.as_ref();
    let cs = trailing_control_sequence(source.map_or("", |s| s.before.as_str()));
    let statement = cs.map_or(String::new(), |cs| {
        let args = PREAMBLE_ARGS
            .find(source.map_or("", |s| s.after.as_str()))
            .map_or("", |m| trim(m.as_str()));
        format!("\\{cs}{args}")
    });
    build(
        "preamble-only",
        if statement.is_empty() {
            format!(
                "A preamble-only command is used after {}",
                code("\\begin{document}")
            )
        } else {
            format!(
                "{} must come before {}",
                code(&statement),
                code("\\begin{document}")
            )
        },
        "Commands such as `\\usepackage` and `\\documentclass` options only work in the preamble."
            .to_string(),
        if statement.is_empty() {
            "Move the command above `\\begin{document}`.".to_string()
        } else {
            format!(
                "Move {} above {}.",
                code(&statement),
                code("\\begin{document}")
            )
        },
        (!statement.is_empty()).then(|| json!({ "command": statement })),
    )
}

fn explain_unicode(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let ch = m.get(1).map_or("", |g| g.as_str());
    let code_point = m.get(2).map_or("", |g| g.as_str());
    let replacement = lookup(UNICODE_REPLACEMENTS, ch);
    let mut data = Map::new();
    data.insert("char".into(), json!(ch));
    data.insert("code".into(), json!(format!("U+{code_point}")));
    if let Some(r) = replacement {
        data.insert("replacement".into(), json!(r));
    }
    build(
        "unicode-character",
        format!("pdfLaTeX cannot typeset the character {} (U+{code_point})", code(ch)),
        "pdfLaTeX only knows the Unicode characters its font encodings define. LuaLaTeX and XeLaTeX handle any character the font has."
            .to_string(),
        match replacement {
            Some(r) => format!(
                "Write {} instead, or compile with LuaLaTeX (`latexmk -lualatex`).",
                code(r)
            ),
            None => format!(
                "Compile with LuaLaTeX (`latexmk -lualatex`), or replace the character with a LaTeX command, or declare it with {}.",
                code(&format!("\\DeclareUnicodeCharacter{{{code_point}}}{{…}}"))
            ),
        },
        Value::Object(data),
    )
}

fn explain_font_not_found(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let font = trim(m.get(1).or_else(|| m.get(2)).map_or("", |g| g.as_str()));
    build(
        "font-not-found",
        format!("The font {} is not installed", code(font)),
        "fontspec looks fonts up by name among the fonts installed on this machine (or in the TeX tree). CI machines and Docker images rarely have commercial fonts."
            .to_string(),
        format!(
            "Use a font that ships with TeX Live (e.g. {}, {}, {}), or add the font files to the project and load them by file name: {}. List installed names with {} or {}.",
            code("TeX Gyre Termes"),
            code("TeX Gyre Heros"),
            code("Latin Modern Roman"),
            code("\\setmainfont{MyFont-Regular.otf}[Path=fonts/]"),
            code("luaotfload-tool --list=*"),
            code("fc-list")
        ),
        json!({ "font": font }),
    )
}

fn explain_tfm_font(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let font = m.get(1).map_or("", |g| g.as_str());
    build(
        "font-not-found",
        format!("The font {} cannot be loaded", code(font)),
        "TeX found no metric file for this font: the font package is missing from the installation, or a font name is wrong."
            .to_string(),
        "Install the font package that provides it (`tlmgr install …`), or switch to LuaLaTeX with fontspec and an installed font."
            .to_string(),
        json!({ "font": font }),
    )
}

static INCOMPATIBLE_PACKAGE: LazyLock<Regex> =
    LazyLock::new(|| re(r"Incompatible package '([^']+)'"));
static BIBLATEX_BACKEND: LazyLock<Regex> =
    LazyLock::new(|| re(r"backend|created by biblatex|wrong format version|bbl"));

fn explain_biblatex(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let what = m.get(1).map_or("", |g| g.as_str());
    let data = json!({ "message": what });
    if what.contains("'\\bibliographystyle' invalid") {
        return build(
            "biblatex-error",
            format!("{} cannot be used with biblatex", code("\\bibliographystyle")),
            "`\\bibliographystyle` belongs to BibTeX. biblatex chooses its style with a package option."
                .to_string(),
            "Delete `\\bibliographystyle{…}` and set the style when loading biblatex, e.g. `\\usepackage[style=numeric]{biblatex}`."
                .to_string(),
            data,
        );
    }
    if let Some(incompatible) = INCOMPATIBLE_PACKAGE.captures(what) {
        let pkg = &incompatible[1];
        return build(
            "biblatex-error",
            format!("{} cannot be used together with biblatex", code(pkg)),
            format!(
                "{} is a BibTeX-era citation package; biblatex replaces it.",
                code(pkg)
            ),
            if pkg == "natbib" {
                "Remove `\\usepackage{natbib}`. To keep `\\citep`/`\\citet`, load `\\usepackage[natbib=true]{biblatex}`."
                    .to_string()
            } else {
                format!("Remove {}.", code(&format!("\\usepackage{{{pkg}}}")))
            },
            data,
        );
    }
    if BIBLATEX_BACKEND.is_match(what) {
        return build(
            "biblatex-error",
            "The bibliography file does not match the biblatex backend or version".to_string(),
            format!("biblatex reported: {what}. The .bbl was written by a different backend (BibTeX vs. Biber) or biblatex version."),
            "Delete the .bbl file (or run `latexmk -C`), then build again so Biber regenerates it. Use `backend=biber` (the default) unless you know you need BibTeX."
                .to_string(),
            data,
        );
    }
    build(
        "biblatex-error",
        format!("biblatex: {what}"),
        "biblatex stopped with an error; the bibliography may be missing or incomplete."
            .to_string(),
        "Read the message, check the biblatex options and the .bib file, then rebuild.".to_string(),
        data,
    )
}

fn explain_parameter_number(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    if let Some(mac) = m.get(1).map(|g| g.as_str()).filter(|g| !g.is_empty()) {
        return build(
            "illegal-parameter-number",
            format!(
                "The definition of {} uses a {} argument it does not have",
                code(mac),
                code("#")
            ),
            format!(
                "Inside {}, a {} refers to an argument number larger than the declared number of arguments (or a literal {} appears in the definition).",
                code(mac),
                code("#n"),
                code("#")
            ),
            format!(
                "Declare enough arguments, e.g. {}, or write a literal hash sign as {}.",
                code(&format!("\\newcommand{{{mac}}}[2]{{…#1…#2…}}")),
                code("\\#")
            ),
            json!({ "command": mac }),
        );
    }
    build(
        "illegal-parameter-number",
        format!("A literal {} appears in the text", code("#")),
        "`#` marks macro arguments in TeX and cannot be typeset directly.".to_string(),
        "Write `\\#` (for example `issue \\#42`).".to_string(),
        None,
    )
}

fn explain_color(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let color = m.get(1).map_or("", |g| g.as_str());
    build(
        "undefined-color",
        format!("Color {} is not defined", code(color)),
        "xcolor knows only a few base color names unless more are loaded or defined.".to_string(),
        format!(
            "Define it, e.g. {}, or load {} for named colors (such as {} or {}), or use a base name like {}.",
            code(&format!("\\definecolor{{{color}}}{{RGB}}{{139,0,0}}")),
            code("\\usepackage[dvipsnames,svgnames]{xcolor}"),
            code("DarkRed"),
            code("BrickRed"),
            code("red")
        ),
        json!({ "color": color }),
    )
}

static RECURSION: LazyLock<Regex> = LazyLock::new(|| {
    re(r"grouping levels|input stack size|save size|parameter stack|expansion depth|semantic nest")
});
static AFTER_EQUALS: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)=.*$"));

fn explain_capacity(m: &Captures, error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let what = m.get(1).map_or("", |g| g.as_str());
    let cs = trailing_control_sequence(error.source.as_ref().map_or("", |s| s.before.as_str()));
    let recursion = RECURSION.is_match(what);
    let cs_code = cs.as_ref().map(|c| code(&format!("\\{c}")));
    let mut data = Map::new();
    data.insert("capacity".into(), json!(what));
    if let Some(c) = &cs {
        data.insert("command".into(), json!(format!("\\{c}")));
    }
    build(
        "tex-capacity-exceeded",
        if recursion {
            format!(
                "TeX ran out of {}: probably a command that calls itself{}",
                AFTER_EQUALS.replace(what, ""),
                cs_code
                    .as_ref()
                    .map_or(String::new(), |c| format!(" ({c})"))
            )
        } else {
            format!("TeX ran out of memory ({what})")
        },
        if recursion {
            format!(
                "This almost always means infinite recursion: a macro whose definition uses itself{}, or a redefinition of a command in terms of itself.",
                cs.as_ref().map_or(String::new(), |c| format!(
                    ", such as {}",
                    code(&format!("\\newcommand{{\\{c}}}{{…\\{c}…}}"))
                ))
            )
        } else {
            "Very large TikZ/pgfplots figures or huge tables can exhaust pdfLaTeX memory."
                .to_string()
        },
        if recursion {
            format!(
                "Check the definition of {}; to extend an existing command, save it first with {} or use {}.",
                cs_code
                    .clone()
                    .unwrap_or_else(|| "the command on this line".to_string()),
                code("\\let\\oldcmd\\cmd"),
                code("\\NewCommandCopy")
            )
        } else {
            "Compile with LuaLaTeX (dynamic memory), externalize large TikZ figures, or reduce plotted data points."
                .to_string()
        },
        Value::Object(data),
    )
}

static TIKZ_KEY: LazyLock<Regex> =
    LazyLock::new(|| re(r"I do not know the key '([^']+)'(?:, to which you passed '([^']*)')?"));
static TIKZ_SHAPE: LazyLock<Regex> =
    LazyLock::new(|| re(r"No shape named [`']?([^`'{WS}]+)'? is known"));

fn explain_tikz(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let what = m.get(2).map_or("", |g| g.as_str());
    if let Some(key) = TIKZ_KEY.captures(what) {
        let full = &key[1];
        let name = full.rsplit('/').next().unwrap_or(full);
        let family = full.split('/').nth(1).unwrap_or("tikz");
        let suggestion = if family == "tikz" {
            closest(name, TIKZ_KEYS)
        } else {
            None
        };
        let value = key
            .get(2)
            .filter(|v| !v.as_str().is_empty())
            .map_or(String::new(), |v| format!("={}", v.as_str()));
        let mut data = Map::new();
        data.insert("key".into(), json!(full));
        if let Some(sug) = suggestion {
            data.insert("suggestion".into(), json!(sug));
        }
        return build(
            "tikz-error",
            format!(
                "{} does not know the option {}{}",
                if family == "tikz" { "TikZ" } else { family },
                code(name),
                suggestion.map_or(String::new(), |sug| format!(
                    " (did you mean {}?)",
                    code(sug)
                ))
            ),
            format!(
                "The key {} is not defined; it is misspelled, belongs to a library that is not loaded, or needs a newer {family} version.",
                code(full)
            ),
            match suggestion {
                Some(sug) => format!(
                    "Write {} instead of {}.",
                    code(&format!("{sug}{value}")),
                    code(&format!("{name}{value}"))
                ),
                None => format!(
                    "Check the spelling, or load the TikZ library that defines it with {}.",
                    code("\\usetikzlibrary{…}")
                ),
            },
            Value::Object(data),
        );
    }
    if what.contains("Giving up on this path. Did you forget a semicolon") {
        return build(
            "tikz-error",
            "A TikZ path does not end with a semicolon".to_string(),
            "Every `\\draw`, `\\node`, `\\path` and `\\fill` command must end with `;`."
                .to_string(),
            "Add the missing `;` at the end of the previous TikZ command.".to_string(),
            None,
        );
    }
    if let Some(shape) = TIKZ_SHAPE.captures(what) {
        let node = &shape[1];
        return build(
            "tikz-error",
            format!("TikZ node {} does not exist", code(node)),
            "A path refers to a node name that was never defined (or is defined later, or in another picture)."
                .to_string(),
            format!(
                "Check the spelling of {} and define the node before it is used; across pictures use {}.",
                code(&format!("({node})")),
                code("remember picture")
            ),
            json!({ "node": node }),
        );
    }
    build(
        "tikz-error",
        format!("{}: {what}", m.get(1).map_or("TikZ", |g| g.as_str())),
        "TikZ/PGF stopped with an error; the figure may be incomplete.".to_string(),
        "Check the TikZ code on this line against the PGF/TikZ manual.".to_string(),
        None,
    )
}

fn explain_hyperref(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    build(
        "hyperref-error",
        format!("hyperref: {}", m.get(1).map_or("", |g| g.as_str())),
        "hyperref reported an error; links or PDF metadata may be wrong. hyperref should normally be loaded last."
            .to_string(),
        "Load hyperref after other packages (except cleveref), pass options with `\\hypersetup{…}`, and use `\\texorpdfstring{…}{…}` for math or commands in headings."
            .to_string(),
        None,
    )
}

fn explain_command_defined(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let cs = m.get(1).map_or("", |g| g.as_str());
    build(
        "command-already-defined",
        format!("{} is already defined", code(cs)),
        format!(
            "{} refuses to overwrite an existing command; {} is already defined by LaTeX, a package, or earlier in your preamble.",
            code("\\newcommand"),
            code(cs)
        ),
        format!(
            "Pick a different name, or use {} if you really mean to replace it. If two packages clash over {}, load only one of them.",
            code(&format!("\\renewcommand{{{cs}}}")),
            code(cs)
        ),
        json!({ "command": cs }),
    )
}

fn explain_unknown_option(m: &Captures, _error: &LogError, _ctx: &ExplainContext) -> Explanation {
    let option = m.get(1).map_or("", |g| g.as_str());
    let pkg = m.get(2).map_or("", |g| g.as_str());
    build(
        "unknown-package-option",
        format!("{} has no option {}", code(pkg), code(option)),
        format!(
            "The option {} is misspelled or is not supported by the installed version of {}.",
            code(option),
            code(pkg)
        ),
        format!(
            "Check the spelling against the {pkg} documentation (`texdoc {pkg}`) and remove or correct {}.",
            code(option)
        ),
        json!({ "package": pkg, "option": option }),
    )
}

/// What a message pattern leads to: a fixed text or a handler.
#[derive(Clone, Copy)]
enum Handler {
    Fixed(usize),
    Fn(Explainer),
}

const fn fixed(key: &str) -> usize {
    // Index into `SIMPLE_EXPLANATIONS`, resolved at compile time by key.
    let mut i = 0;
    while i < SIMPLE_EXPLANATIONS.len() {
        let k = SIMPLE_EXPLANATIONS[i].0.as_bytes();
        let want = key.as_bytes();
        if k.len() == want.len() {
            let mut j = 0;
            let mut same = true;
            while j < k.len() {
                if k[j] != want[j] {
                    same = false;
                }
                j += 1;
            }
            if same {
                return i;
            }
        }
        i += 1;
    }
    panic!("no fixed explanation with that key");
}

/// Message patterns in match order.
static EXPLAINERS: LazyLock<Vec<(Regex, Handler)>> = LazyLock::new(|| {
    let table: Vec<(&str, Handler)> = vec![
        (
            r"^Undefined control sequence",
            Handler::Fn(explain_undefined_control_sequence),
        ),
        (r"^Missing \$ inserted", Handler::Fn(explain_missing_dollar)),
        (
            r"^Display math should end with \$\$",
            Handler::Fn(explain_missing_dollar),
        ),
        (
            r"^Double (subscript|superscript)",
            Handler::Fn(explain_double_script),
        ),
        (
            r"^Misplaced alignment tab character &",
            Handler::Fn(explain_alignment_tab),
        ),
        (
            r"^Missing ([{}]) inserted",
            Handler::Fn(explain_missing_brace),
        ),
        (
            r"^(?:Extra \}, or forgotten (?:\$|\\endgroup|\\right)|Too many \}'s|Argument of [^{WS}]+ has an extra \})",
            Handler::Fn(explain_extra_brace),
        ),
        (
            r"^(Paragraph ended before|File ended while scanning use of|File ended while scanning definition of|Forbidden control sequence found while scanning use of) (\\?[^{WS}.]+)(?:[{WS}]+was complete)?(?:[{WS}]*\.)?[{WS}]*$",
            Handler::Fn(explain_runaway),
        ),
        (
            r"^(?:LaTeX|Package [^{WS}]+) Error: File [`'](.+?)' not found",
            Handler::Fn(explain_file_not_found),
        ),
        (
            r"^I can't find file [`'](.+?)'",
            Handler::Fn(explain_file_not_found),
        ),
        (
            r"^LaTeX Error: Option clash for package ([^{WS}]+?)\.?$",
            Handler::Fn(explain_option_clash),
        ),
        (
            r"^LaTeX Error: Unknown graphics extension: (\.[^{WS}]+?)\.?$",
            Handler::Fn(explain_graphics_extension),
        ),
        (
            r"^LaTeX Error: Environment ([^{WS}]+) undefined",
            Handler::Fn(explain_environment_undefined),
        ),
        (
            r"^LaTeX Error: \\begin\{([^}]*)\} on input line ([0-9]+) ended by \\end\{([^}]*)\}",
            Handler::Fn(explain_environment_mismatch),
        ),
        (
            r"^LaTeX Error: \\begin\{(document)\}() ended by \\end\{([^}]*)\}",
            Handler::Fn(explain_environment_mismatch),
        ),
        (
            r"^LaTeX Error: Lonely \\item",
            Handler::Fixed(fixed("lonelyItem")),
        ),
        (
            r"^LaTeX Error: Something's wrong--perhaps a missing \\item",
            Handler::Fixed(fixed("missingItem")),
        ),
        (
            r"^LaTeX Error: There's no line here to end",
            Handler::Fixed(fixed("noLineToEnd")),
        ),
        (
            r"^LaTeX Error: Missing \\begin\{document\}",
            Handler::Fn(explain_missing_begin_document),
        ),
        (
            r"^LaTeX Error: Can be used only in preamble",
            Handler::Fn(explain_preamble_only),
        ),
        (
            r"^(?:LaTeX|Package inputenc) Error: Unicode character ([^{WS}]+) \(U\+([0-9A-Fa-f]+)\)",
            Handler::Fn(explain_unicode),
        ),
        (
            r"^Package inputenc Error: Invalid UTF-8 byte",
            Handler::Fixed(fixed("invalidUtf8")),
        ),
        (
            r#"^Package fontspec Error: The font "([^"]+)" cannot be found|^Package fontspec Error: [^"]*?font "([^"]+)"[^\n]*?not found"#,
            Handler::Fn(explain_font_not_found),
        ),
        (
            r"^Font ([^{WS}]+?)(?:=[^{WS}]+)? (?:at [0-9.]+pt )?not loadable",
            Handler::Fn(explain_tfm_font),
        ),
        (
            r"(?s)^Package biblatex Error: (.*)$",
            Handler::Fn(explain_biblatex),
        ),
        (
            r"^Illegal parameter number in definition of (\\[^{WS}]+?)\.?$",
            Handler::Fn(explain_parameter_number),
        ),
        (
            r"^You can't use [`']macro parameter character #' in [A-Za-z0-9_]+ mode()",
            Handler::Fn(explain_parameter_number),
        ),
        (
            r"^Package xcolor Error: Undefined color [`']([^']+)'",
            Handler::Fn(explain_color),
        ),
        (
            r"^LaTeX Error: Not in outer par mode",
            Handler::Fixed(fixed("notInOuterParMode")),
        ),
        (
            r"^Dimension too large",
            Handler::Fixed(fixed("dimensionTooLarge")),
        ),
        (
            r"^TeX capacity exceeded, sorry \[(.+?)\]",
            Handler::Fn(explain_capacity),
        ),
        (
            r"(?s)^Package (pgfkeys|tikz|pgf|pgfplots) Error: (.*)$",
            Handler::Fn(explain_tikz),
        ),
        (
            r"(?s)^Package hyperref Error: (.*)$",
            Handler::Fn(explain_hyperref),
        ),
        (
            r"^LaTeX Error: Command (\\[^{WS}]+?) already defined",
            Handler::Fn(explain_command_defined),
        ),
        (
            r"^LaTeX Error: Unknown option [`']([^']+)' for (?:package|class) [`']([^']+)'",
            Handler::Fn(explain_unknown_option),
        ),
        (
            r"^LaTeX Error: Float\(s\) lost",
            Handler::Fixed(fixed("floatsLost")),
        ),
    ];
    table.into_iter().map(|(p, h)| (re(p), h)).collect()
});

/// Explains a TeX error; unknown errors get the generic `tex-error` rule with TeX's message.
pub fn explain_error(error: &LogError, ctx: &ExplainContext) -> Explanation {
    for (pattern, handler) in EXPLAINERS.iter() {
        if let Some(m) = pattern.captures(&error.message) {
            return match handler {
                Handler::Fn(explain) => explain(&m, error, ctx),
                Handler::Fixed(i) => {
                    let (_, rule, message, detail, fix) = SIMPLE_EXPLANATIONS[*i];
                    build(
                        rule,
                        message.to_string(),
                        detail.to_string(),
                        fix.to_string(),
                        None,
                    )
                }
            };
        }
    }
    let near = source_text(error);
    build(
        "tex-error",
        error.message.strip_suffix('.').unwrap_or(&error.message).to_string(),
        (!near.is_empty()).then(|| format!("TeX stopped while reading {}.", code(&near))),
        "Read the message and the source line it points to; fix the first error in the log first, later ones often follow from it."
            .to_string(),
        None,
    )
}
