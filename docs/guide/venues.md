---
title: Venues
description: Venue profiles (built-in and from venues/), venue fields in overfull.yml, how profiles resolve, page-limit counting, anonymity, layout and style-file checks, and AI-use disclosure.
order: 33
section: Checks
---

The `venue` check applies the rules of the place you are submitting to. Overfull
does not know every conference and journal. You choose a built-in profile and
fill in the rules from the venue's call for papers or author guide.

## Profiles

Set one in `overfull.yml`, or pass it for a single run:

```yaml
profile: paper
```

```sh
overfull check --profile arxiv
```

| Profile | Use for | Defaults |
| --- | --- | --- |
| `generic` | Any LaTeX document | Accessibility `recommended`, disclosure `off` |
| `thesis` | Theses and dissertations | Accessibility `required` (PDF/UA output), disclosure `off`, no page limit |
| `paper` | Conference and journal papers | Disclosure `recommended`, accessibility `required` |
| `arxiv` | Source packages for arXiv | arXiv packaging rules on, accessibility `recommended`, disclosure `off` |
| `double-blind` | Anonymous review | Anonymity checks on, disclosure and accessibility `recommended` |

No profile sets a page limit, and all of them accept any paper size. Set
`pageLimit` and `paper` under `venue:`. All profiles run all five checks.

`generic` and `thesis` set no venue rule: no page limit, paper size, anonymity,
disclosure or style file. Under them the venue check reports *not checked* (choose a
venue profile), not a pass, unless a rule every profile runs, such as
`review-records-in-source`, `placeholder-text`, `leftover-color`, `draft-leftovers` or
`hidden-text`, finds something.

Without `overfull.yml`, `overfull check` uses the profile `init --here` would write:
the venue whose style or class file the project has or loads (`\usepackage{iclr2027_conference}`
gives `iclr-2027`), `thesis` for a report-like class with chapters, else `generic`.
The browser check does the same with its default, "Detect from the files", and names
the venue it found under the menu.

Fields under `venue:` in `overfull.yml` override the profile.

## Venue profiles from data

Besides the five built-in profiles, a profile can come from a data file in the
repository's `venues/` folder, one YAML file per venue (for example
`neurips-2027.yml`). Use it by id:

```yaml
profile: neurips-2027
```

Each file records where its values came from, so you can check them:

| Field | Meaning |
| --- | --- |
| `id`, `name` | Profile id (the file name without `.yml`) and display name. |
| `year` | The venue year, or `rolling`. |
| `source` | Official pages the values were read from. Required. |
| `checkedOn` | The day those pages were read (`YYYY-MM-DD`). Required. |
| `deadline` | The full-paper submission deadline of that edition (`YYYY-MM-DD`), when the sources state it. |
| `extends` | Built-in profile that supplies the other defaults (default `generic`). |
| `paper` | `a4`, `letter` or `any`. |
| `pageLimit` | `max`, optional `endLabel`, and the words `counts` and `excludes` describing what the venue counts. |
| `anonymous` | Double-blind review. |
| `disclosure`, `accessibility` | `required`, `recommended` or `off`. |
| `styleFiles` | Required style or class file names, each with an optional `sha256` of the official file. |
| `figures` | Thresholds and severity for `low-resolution-image` and `figure-text-too-small`: `minDpi`, `minTextPt`, `severity` (`warn`, `error`, `off`). Set only from a venue's stated figure requirements. |
| `textBlock` | The text block from the official style file, in millimetres: `widthMm`, and optionally `heightMm`, `leftMm`, `topMm`. Without `leftMm` the block is centred; without `topMm` and `heightMm` only the width is checked. |
| `anonymizedByClass` | The class or style that prints "Anonymous" itself in review mode: `package`, and optionally `withOptions` (review mode needs one of them), `unlessOptions` and `unlessCommands` (these turn it off). While it is in review mode, names in `\author` are not reported. |
| `notes` | Free text. |

