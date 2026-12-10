import type { RuleInfo } from '../types.js';

export const venueRules: RuleInfo[] = [
  {
    id: 'page-limit-exceeded',
    check: 'venue',
    severity: 'error',
    title: 'Page limit exceeded',
    summary:
      'The document (or its main text, up to the end label or, without it, up to the References or appendix heading) is longer than the venue allows. A warning instead of an error when the profile is for a past edition (30 days after its deadline): the next edition may allow more.',
    fix: 'Shorten the main text, or move material to an appendix if the venue does not count it.',
  },
  {
    id: 'page-limit-label-missing',
    check: 'venue',
    severity: 'warning',
    title: 'Page-limit end label not found',
    summary:
      'The profile counts pages up to a label (default `overfull:main-end`), but the .aux has no such label. Overfull then counts up to the first References, Bibliography or appendix heading it finds in the PDF or the table of contents; without one it cannot tell where the main text ends and checks nothing more than this warning.',
    fix: 'Put `\\label{overfull:main-end}` right after the last paragraph of the main text and rebuild.',
  },
  {
    id: 'page-limit-unchecked',
    check: 'venue',
    severity: 'info',
    title: 'Page limit not checked',
    summary: 'There was no PDF (or .aux label) to count pages from.',
    fix: 'Build the document first (`overfull build`).',
  },
  {
    id: 'text-outside-block',
    check: 'venue',
    severity: 'warning',
    title: 'Text outside the text block',
    summary:
      "Text on a page of the PDF reaches into the margin, measured against the text block of the venue's style file (2 mm tolerance). Only for venue profiles that record a text block.",
    fix: 'Find the line, table or figure that sticks out (`overfull pages <n>` renders the page) and make it fit. Changing the margins or the text block is usually against the rules.',
  },
  {
    id: 'paper-size-mismatch',
    check: 'venue',
    severity: 'warning',
    title: 'Wrong paper size',
    summary: 'Pages are not the paper size the venue expects (A4 or US Letter).',
    fix: 'Set the paper size in the class options or with `\\usepackage[a4paper]{geometry}` / `letterpaper`.',
  },
  {
    id: 'anonymity-pdf-author',
    check: 'venue',
    severity: 'error',
    title: 'Author name in PDF metadata',
    summary: 'The PDF Author field names a person in a double-blind submission.',
    fix: 'Set `\\hypersetup{pdfauthor={Anonymous}}` for the review version.',
  },
  {
    id: 'anonymity-pdf-path',
    check: 'venue',
    severity: 'warning',
    title: 'Home-directory path in the PDF',
    summary:
      'The PDF metadata (title, subject, keywords, creator, producer) or page text contains a path such as `/home/jsmith/`, `/Users/jsmith/` or `C:\\Users\\jsmith\\`. The folder name is usually the author’s user name, so it can identify them in a double-blind submission. System accounts such as `runner`, `root`, `Shared` and `Public` are ignored.',
    fix: 'Rebuild from a neutral folder and remove the path from the metadata or text.',
  },
  {
    id: 'anonymity-git-identity',
    check: 'venue',
    severity: 'error',
    title: 'Git user or remote owner named in the PDF',
    summary:
      'The PDF metadata (title, subject, keywords, creator, producer) or page text contains the name from the project’s git `user.name` (two or more words) or the owner of its git remote (4 letters or more). Both usually name an author. A remote owner inside a URL or an e-mail address is left to `anonymity-link`. Only the repository’s own `.git/config` is read, and no git command runs.',
    fix: 'Remove the name from the text or metadata for the review version.',
  },
  {
    id: 'anonymity-image-metadata',
    check: 'venue',
    severity: 'warning',
    title: 'Figure metadata names a person or a path',
    summary:
      'An included figure (PNG, JPEG or PDF) carries an Author, Artist, Copyright or `dc:creator` field, or a home-directory path such as `/home/jsmith/`, in its EXIF, XMP, text chunks or PDF information. Reviewers who open the figure can read it, so it can identify the authors of a double-blind submission. Tool names (Software, Producer) alone are not reported.',
    fix: 'Strip the metadata (`exiftool -all= figure.png`) or re-export the figure, then rebuild.',
  },
  {
    id: 'anonymity-pdfauthor-source',
    check: 'venue',
    severity: 'error',
    title: 'pdfauthor in the sources names a person',
    summary:
      'The sources set `pdfauthor` (in `\\hypersetup`, the `hyperref` options or `\\pdfinfo`) to a name, directly or through a macro. The PDF Author field will carry it, whatever `\\author` says. This check reads the sources, so it works before the PDF is built.',
    fix: 'Set `pdfauthor={Anonymous}` (or remove it) for the review version.',
  },
  {
    id: 'anonymity-figure-filename',
    check: 'venue',
    severity: 'warning',
    title: 'Figure file name contains an author name',
    summary:
      'An `\\includegraphics` file name contains a part of a name given in `\\author` (at least four letters), for example `smith_fig2.pdf`. The name appears in the submission bundle and in link targets, so it can identify the authors of a double-blind submission.',
    fix: 'Rename the file (for example `fig_ablation.pdf`) and update the `\\includegraphics` path.',
  },
  {
    id: 'anonymity-author-named',
    check: 'venue',
    severity: 'error',
    title: 'Author named in the source',
    summary: '`\\author{...}` contains names in a double-blind submission.',
    fix: 'Use `\\author{Anonymous}` or the venue class’s anonymous/review option.',
  },
  {
    id: 'anonymity-acknowledgments',
    check: 'venue',
    severity: 'warning',
    title: 'Acknowledgments in an anonymous submission',
    summary:
      'Acknowledgments often name people, grants or institutions and break anonymity. With a PDF, only an acknowledgments heading printed in it counts; without one, the sources are searched.',
    fix: 'Remove the acknowledgments until the camera-ready version.',
  },
  {
    id: 'anonymity-self-reference',
    check: 'venue',
    severity: 'info',
    title: 'Possible self-identifying phrase',
    summary: 'Phrases such as "our previous work [3]" reveal who the authors are.',
    fix: 'Refer to your earlier work in the third person.',
  },
  {
    id: 'disclosure-missing',
    check: 'venue',
    severity: 'error',
    title: 'AI-use disclosure missing',
    summary:
      'The venue asks authors to state whether and how generative AI tools were used; no such statement was found.',
    fix: 'Add a short section, e.g. `\\section*{Use of Generative AI}\\label{overfull:disclosure}`. The author writes the statement: which AI tools were used and for what, and that the authors checked the output. Only the author can say whether none were used.',
  },
  {
    id: 'disclosure-placeholder',
    check: 'venue',
    severity: 'error',
    title: 'AI-use disclosure is a placeholder',
    summary:
      'The disclosure section exists but still holds placeholder text or almost nothing. Submitting it as is misstates how the paper was written.',
    fix: 'The author writes the statement: which AI tools were used and for what, and that the authors checked the output. Only the author can say whether none were used.',
  },
  {
    id: 'required-section-missing',
    check: 'venue',
    severity: 'error',
    title: 'Required section missing',
    summary:
      'The venue profile lists a section the author instructions require (for ACL and EMNLP: Limitations), and no heading in the sources (or short line in the PDF) matches it. Overfull checks that it exists, never what it says.',
    fix: 'Add the section, usually unnumbered (`\\section*{Limitations}`). The author writes it.',
  },
  {
    id: 'checklist-missing',
    check: 'venue',
    severity: 'error',
    title: 'Paper checklist missing',
    summary:
      'The venue requires a paper checklist (NeurIPS Paper Checklist) and neither a heading for it nor its answer macros were found.',
    fix: "Add the checklist from the venue's official kit and keep its questions unchanged.",
  },
  {
    id: 'checklist-unfinished',
    check: 'venue',
    severity: 'error',
    title: 'Paper checklist not finished',
    summary:
      'The checklist still has the template markers: an unanswered `\\answerTODO`, an unfilled `\\justificationTODO`, or the instruction block that must be deleted. Overfull never judges the answers themselves.',
    fix: 'Answer every item with the provided macros, write the justifications, and delete the instruction block while keeping the section heading.',
  },
  {
    id: 'arxiv-absolute-path',
    check: 'venue',
    severity: 'error',
    title: 'Absolute path (arXiv)',
    summary: 'arXiv compiles only the uploaded files, so absolute paths break the build.',
    fix: 'Use paths relative to the main file.',
  },
  {
    id: 'float-after-main-end',
    check: 'venue',
    severity: 'warning',
    title: 'Figure or table floated past the end of the main text',
    summary:
      'A main-text figure or table landed on a page after the page-limit end label. It may escape the page count, but reviewers see it among the references or appendix.',
    fix: 'Place the float earlier (`[t]`/`[htbp]`, or closer to its first reference) so it lands before the end label, or move it to the appendix on purpose.',
  },
  {
    id: 'arxiv-unsupported-engine',
    check: 'venue',
    severity: 'error',
    title: 'Built with LuaLaTeX (arXiv)',
    summary:
      'arXiv compiles LaTeX with pdfLaTeX or XeLaTeX, not LuaLaTeX. A paper that only builds with LuaLaTeX (Lua code, luatexja) fails there, and a LuaLaTeX log says nothing about the arXiv build.',
    fix: 'Build with pdfLaTeX (`latexmk -pdf`) or XeLaTeX (`latexmk -xelatex`) and check that log with `--log`.',
  },
  {
    id: 'arxiv-eps-pdflatex',
    check: 'venue',
    severity: 'warning',
    title: 'EPS figure with pdfLaTeX (arXiv)',
    summary:
      'pdfLaTeX cannot include .eps files directly, and arXiv will not convert them for you.',
    fix: 'Convert figures to PDF with `epstopdf` and include the .pdf.',
  },
  {
    id: 'arxiv-shell-escape',
    check: 'venue',
    severity: 'warning',
    title: 'Shell escape needed (arXiv)',
    summary: 'Packages such as `minted` need `-shell-escape`, which arXiv does not enable.',
    fix: 'Switch to `listings`, or pre-generate the output and upload it.',
  },
  {
    id: 'arxiv-missing-bbl',
    check: 'venue',
    severity: 'warning',
    title: 'Neither .bbl nor .bib in the upload (arXiv)',
    summary:
      'arXiv builds the bibliography itself from the uploaded .bib files (BibTeX, or Biber when biblatex selects it), or uses an uploaded .bbl named like the main file. With neither, it blocks the submission.',
    fix: 'Add the .bib files the document names to the project, or upload the .bbl named like the main file (`main.tex` → `main.bbl`; copy a `<jobname>.bbl` to that name).',
  },
  {
    id: 'arxiv-bbl-version',
    check: 'venue',
    severity: 'warning',
    title: 'biblatex .bbl in a format arXiv cannot read',
    summary:
      'A biblatex .bbl must match the biblatex and Biber on arXiv: TeX Live 2025, the default, reads .bbl format 3.3 only (checked 2026-11-17). A .bbl from a newer or older TeX Live breaks the bibliography there.',
    fix: 'Upload the .bib files without the .bbl so arXiv runs Biber itself, or build the .bbl with arXiv’s TeX Live (2025: biblatex 3.20, Biber 2.20).',
  },
  {
    id: 'arxiv-filename-space',
    check: 'venue',
    severity: 'warning',
    title: 'File name with spaces (arXiv)',
    summary: 'arXiv’s processing breaks on file names containing spaces.',
    fix: 'Rename files using - or _ instead of spaces.',
  },
  {
    id: 'venue-profile-stale',
    check: 'venue',
    severity: 'info',
    title: 'Venue profile may be out of date',
    summary:
      'The profile is for an edition whose submission deadline passed more than 30 days ago, or it was last compared with the venue’s official pages more than 14 months ago. Page limits, style files and policies change between years.',
    fix: 'Read the venue’s current author instructions (the profile lists its sources) and compare them with what Overfull reports.',
  },
  {
    id: 'style-file-modified',
    check: 'venue',
    severity: 'warning',
    title: 'Style file differs from the official one',
    summary:
      'The project’s copy of a style or class file named by the profile does not match the SHA-256 recorded for the official file. Venues often reject papers built with a changed style file. Only profiles that record a hash are checked; a copy with Windows line endings is compared after converting them.',
    fix: 'Download the style file again from the venue’s page and keep your own changes in separate files.',
  },
  {
    id: 'layout-tampering',
    check: 'venue',
    severity: 'warning',
    title: 'Source squeezes the layout',
    summary:
      'The source uses a command often used to fit more text on a page: a negative `\\vspace` next to a figure, table or heading, negative float or equation spacing, line spacing below 1, `savetrees`, or (for profiles that name a style file) changed margins, text block or base font size. Overfull cannot tell whether your venue allows it.',
    fix: 'Check that your venue allows this. If it does not, remove the command and shorten the text instead.',
  },
  {
    id: 'anonymity-link',
    check: 'venue',
    severity: 'warning',
    title: 'Link that can identify the authors',
    summary:
      'An anonymous submission links to a repository or page of the authors: its owner (`github.com/<user>`, GitLab, Bitbucket, `*.github.io`, Google Sites, `~user`) owns the project’s git remote or looks like an author’s name from `\\author` or the PDF metadata, or the text calls it the authors’ own ("our code"). Other people’s repositories are not reported, except when there is no git remote and no name to compare with. Links to anonymous.4open.science are allowed.',
    fix: 'Use an anonymized copy such as anonymous.4open.science, or remove the link for the review version. Ignore the warning for links that are not yours.',
  },
  {
    id: 'tex-file-skipped',
    check: 'venue',
    severity: 'info',
    title: 'Source file not read',
    summary:
      'A .tex/.sty/.cls file in the project was not read for the venue checks: it is not a regular file (a pipe, socket or device) or it is larger than 20 MB.',
    fix: 'Nothing to do if the file is not part of the document. Otherwise replace it with a regular file of normal size.',
  },
  {
    id: 'project-files-truncated',
    check: 'venue',
    severity: 'warning',
    title: 'Project folder too large to read completely',
    summary:
      'The project folder has more than 20000 files and folders, not counting version control, `node_modules`, Python environments and caches. Overfull reads the folders nearest the top first and stops there, so sources deeper down may not be checked.',
    fix: 'Move data sets, environments and build output out of the project folder, or run Overfull in the folder that holds the paper.',
  },
  {
    id: 'review-records-in-source',
    check: 'venue',
    severity: 'warning',
    title: 'Review records in the submission source',
    summary:
      "The project holds review records: proofback's `.proofback/`, `notes/reviews.md`, `notes/response.md` or an answered PDF (`*-answered.pdf`). Uploaded with the source to arXiv or to a venue that takes source files, they publish confidential reviews. Runs under `arxiv` and every anonymous profile; an error under an anonymous profile when a round in `.proofback/` is not anonymized and names a reviewer. Only paths are reported, never reviewer text or names.",
    fix: 'Leave the reported paths out of the source you upload (build the archive from a list of files). Set `venue.reviewRecords: ignore` in overfull.yml to turn the rule off.',
  },
  {
    id: 'placeholder-text',
    check: 'venue',
    severity: 'warning',
    title: 'Placeholder text left in the sources',
    summary:
      'The .tex sources hold "Lorem ipsum" filler, a `\\lipsum` command, a `todonotes` note (`\\todo`, `\\missingfigure`), or a `TODO`, `FIXME` or `XXX` marker (capitals, or `\\TODO`-style macros) outside comments. Such text is easy to miss in the PDF and embarrassing in print. Runs under every profile. With a PDF, filler that shows on a page but is not in the sources (text from a package or a generated file) is reported with its page number. Only the place is reported, and nothing is rewritten.',
    fix: 'Replace the filler with the real text, resolve and delete the note, or load `todonotes` with the `disable` option.',
  },
  {
    id: 'leftover-color',
    check: 'venue',
    severity: 'warning',
    title: 'Colored or highlighted change text left in the sources',
    summary:
      'The .tex sources hold `\\textcolor`/`\\color` text in a plain primary color (red, blue, green and similar), `soul` markup (`\\hl`, `\\st`) or `changes` markup (`\\added`, `\\deleted`, `\\replaced`, `\\highlight`, `\\comment`) outside comments. These are usually co-author edits that were meant to be removed. Runs under every profile. Only the file and line are reported, and nothing is rewritten.',
    fix: 'Accept the edit and remove the markup, or load `changes` with the `final` option.',
  },
  {
    id: 'draft-leftovers',
    check: 'venue',
    severity: 'warning',
    title: 'Draft watermark or line numbers left in the sources',
    summary:
      'The .tex sources load a draft watermark (`draftwatermark`, `watermark`, `\\SetWatermarkText`) outside comments. Under a profile for arXiv they also report `lineno` line numbers (`\\usepackage{lineno}`, `\\linenumbers`), which some venues require in review but nobody wants in a public version. Only the file and line are reported, and nothing is rewritten.',
    fix: 'Remove the watermark package and its settings, and the `lineno` package for arXiv.',
  },
];
