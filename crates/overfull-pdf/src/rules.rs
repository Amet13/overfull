//! The PDF rules for `overfull explain` and the veraPDF clause table (generated from `pdf/rules.ts`).

use overfull_model::{CheckId, RuleInfo, Severity};

type Row = (
    &'static str,
    CheckId,
    Severity,
    &'static str,
    &'static str,
    &'static str,
);

const ROWS: &[Row] = &[
    (
        "pdf-unresolved-reference",
        CheckId::Output,
        Severity::Error,
        "Unresolved reference in the PDF",
        "The PDF shows \"??\" where a figure, table, section or equation number belongs.",
        "Make sure every `\\ref` has a matching `\\label` (same spelling), then rebuild with latexmk.",
    ),
    (
        "pdf-unresolved-citation",
        CheckId::Output,
        Severity::Error,
        "Unresolved citation in the PDF",
        "The PDF shows \"[?]\" where a citation number belongs.",
        "Add the cited key to the .bib file or fix its spelling, then rebuild so biber/bibtex runs.",
    ),
    (
        "pdf-source-unlocated",
        CheckId::Output,
        Severity::Info,
        "PDF findings have a page only",
        "Some findings come from the PDF and have only a page. With a SyncTeX file (`<jobname>.synctex.gz`, which `overfull build` writes) and proofback installed, they also get the source file and line. This note names the input that was missing; it appears once per run.",
        "Build with `overfull build` (or `latexmk -synctex=1`), pass `--synctex <file>` when it is elsewhere, and install proofback (https://github.com/Amet13/proofback) next to overfull.",
    ),
    (
        "pdf-not-tagged",
        CheckId::Accessibility,
        Severity::Error,
        "PDF is not tagged",
        "The PDF has no structure tags, so screen readers cannot tell headings, paragraphs, lists and figures apart.",
        "Add `\\DocumentMetadata{lang=en, pdfstandard=ua-2, pdfversion=2.0, tagging=on}` as the first line of main.tex and compile with LuaLaTeX. An untagged PDF also fails most veraPDF clauses; they are folded into this problem.",
    ),
    (
        "pdf-missing-language",
        CheckId::Accessibility,
        Severity::Error,
        "Document language not set",
        "The PDF does not declare its language, so assistive technology may read it with the wrong voice.",
        "Set `lang=` in `\\DocumentMetadata{...}` (for example `lang=en-US`).",
    ),
    (
        "pdf-missing-title",
        CheckId::Accessibility,
        Severity::Error,
        "Document title missing or not displayed",
        "The PDF has no title in its metadata, or viewers are not told to show it instead of the file name (DisplayDocTitle).",
        "Set `\\hypersetup{pdftitle={...}, pdfdisplaydoctitle=true}` (or `title=` in `\\DocumentMetadata`).",
    ),
    (
        "figure-missing-alt",
        CheckId::Accessibility,
        Severity::Error,
        "Figure without alternative text",
        "A tagged figure has no alt text, so its content is invisible to screen-reader users.",
        "Describe what the figure shows: `\\includegraphics[alt={...}]{file}`, or `\\begin{tikzpicture}[alt={...}]` for TikZ; use `artifact` instead of `alt` for purely decorative images.",
    ),
    (
        "font-not-embedded",
        CheckId::Accessibility,
        Severity::Error,
        "Font not embedded",
        "A font is referenced but not embedded, so the PDF may render differently elsewhere and fails PDF/UA and most venue checks.",
        "Use OpenType or Type 1 fonts (LuaLaTeX with fontspec embeds them); re-export figures with fonts embedded.",
    ),
    (
        "pdfua-not-claimed",
        CheckId::Accessibility,
        Severity::Info,
        "PDF/UA conformance not claimed",
        "The XMP metadata does not claim PDF/UA, so validators and archives will not treat it as accessible.",
        "Add `pdfstandard=ua-2` to `\\DocumentMetadata{...}`.",
    ),
    (
        "verapdf-not-run",
        CheckId::Accessibility,
        Severity::Warning,
        "veraPDF validation not run",
        "veraPDF was not available, so only Overfull\u{2019}s own accessibility checks ran (no full PDF/UA validation). A warning when the profile requires accessibility (thesis, paper) and the CLI could have run it (Docker is available); otherwise, including in the browser and the GitHub Action, a note.",
        "Install veraPDF (https://verapdf.org) and put `verapdf` on PATH, run `overfull check --engine docker`, or run the check in the Overfull Docker image.",
    ),
    (
        "verapdf-error",
        CheckId::Accessibility,
        Severity::Warning,
        "veraPDF could not validate the PDF",
        "veraPDF ran but did not produce a validation result.",
        "Run `verapdf --flavour ua2 <file.pdf>` by hand to see the error; the PDF may be damaged.",
    ),
    (
        "verapdf",
        CheckId::Accessibility,
        Severity::Error,
        "PDF/UA requirement failed (veraPDF)",
        "veraPDF found a PDF/UA violation. Rule ids are `verapdf-<clause>`, e.g. `verapdf-8-2-5-26` for clause 8.2.5.26 of ISO 14289.",
        "Read the clause description in the message; most failures come from untagged content, missing alt text or metadata.",
    ),
];