The files are checked and compiled into the generated data
`crates/overfull-venue/data/venues.json` by `node scripts/build-venues.mjs`
(`pnpm venues:check` in CI). Overfull never reads YAML at run time, so
it works in the browser too. Adding a venue is described in
[CONTRIBUTING.md](https://github.com/amet13/overfull/blob/main/CONTRIBUTING.md).

### How a profile is resolved

1. `profile: <id>` looks the id up among the built-in profiles, then among the
   venue profiles. An unknown id is an error that lists both.
2. A venue profile starts from the built-in profile named by its `extends`
   (default `generic`) and applies its own fields on top.
3. Fields under `venue:` in `overfull.yml`, and `--profile`, are applied last.
   `venue.pageLimit` is merged field by field, so setting only `max` keeps the
   profile's `endLabel`. An inline profile can also set `extends: <id>` with any
   venue id.

### Old profiles

A profile whose `checkedOn` is more than 14 months old adds an info note,
`venue-profile-stale`: it may be out of date. Read the venue's current pages
(listed in the note) before you submit.

The same note appears when the profile's `deadline` passed more than 30 days ago:
the profile describes that edition, and the next one may have other rules. For a
camera-ready version, follow the venue's final instructions. A page limit over
the past edition's limit is then a warning, not an error, and says which
edition the limit is from; paper size, anonymity and style-file rules keep their
severity.

## Venues included

Profiles in the repository's `venues/` folder. Each was read from the venue's
own official pages on the day shown; the pages are listed in the `source` field
of its file. Rules change every year, so read the venue's call for papers or
author instructions before you submit: the profile is a starting point, and
fields the venue's pages did not state are left out.

| Id | Venue | Edition | Last checked |
| --- | --- | --- | --- |
| `neurips-2026` | NeurIPS main track | 2026 | 2026-11-10 |
| `iclr-2027` | ICLR | 2027 | 2026-11-10 |
| `icml-2026` | ICML | 2026 | 2026-11-10 |
| `icml-2027` | ICML | 2027 | 2026-12-31 |
| `colm-2026` | COLM | 2026 | 2026-12-30 |
| `ijcai-2027` | IJCAI-ECAI main track | 2027 | 2026-12-28 |
| `uai-2027` | UAI | 2027 | 2026-12-31 |
| `cvpr-2027` | CVPR | 2027 | 2026-11-10 |
| `eccv-2026` | ECCV | 2026 | 2026-11-11 |
| `aistats-2027` | AISTATS | 2027 | 2026-11-11 |
| `aaai-2027` | AAAI main technical track | 2027 | 2026-11-10 |
| `acl-2027` | ACL main conference | 2027 | 2026-12-24 |
| `acl-rolling-review` | ACL Rolling Review (long papers) | rolling | 2026-12-14 |
| `emnlp-2026` | EMNLP main conference | 2026 | 2026-12-14 |
| `springer-lncs` | Springer LNCS and related proceedings series | rolling | 2026-11-10 |
| `ieee-conference` | IEEE conference proceedings (IEEEtran, conference mode) | rolling | 2026-11-10 |
| `acm-sigconf` | ACM conference proceedings (acmart, sigconf) | rolling | 2026-11-10 |

## Venue fields

```yaml
venue:
  pageLimit: { max: 9, endLabel: overfull:main-end }
  anonymous: true
  disclosure: required
```

| Field | Meaning |
| --- | --- |
| `pageLimit.max` | Maximum number of pages that count. |
| `pageLimit.endLabel` | Count only up to the page with this label. |
| `paper` | Expected paper size: `a4`, `letter` or `any`. |
| `anonymous` | Run anonymity checks. |
| `disclosure` | `required` (a missing statement is an error), `recommended` (a missing statement is `info`) or `off`. |
| `accessibility` | `required` (problems are errors), `recommended` (warnings) or `off` (check skipped). |
| `arxiv` | Apply the arXiv packaging rules. |
| `reviewRecords` | `ignore` turns off the review-records rule (below). |

The full list is in the [configuration reference](./config.md).

## Page limits

Many venues limit the main text and let references and appendices run longer.
Put a label where the counted part ends:

```latex
... last paragraph of the conclusion.

\label{overfull:main-end}
\printbibliography
```

and set `endLabel: overfull:main-end`. Overfull reads the page of that label
from the `.aux` file and compares it with `max`. A partial page counts as a full
page. Without `endLabel`, every page counts.

If the label is not in the `.aux`, the check reports `page-limit-label-missing`
(warning) and looks for where the main text ends: the first References,
Bibliography or appendix heading, in the PDF text or the `.aux` table of
contents. The main text ends on the page before that heading when the heading
opens its page, else on the heading's page. When it finds no such heading, it
cannot tell where the main text ends and reports nothing more than the warning:
counting every page against a limit for the main text would be a false error.
The label is still the reliable way; `overfull init --here` prints the line to add.

Going over the limit is `page-limit-exceeded` (error). The venue line of the
report shows the count as "main text N pages, limit M (T in total)": N pages of
main text, a limit of M, and T pages in the whole PDF. Without `endLabel` it
reads "T pages, limit M".

If you are over, fix the content. Changing fonts, margins or spacing usually
breaks the venue's formatting rules and can get a paper desk-rejected. The
`fit-page-limit` skill describes what agents may and may not do.

## Style files and layout

Three checks guard the venue's formatting rules. The first two work on the
source and run without a PDF; the third measures the PDF.

`style-file-modified` (warning) compares the project's copy of a style file the
profile names with the SHA-256 recorded for the official file. It runs only for
style files whose profile records a hash, and only for files Overfull reads
(`.sty`, `.cls`). A copy with Windows line endings is compared after converting
them. Download the file again from the venue's page and keep your changes in
other files.

`layout-tampering` (warning) lists commands often used to squeeze text into a
page limit, with file and line:

- a negative `\vspace` or `\vskip` within three lines of a figure, table, caption
  or heading;
- negative float or equation spacing (`\textfloatsep`, `\abovecaptionskip` and
  similar);
- `\baselinestretch`, `\linespread` or `\setstretch` below 1;
- the `savetrees` package;
- when the profile names a style file: `\textheight`, `\textwidth`,
  `\columnsep`, margin lengths or `geometry` options, and a changed base font
  size (class option such as `10pt`, `\normalsize` redefined).

`text-outside-block` (warning) measures where the text sits on every page of the
PDF and reports a page whose text reaches past the venue's text block by more
than 2 mm, with how far and on which side. Bare numbers (the line numbers of
review versions) do not count. It runs only for profiles that record a
`textBlock`. Render the page with `overfull pages <n>` to find the
line, table or figure that sticks out.

Each message ends with "check that your venue allows this": the check does not
know your venue's rules, and some venues allow some of these. It runs only for
profiles that set a page limit or name a style file, never for `generic` or
`thesis`. Class files and the style files the profile names are not scanned.

## Supplementary archive

`overfull check --supplement <folder|zip>` also checks the supplement you upload with the paper. Nothing changes without the flag.

- the total size, against `--supplement-max-mb N` (take N from the venue call; Overfull does not guess it) (`supplement-too-large`, error);
- `.git` and other version control folders, caches (`__pycache__`, `.ipynb_checkpoints`), editor folders and system files (`.DS_Store`, `.env`) (`supplement-forbidden-entry`, warning);
- no README at the top (`supplement-no-readme`, info);
- an author name (from `--supplement-author a,b` and the git `user.name`), an email address or a home-directory path in a file name or text file, with file and line (`supplement-anonymity`, error);
- a path that is missing or a damaged zip (`supplement-unreadable`, error).

Findings appear in the venue check. Files over 200 KB and binaries are not read for text.

## Anonymity

With `anonymous: true` (or the `double-blind` profile), Overfull checks:

- the PDF's Author metadata field (`anonymity-pdf-author`, error);
- a home-directory path with a user name in the PDF metadata or text (`anonymity-pdf-path`, warning);
- the git `user.name` or the git remote owner written in the PDF metadata or text (`anonymity-git-identity`, error);
- author names or home-directory paths in the metadata of figure files: PNG text chunks, JPEG EXIF/XMP, PDF figure information (`anonymity-image-metadata`, warning);
- `pdfauthor` set to a name in the sources, directly or through a macro (`anonymity-pdfauthor-source`, error);
- figure file names that contain a part of an `\author` name (`anonymity-figure-filename`, warning);
- the content of `\author` (`anonymity-author-named`, error). Simple macros
  defined in the project (`\newcommand\PaperAuthors{...}`, `\def`) are expanded
  first, so `\author{\PaperAuthors}` is checked too. Many venue classes print
  "Anonymous" themselves in review mode and ask you to keep the real names in
  `\author`; for those profiles (NeurIPS, ICML, ICLR, COLM, UAI, AAAI, CVPR, ECCV, AISTATS,
  ACL Rolling Review, EMNLP) the check is skipped while the class is loaded in
  review mode, and its fix names the option to change when it is not;
- an acknowledgments section, which often names people and grants
  (`anonymity-acknowledgments`, warning). When there is a PDF, only an
  acknowledgments heading printed in it counts, so a section that an `\if`
  switch leaves out in anonymous mode (as in the paper template) is not
  reported; without a PDF the sources are searched;
- phrases such as "our previous work" (`anonymity-self-reference`, info).

- links that can identify the authors (`anonymity-link`, warning): your own
  `github.com/<user>` (or GitLab, Bitbucket) pages, `*.github.io`, Google Sites
  or `~user` pages, and institutional (`.edu`, `.ac.*`) pages. A link counts as
  yours when its owner owns the project's git remote (read from `.git/config`),
  when it looks like an author's name (from `\author`, even when the venue class
  hides it in review mode, or from the PDF metadata), or when the text presents
  it as your own ("our code", "we release", "code is available at"). Links to
  other people's repositories, such as a library the paper uses, are not
  reported. With no git remote and no names to compare with, every such link is
  reported, because the check cannot tell whose it is; ignore it then. Links to
  `anonymous.4open.science` are allowed.

