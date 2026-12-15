//! What `overfull pack` adds beyond the plan: warnings about the sources (`unused-file`,
//! `missing-bbl`, `absolute-path`) and `--flatten`, which inlines `\input` and `\include`.

#![allow(clippy::case_sensitive_file_extension_comparisons)] // TeX on Linux (arXiv) is case-sensitive
use crate::pack::{PackWarning, PackWarningRule, SourceFile};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

/// The text before the first unescaped `%` of a line.
fn code_of(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut backslashes = 0;
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'\\' => backslashes += 1,
            b'%' if backslashes % 2 == 0 => return &line[..i],
            _ => backslashes = 0,
        }
    }
    line
}

static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\\(?:input|include|subfile|subincludefrom|import)\s*(?:\[[^\]]*\])?\s*\{([^{}]*)\}",
    )
    .expect("pattern")
});
static BIBLIOGRAPHY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:bibliography|printbibliography)\b").expect("pattern"));
static FILE_ARGUMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\\(?:input|include|subfile|includegraphics|bibliography|addbibresource|lstinputlisting|verbatiminput|usepackage)\s*(?:\[[^\]]*\])?\s*\{\s*((?:/|~/|[A-Za-z]:[\\/])[^{}]*)\}",
    )
    .expect("pattern")
});

/// A path as TeX would find it: forward slashes, a leading `./` dropped.
fn clean(path: &str) -> String {
    let p = path.trim().replace('\\', "/");
    p.strip_prefix("./").unwrap_or(&p).to_string()
}

/// The `.tex` file an `\input` argument names, relative to the project folder.
fn tex_name(argument: &str) -> String {
    let p = clean(argument);
    if p.ends_with(".tex") {
        p
    } else {
        format!("{p}.tex")
    }
}

/// What the source warnings read.
#[derive(Debug, Clone)]
pub struct SourceWarningInput<'a> {
    pub main: &'a str,
    /// Every file of the project, project-relative.
    pub files: &'a [String],
    /// The `.tex` files that go into the archive, comments still in them (the main file too).
    pub sources: &'a [SourceFile],
    /// Whether the build left a `.bbl` file.
    pub has_bbl: bool,
}

/// `unused-file`: a `.tex` file that no `\input`, `\include` or `\subfile` of the sources names.
/// `missing-bbl`: the document has a bibliography but the build left no `.bbl` to upload.
/// `absolute-path`: a file command that names a path on this computer, which arXiv does not have.
#[must_use]
pub fn source_warnings(o: &SourceWarningInput) -> Vec<PackWarning> {
    let mut out = Vec::new();
    let mut named: HashSet<String> = HashSet::new();
    let mut bibliography = false;
    for source in o.sources {
        for (i, line) in source.content.split('\n').enumerate() {
            let code = code_of(line);
            for m in REFERENCE.captures_iter(code) {
                for part in m[1].split(',') {
                    named.insert(tex_name(part));
                }
            }
            if BIBLIOGRAPHY.is_match(code) {
                bibliography = true;
            }
            if let Some(m) = FILE_ARGUMENT.captures(code) {
                out.push(PackWarning {
                    rule: PackWarningRule::AbsolutePath,
                    path: source.path.clone(),
                    message: format!(
                        "Line {}: {} is a path on this computer; arXiv does not have it. Copy the file into the project and use a relative path.",
                        i + 1,
                        m[1].trim()
                    ),
                });
            }
        }
    }
    let mut unused: Vec<&String> = o
        .files
        .iter()
        .filter(|f| f.ends_with(".tex") && f.as_str() != o.main && !named.contains(*f))
        .collect();
    unused.sort();
    for f in unused {
        out.push(PackWarning {
            rule: PackWarningRule::UnusedFile,
            path: f.clone(),
            message: format!(
                "{f} is not read by any \\input, \\include or \\subfile in the sources."
            ),
        });
    }
    if bibliography && !o.has_bbl {
        out.push(PackWarning {
            rule: PackWarningRule::MissingBbl,
            path: o.main.to_string(),
            message: "The document has a bibliography but the build left no .bbl file: arXiv does not run BibTeX or Biber. Run `overfull build` first.".into(),
        });
    }
    out
}

/// A document with its `\input` and `\include` files inlined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flattened {
    pub text: String,
    /// The project files that were inlined (and so need not go into the archive).
    pub inlined: Vec<String>,
    /// Names that no file matched; the command stays as it was.
    pub missing: Vec<String>,
}

const MAX_DEPTH: usize = 20;

/// Inlines `\input{x}` and `\include{x}` of `main` and, recursively, of the files it pulls in.
/// `\include` gets `\clearpage` before and after, as TeX does. `read` returns the text of a
/// project-relative file, or `None` when there is none. Commands in comments are left alone, as
/// are names that no file matches and files that include themselves.
pub fn flatten(main_text: &str, read: &dyn Fn(&str) -> Option<String>) -> Flattened {
    let mut result = Flattened {
        text: String::new(),
        inlined: Vec::new(),
        missing: Vec::new(),
    };
    let mut stack = Vec::new();
    result.text = inline(
        main_text,
        read,
        &mut result.inlined,
        &mut result.missing,
        &mut stack,
    );
    result
}

