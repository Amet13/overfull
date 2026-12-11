# ML paper corpus

Small, invented projects that look like NeurIPS, ICML, CVPR and arXiv submissions
(tikz figures, algorithm2e, natbib and biblatex, subfiles, appendices, a paper checklist,
anonymity slips, draft leftovers). No third-party text is committed.

Each folder has an `expected.json` with the venue profile and the exact problems
`venueCheck` must report (`rule file:line`). `packages/core/test/ml-paper-corpus.test.ts`
runs them, so a false positive on `neurips-clean` or a missed slip fails the test.

| Project | Profile | What it shows |
| --- | --- | --- |
| `neurips-clean` | `neurips-2026` | A clean anonymous submission: only notes about the missing PDF and disclosure. |
| `icml-slips` | `icml-2026` | Acknowledgments, a personal GitHub link, "our previous work", todonotes, red text, filler. |
| `cvpr-subfiles` | `cvpr-2027` | `subfiles`, biblatex, a personal Google Sites link, a watermark, a FIXME. |
| `arxiv-camera` | `arxiv` | Absolute path, EPS with pdfLaTeX, `minted`, a space in a file name, line numbers. |
| `neurips-indirect-meta` | `neurips-2026` | `pdfauthor` set through a macro and a figure named after an author. |
| `iclr-tikz-algo` | `iclr-2027` | Clean ICLR submission with tikz (red nodes are not leftovers), algorithm2e, natbib, an appendix and a commented-out `\iclrfinalcopy`. |
| `iclr-slips-natbib` | `iclr-2027` | Named authors, personal GitHub links, `pdfauthor`, an author-named figure and acknowledgments in a double-blind submission. |
| `neurips-tricky` | `neurips-2026` | Edge cases: a silenced `\todo` definition, a link to a public library, tikz red nodes, algorithm2e, `\citet` look-alikes. |

To add a project: write the sources, put `{"profile": "...", "problems": []}` in
`expected.json`, then run `CORPUS_CAPTURE=1 pnpm vitest run packages/core/test/ml-paper-corpus.test.ts`,
read the list it writes, and keep it only if every line is a true problem.