/// What a veraPDF clause (or clause family) means and how to fix it in LaTeX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct VeraPdfClauseInfo {
    /// Clause prefix: `8.2.5` matches 8.2.5 and 8.2.5.26.
    pub clause: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub fix: &'static str,
}

const CLAUSES: &[VeraPdfClauseInfo] = &[
    VeraPdfClauseInfo {
        clause: "8.2.2",
        title: "Content is neither tagged nor marked as an artifact",
        summary: "Every piece of page content must belong to the structure tree or be marked as an artifact (page numbers, running headers, decorative rules). Untagged content is invisible or confusing to screen readers. Usually caused by packages or drawing code that tagging does not yet support, or by a PDF built without tagging.",
        fix: "Build with `\\DocumentMetadata{\u{2026} tagging=on}` and LuaLaTeX; update TeX Live (tagging support improves every year). Wrap decorative material in `\\tagmcbegin{artifact}`\u{2026}`\\tagmcend` or use the package\u{2019}s `artifact` option; include images with `alt=` or `artifact`.",
    },
    VeraPdfClauseInfo {
        clause: "8.2.5",
        title: "Structure element used where the standard does not allow it",
        summary: "The structure tree breaks a nesting rule of the PDF 2.0 namespace (for example a `Caption` outside a `Figure`/`Table`, or a list item outside `L`). Usually caused by a package or class that tags its output in its own way.",
        fix: "Update TeX Live and the class; remove manual `\\tagstructbegin` code or packages known to break tagging (check https://latex3.github.io/tagging-project/tagging-status/). The evidence lists the offending structure elements.",
    },
    VeraPdfClauseInfo {
        clause: "7.1",
        title: "Tagging and general PDF/UA requirements",
        summary: "The PDF is not tagged, marks content inconsistently, or lacks basic PDF/UA properties (MarkInfo, DisplayDocTitle, the PDF/UA identification in XMP).",
        fix: "Add `\\DocumentMetadata{lang=en, pdfstandard=ua-2, pdfversion=2.0, tagging=on}` as the first line of main.tex, set `\\hypersetup{pdftitle={\u{2026}}, pdfdisplaydoctitle=true}`, and build with LuaLaTeX.",
    },
    VeraPdfClauseInfo {
        clause: "7.18",
        title: "Annotation or link not accessible",
        summary: "Links and other annotations must be tagged (inside a `Link` structure element) and carry a text description (`Contents`). hyperref links from an untagged or partly tagged build fail this.",
        fix: "Build with tagging on (`\\DocumentMetadata{\u{2026} tagging=on}`) so hyperref tags its links; avoid packages that draw their own link annotations.",
    },
    VeraPdfClauseInfo {
        clause: "7.21",
        title: "Font problem (embedding, encoding or Unicode mapping)",
        summary: "A font is not embedded, has no Unicode mapping (ToUnicode), or its widths disagree with the embedded program. Screen readers then cannot extract the text. Common with Type 3 bitmap fonts and figures exported with non-embedded fonts.",
        fix: "Compile with LuaLaTeX and OpenType fonts (fontspec); re-export PDF/EPS figures with fonts embedded (or as outlines). Avoid bitmap (Type 3) fonts.",
    },
    VeraPdfClauseInfo {
        clause: "7.3",
        title: "Figure without alternative text",
        summary: "A `Figure` structure element has no `Alt` (or `ActualText`) description.",
        fix: "Give every figure alt text: `\\includegraphics[alt={\u{2026}}]{file}`, `\\begin{tikzpicture}[alt={\u{2026}}]`; use `artifact` for purely decorative images.",
    },
];

/// The rules the PDF checks can emit.
pub fn pdf_rules() -> Vec<RuleInfo> {
    ROWS.iter()
        .map(|&(id, check, severity, title, summary, fix)| RuleInfo {
            id: id.into(),
            check,
            severity,
            title: title.into(),
            summary: summary.into(),
            fix: fix.into(),
            corpus: None,
        })
        .collect()
}

/// The clauses LaTeX documents fail most often, in table order.
pub fn vera_pdf_clauses() -> &'static [VeraPdfClauseInfo] {
    CLAUSES
}

/// The most specific clause explanation for `clause` (e.g. `8.2.5.26`), if any.
pub fn vera_pdf_clause_info(clause: &str) -> Option<VeraPdfClauseInfo> {
    let c = crate::js::trim(clause);
    CLAUSES
        .iter()
        .filter(|i| {
            c == i.clause || (c.starts_with(i.clause) && c[i.clause.len()..].starts_with('.'))
        })
        .max_by_key(|i| i.clause.len())
        .copied()
}