fn inline(
    text: &str,
    read: &dyn Fn(&str) -> Option<String>,
    inlined: &mut Vec<String>,
    missing: &mut Vec<String>,
    stack: &mut Vec<String>,
) -> String {
    static COMMAND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(input|include)\s*\{([^{}]*)\}").expect("pattern"));
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let code_len = code_of(line).len();
        let (code, comment) = line.split_at(code_len);
        let mut out = String::new();
        let mut last = 0;
        for m in COMMAND.captures_iter(code) {
            let whole = m.get(0).expect("whole match");
            let name = tex_name(&m[2]);
            let body = if stack.len() < MAX_DEPTH && !stack.contains(&name) {
                read(&name)
            } else {
                None
            };
            out.push_str(&code[last..whole.start()]);
            last = whole.end();
            let Some(body) = body else {
                if !missing.contains(&name) {
                    missing.push(name);
                }
                out.push_str(whole.as_str());
                continue;
            };
            if !inlined.contains(&name) {
                inlined.push(name.clone());
            }
            stack.push(name);
            let inner = inline(&body, read, inlined, missing, stack);
            stack.pop();
            let inner = inner.trim_end_matches('\n');
            if &m[1] == "include" {
                out.push_str("\\clearpage\n");
                out.push_str(inner);
                out.push_str("\n\\clearpage");
            } else {
                out.push_str(inner);
            }
        }
        out.push_str(&code[last..]);
        out.push_str(comment);
        lines.push(out);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn source(path: &str, content: &str) -> SourceFile {
        SourceFile {
            path: path.into(),
            content: content.into(),
        }
    }

    fn rules(w: &[PackWarning]) -> Vec<(PackWarningRule, &str)> {
        w.iter().map(|w| (w.rule, w.path.as_str())).collect()
    }

    #[test]
    fn an_unreferenced_tex_file_is_unused() {
        let files: Vec<String> = ["main.tex", "a.tex", "sections/b.tex", "orphan.tex", "x.bib"]
            .map(String::from)
            .to_vec();
        let sources = [source(
            "main.tex",
            "\\input{a}\n\\include{sections/b}\n% \\input{orphan}\n",
        )];
        let w = source_warnings(&SourceWarningInput {
            main: "main.tex",
            files: &files,
            sources: &sources,
            has_bbl: true,
        });
        assert_eq!(rules(&w), [(PackWarningRule::UnusedFile, "orphan.tex")]);
    }

    #[test]
    fn a_bibliography_without_a_bbl_is_reported() {
        let sources = [source("main.tex", "\\bibliography{refs}\n")];
        let files = vec!["main.tex".to_string()];
        let none = source_warnings(&SourceWarningInput {
            main: "main.tex",
            files: &files,
            sources: &sources,
            has_bbl: false,
        });
        assert_eq!(rules(&none), [(PackWarningRule::MissingBbl, "main.tex")]);
        let some = source_warnings(&SourceWarningInput {
            main: "main.tex",
            files: &files,
            sources: &sources,
            has_bbl: true,
        });
        assert_eq!(some.len(), 0);
        let commented = [source("main.tex", "% \\bibliography{refs}\n")];
        assert_eq!(
            source_warnings(&SourceWarningInput {
                main: "main.tex",
                files: &files,
                sources: &commented,
                has_bbl: false,
            })
            .len(),
            0
        );
    }

    #[test]
    fn absolute_paths_are_reported_with_their_line() {
        let sources = [source(
            "main.tex",
            "\\includegraphics[width=3cm]{figs/a.pdf}\n\\includegraphics{/home/me/fig.pdf}\n\\input{C:\\\\x\\\\y}\n\\input{~/notes}\n% \\input{/etc/x}\n",
        )];
        let files = vec!["main.tex".to_string()];
        let w = source_warnings(&SourceWarningInput {
            main: "main.tex",
            files: &files,
            sources: &sources,
            has_bbl: true,
        });
        let lines: Vec<&str> = w.iter().map(|w| &w.message[..6]).collect();
        assert_eq!(lines, ["Line 2", "Line 3", "Line 4"]);
        assert!(w.iter().all(|w| w.rule == PackWarningRule::AbsolutePath));
    }

    fn files() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            ("a.tex", "A line.\n\\input{inner}\n"),
            ("inner.tex", "Inner.\n"),
            ("sections/b.tex", "B text.\n"),
            ("loop.tex", "\\input{loop}\n"),
        ])
    }

    #[test]
    fn flatten_inlines_input_and_include() {
        let map = files();
        let read = |p: &str| map.get(p).map(|s| (*s).to_string());
        let main = "\\documentclass{article}\n\\begin{document}\n\\input{a}\n\\include{sections/b}\n% \\input{a}\n\\input{nowhere}\n\\end{document}\n";
        let f = flatten(main, &read);
        assert_eq!(
            f.text,
            "\\documentclass{article}\n\\begin{document}\nA line.\nInner.\n\\clearpage\nB text.\n\\clearpage\n% \\input{a}\n\\input{nowhere}\n\\end{document}\n"
        );
        assert_eq!(f.inlined, ["a.tex", "inner.tex", "sections/b.tex"]);
        assert_eq!(f.missing, ["nowhere.tex"]);
    }

    #[test]
    fn flatten_stops_at_a_file_that_includes_itself() {
        let map = files();
        let read = |p: &str| map.get(p).map(|s| (*s).to_string());
        let f = flatten("\\input{loop}\n", &read);
        assert_eq!(f.text, "\\input{loop}\n");
        assert_eq!(f.inlined, ["loop.tex"]);
    }

    #[test]
    fn a_percent_after_a_backslash_is_not_a_comment() {
        assert_eq!(code_of("50\\% off \\input{a} % c"), "50\\% off \\input{a} ");
        assert_eq!(code_of("a \\\\% c"), "a \\\\");
    }
}
