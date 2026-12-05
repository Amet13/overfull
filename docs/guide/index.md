---
title: Guide
description: A preflight kit for LaTeX papers and theses. It checks the build, the PDF, the references, accessibility and venue rules, for authors working by hand or with an AI agent.
order: 1
section: Start
---

Overfull is a preflight kit for LaTeX papers and theses. Before you submit, it
answers questions that are tedious to check by hand and easy to get wrong:

- Does the document build without errors, and does the PDF contain `??` or `[?]`?
- Does every reference in `references.bib` exist, and does it match the
  indexed record?
- Is the PDF tagged and accessible, with alt text, a language and a title?
- Does it meet the venue's rules: page limit, anonymity, AI-use disclosure,
  arXiv packaging?

It comes as a command-line tool (`overfull`), a Docker image with TeX Live,
templates for a thesis and a paper, a GitHub Action, and a
[browser check](https://amet13.github.io/overfull/check/) for a project zip,
log, `.bib` or PDF you already have (most of the checks, the venue profiles
included; nothing is uploaded).

## Two ways in

**By hand.** You write LaTeX the way you always have. `make build` produces the
PDF and `make check` tells you, in plain language, what is wrong and where. You
need only Docker. See [Working by hand](./by-hand.md).

**With an agent.** You work with an AI coding agent such as Claude Code, Codex,
Cursor, GitHub Copilot or Gemini CLI. The templates include `AGENTS.md` and a set
of skills that tell the agent how to build, add references and verify its work.
The agent runs `overfull check --json` after every change and stops when there
are no errors. See [Working with an agent](./with-an-agent.md).

Both paths run the same checks and get the same results.

## What Overfull does not do

Overfull never writes research content. It does not draft paragraphs, generate
references or summarise papers. It adds information neither you nor a model has
on its own: whether a DOI resolves, what is actually in the PDF, what the venue
requires. You remain responsible for every sentence and every reference.

## Start where you write

Each path ends with a report on the paper you already have; your `.tex` and
`.bib` files are not changed.

**On Overleaf.** Download the source (Menu, Download, Source) and drop the zip on
the [browser check](https://amet13.github.io/overfull/check/). A `.bib` alone
works too. Nothing is installed and nothing is uploaded. See
[Use with Overleaf](./migrate-from-overleaf.md).

**With a coding agent.** In Claude Code, install the plugin:

```sh
claude plugin marketplace add amet13/overfull
claude plugin install overfull@overfull
```

For Codex, Cursor, GitHub Copilot or Gemini CLI, run `overfull init --here --agents`
in the project: it adds `AGENTS.md`, the skills and the guard hooks, so the agent
adds references only through `overfull cite` and a hand-written `.bib` entry is
caught. Agents without a shell use `overfull mcp`. See
[Working with an agent](./with-an-agent.md).

**Building locally.** Install the `overfull` command, build with your usual tools,
then check:

```sh
curl -fsSL https://amet13.github.io/overfull/install.sh | sh   # Linux, macOS
cd my-paper
latexmk
overfull check
```

On Windows: `irm https://amet13.github.io/overfull/install.ps1 | iex`. Without a
local TeX installation, `overfull build` builds in Docker. Other ways to install:
[Install](./install.md). `overfull check` prints a report like this (the first
line shows the status, then one line per check, then the problems):

```text
overfull paper.pdf  WARN
  ✓ build          Build succeeded (paper.pdf, 8 pages)
  ! output         1 × overfull-box
  ✓ references     12 of 12 references verified
  ✓ accessibility  Tagged, PDF/UA valid (veraPDF)
  ✓ venue          profile paper, main text 7 pages, limit 8 (8 in total)

  ! sections/method.tex:31  Text sticks 14.2pt into the margin (lines 31–33)  overfull-box
```

See [Configuration](./config.md) to point it at your files. In CI, add
`uses: amet13/overfull@v4` or let `overfull init --here --ci` write a workflow
([GitHub Action](./action.md)).

**Starting a new document.** `overfull init paper my-paper` (or `thesis`) copies a
template that builds a tagged, accessible PDF, with agent instructions, a Makefile
and a CI workflow. `make build` compiles it in Docker (the first build downloads
the image, about 3 GB compressed) and `make check` checks it.

## Next steps

- [Install](./install.md): Docker, a clone, the release download, Dev Container, Overleaf.
- [Checks](./checks.md): what each check does and what it cannot detect.
- [References](./references.md): how verification works.
- [Accessibility](./accessibility.md): tagged PDFs and why they now matter.