It cannot catch everything. Also check for other first-person self-citations,
links to repositories or websites the check does not know, file names and comments in the
source if you upload it, and names in figure images.

## AI-use disclosure

Policies on AI use in writing and reviewing differ between venues and change
often. Read the venue's current policy page before you submit. Some starting
points:

- [ACM policy on authorship](https://www.acm.org/publications/policy-on-authorship)
- [Springer Nature editorial policies](https://www.springernature.com/gp/policies/editorial-policies)
- [Elsevier generative AI policies for journals](https://www.elsevier.com/about/policies-and-standards/generative-ai-policies-for-journals)

For conferences (NeurIPS, ICML, ACL, CVPR and others), the policy is usually in
that year's call for papers or author guidelines. Universities set their own
rules for theses; ask your graduate school.

If the venue requires a statement, set `disclosure: required`. The check then
reports `disclosure-missing` as an error when it finds no disclosure in the
document. It recognises a heading that mentions both AI and its use (for example
`\section*{Use of Generative AI}`) or the label `\label{overfull:disclosure}`
anywhere in the source:

```latex
\section*{Use of Generative AI}\label{overfull:disclosure}
We used ... for ...
```

The check confirms that a statement exists and is not a placeholder: text such
as "TODO" or "TBD", or fewer than 40 characters, is reported as
`disclosure-placeholder` (an error with `required`, a warning with
`recommended`). It cannot tell whether the statement is accurate or meets the
venue's policy. The
`write-disclosure` skill lets an agent draft a statement from what actually
happened in the repository. You must read, correct and approve it. See
[Responsible use](./responsible-use.md).

## Required sections and checklists

Some venues reject a paper that lacks a section or checklist: ACL Rolling Review
and EMNLP want a Limitations section, NeurIPS a paper checklist. Profiles list
them in `requiredSections` (a `title` and a case-insensitive `match` regular
expression tested against heading text) and `checklist`:

```yaml
requiredSections:
  - title: Limitations
    match: '^limitations?$'
checklist:
  title: NeurIPS Paper Checklist
  match: 'paper checklist'
```

`required-section-missing` and `checklist-missing` (errors) say the heading is
absent; the check reads the `.tex` sources, or short lines of the PDF when there
are none. `checklist-unfinished` reports the template's own markers left in the
sources: `\answerTODO`, `\justificationTODO` and the "Delete this instruction
block" text. Overfull never judges what an answer says.

## arXiv

`overfull check --profile arxiv` adds rules for arXiv's build system:

- no absolute paths in `\input`, `\includegraphics`, `\addbibresource` and similar
  commands (`arxiv-absolute-path`, error);
- no spaces in file names (`arxiv-filename-space`, warning);
- no `.eps` figures when the build log shows pdfLaTeX (`arxiv-eps-pdflatex`,
  warning);
- no `minted` or other shell-escape features (`arxiv-shell-escape`, warning);
- the bibliography sources (`arxiv-missing-bbl`, warning). arXiv runs BibTeX,
  or Biber when biblatex selects it, on the uploaded `.bib` files, or uses an
  uploaded `.bbl` named like the main file (`main.tex` → `main.bbl`). The rule
  fires only when neither is in the project;
- a shipped biblatex `.bbl` in a format arXiv can read (`arxiv-bbl-version`,
  warning). The first lines of a biblatex `.bbl` give its format. arXiv's
  default TeX Live 2025 (biblatex 3.20, Biber 2.20) reads format 3.3 only; its
  TeX Live 2023 reads 3.2 and 3.3. A `.bbl` built with another TeX Live breaks
  the bibliography on arXiv: upload the `.bib` files instead, or build the
  `.bbl` with TeX Live 2025. BibTeX `.bbl` files have no format line and are not
  checked;
- a LuaLaTeX build log (`arxiv-unsupported-engine`, error): arXiv compiles with
  pdfLaTeX or XeLaTeX, not LuaLaTeX.

## ACM front matter

Under `acm-sigconf` (or any profile that requires `acmart.cls`), `acm-front-matter`
reports a paper with no `\ccsdesc` CCS concepts or no `\setcopyright`, and a `\ccsdesc`,
`\acmDOI`, `\acmISBN` or `\acmConference` that still holds the sample text of the acmart
template. The values come from the CCS tool and your ACM rights confirmation email; Overfull
only checks that they are filled in. It is a warning. For camera-ready set `leftovers: error`
under `venue:`.

## Hidden text

`hidden-text` reports text a reader cannot see (white, an invisible render mode, full
transparency, a near-zero font size) that is worded for a reviewer or a model, for
example "ignore previous instructions". It reads the sources under every profile. It is
an error under the ICML, CVPR, ACL and EMNLP profiles, because these venues
desk-reject prompt injection ([ICML](https://icml.cc/Conferences/2026/PeerReviewEthics),
[CVPR](https://cvpr.thecvf.com/Conferences/2027/AuthorGuidelines),
[ARR](https://aclrollingreview.org/cfp)), and a warning otherwise.

## Review records

Under `arxiv` and every anonymous profile, `review-records-in-source` reports
review records in the project: [proofback](https://github.com/Amet13/proofback)'s
`.proofback/` directory (once, not per file), `notes/reviews.md`,
`notes/response.md` and any `*-answered.pdf`. Uploaded with the source, they
publish confidential reviews. Each is a warning: leave it out of the upload.
Under an anonymous profile it is an error when a round in `.proofback/rounds/`
is not anonymized and names a reviewer (`proofback import --anonymize-authors`
avoids this). The rule reports paths only, never reviewer text or names. Set
`venue.reviewRecords: ignore` to turn it off. The browser check runs it too on
a dropped `.zip` or folder.

arXiv's own rules change; read its [submission help](https://info.arxiv.org/help/submit_tex.html)
before you upload. The TeX Live versions and `.bbl` formats above were read
from that page and arXiv's [TeX Live page](https://info.arxiv.org/help/faq/texlive.html)
on 2026-11-17.

The paper template handles this: it builds with LuaLaTeX by default and with
pdfLaTeX for arXiv with `make arxiv` (`latexmk -pdf -jobname=paper-arxiv`, so
`paper.pdf` stays). Upload `references.bib` and let arXiv run Biber. The template
workflow builds and checks this version on every push. The `.eps` rule reads
the log it is given, so to check the pdfLaTeX build, point `check` at its files:

```sh
make arxiv
overfull check --profile arxiv --checks build,output,venue \
  --log paper-arxiv.log --pdf paper-arxiv.pdf --aux paper-arxiv.aux
```

The thesis template builds with LuaLaTeX and has no pdfLaTeX build. Plan for this before your
first arXiv submission with it. The `prepare-arxiv` skill covers comment
removal with `arxiv_latex_cleaner`.
