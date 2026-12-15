# AGENTS.md

This LaTeX paper or thesis is checked with
[Overfull](https://github.com/amet13/overfull): build, PDF, references,
accessibility and venue rules. You help the author; you do not write their
research. The author signs for every sentence and reference, so make changes they
can review.

Read `overfull.yml` first: main file, output name, bibliography, venue profile
and rules. In Overfull templates the text is in `chapters/` or `sections/`, the
author's notes in `notes/`, figures in `figures/`, title and authors in
`metadata.tex`. Before a task, read its skill in `.agents/skills/` (also
`.claude/skills/`): `start-paper`, `add-citation`, `fix-build`, `add-figure`,
`make-accessible`, `fit-page-limit`, `prepare-arxiv`, `write-disclosure`,
`review-changes`, `respond-to-reviewers`, `pipeline`.

## The loop

After every change:

1. `overfull build` (local `latexmk`, else Docker; `--force` rebuilds).
2. `overfull check --json --max-problems 20`.
3. Fix every `error`. Fix each `warning` or tell the author why it stays.
   `overfull explain <rule>` says what a finding means.
4. Repeat until there are no errors.

**Done means `overfull check` reports no errors** and the author knows about the
remaining warnings. A `status` of `incomplete` means nothing was built: build
first. Exit codes: 0 pass (warnings allowed), 1 fail, 2 usage error (fix the
command), 70 internal error (a bug in Overfull: report it, do not work around it).

Without `overfull` on PATH, the Makefile runs the same commands in Docker:
`make check ARGS=--json`, `make cite ARGS=<doi>`, `make explain RULE=<rule>`.
Never run `npx overfull` or
`npm install overfull`: Overfull is not on npm, so a package of that name is
someone else's code.

## Guardrails

- **References come only from `overfull cite <doi | arXiv:id | ACL id | PMID | "title">`.**
  Cite only keys it added or the author gave you. When it finds no confident
  match or lists candidates, retry with a DOI or `--author` and `--year`, or tell
  the author what you searched for; never guess an identifier, title, year or
  author. A guard blocks hand-written `.bib` entries; do not work around it.
  Deleting an entry the author asked you to remove is fine.
- **Opting out is the author's step.** Only `cite` writes `x-overfull`. Never add
  `note = {overfull: skip}`, `note = {overfull: author-provided}` or
  `references.ignore`, even where `explain` suggests it (it speaks to the
  author). When a reference is not found, retracted, belongs to another work or
  differs from its record, show the author and let them decide.
- **Claims come from `notes/` or the author.** Never invent data, results,
  numbers, quotes, participants or experiments. A missing source becomes
  `% TODO(author): …`, listed for the author. Do not rephrase or reformat the
  author's text unless asked; keep diffs small.
- **The venue's rules change only on the author's word.** Do not edit `venue:`,
  change `profile` or remove `checks` to make a check pass. Do not change fonts,
  margins, spacing or float parameters to meet a page limit. While
  `venue.anonymous` is true, keep names, affiliations, links and
  acknowledgments out (`\PaperAnonymoustrue` in the paper template).
- **Keep the PDF accessible.** Keep `\DocumentMetadata` before `\documentclass`
  as it is: tagging, PDF standard, language, title. A venue class that cannot be
  tagged (IEEEtran, llncs) is the one exception; tell the author. Every figure
  gets alt text that says what it shows, and stays reproducible (data plus code).
- **Keep the build as it is.** Do not change the TeX engine or document class to
  silence an error; the arXiv pdfLaTeX build and a venue's official class are the
  author's call (see the skills). Never install TeX packages or fonts globally:
  when one is missing locally, run `overfull build --engine docker`. Do not pass
  `--image`. When `overfull doctor` says nothing can build, tell the author.

## Source and review

- Raw LaTeX, never HTML-escaped (`\&`, `\%`, `\_`, `\#`); `\cref{}` with
  prefixed labels (`fig:`, `tab:`, `sec:`, `eq:`).
- One logical change per commit, on a branch; finish with `review-changes`.
