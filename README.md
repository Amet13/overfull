<div align="center">

# overfull ▮

**Preflight for the paper you already have.**

Before you submit: overfull. After they read it: [proofback](https://github.com/Amet13/proofback).

[Website](https://amet13.github.io/overfull/) ·
[Guide](https://amet13.github.io/overfull/docs/) ·
[Browser check](https://amet13.github.io/overfull/check/) ·
[Rules](https://amet13.github.io/overfull/rules/)

</div>

Overfull checks a LaTeX paper or thesis before you send it anywhere. It answers
three questions in plain language, with the file and line:

- **Does every reference exist and match?** Each entry is looked up in
  CrossRef, doi.org, arXiv, DBLP, Semantic Scholar, the ACL Anthology, Europe
  PMC and OpenAlex. A DOI that points to another paper, a title no index knows,
  a retracted work: each is reported. Venues now desk-reject papers with
  invented references.
- **Does the PDF show what you meant?** `??` and `[?]`, a stale bibliography,
  text in the margin, missing fonts, untagged or inaccessible PDF.
- **Does it meet the venue's rules?** Page limit, paper size, anonymity,
  AI-use disclosure, the official style file left unmodified, arXiv's build
  rules. Profiles for NeurIPS, ICLR, ICML, CVPR, ECCV, AISTATS, AAAI, ACL, EMNLP,
  IEEE and ACM conferences and Springer LNCS, each with its source and the date it was checked.

No model decides anything: the checks are fixed rules over the log, the PDF and
the sources, plus lookups whose verdicts depend only on what the indexes answer.
They work the same whether you
write by hand or with a coding agent. Overfull never writes research content and
never calls a reference "fake": an entry is verified, differs from its record,
was not found, or could not be checked.

## In one minute

```bash
curl -fsSL https://amet13.github.io/overfull/install.sh | sh   # Linux, macOS
cd my-paper
overfull check
```

On Windows: `irm https://amet13.github.io/overfull/install.ps1 | iex`. The
installer verifies the download against the release's `SHA256SUMS` and needs no
administrator rights. It installs one native executable (a Rust binary; no Node.js, no
runtime). Or use a package manager:

```bash
brew tap amet13/overfull https://github.com/Amet13/overfull && brew install amet13/overfull/overfull
scoop bucket add overfull https://github.com/Amet13/overfull; scoop install overfull/overfull
nix run github:Amet13/overfull -- check
```

Other ways to install, including Docker and single-file
downloads: [Install](https://amet13.github.io/overfull/docs/install/).

`overfull check` finds the main file, reads the build log, the PDF and the
`.bib` files, and prints one line per problem. Build first with your usual
tools, or with `overfull build` (local TeX Live, or Docker if there is none).
`overfull init --here` saves what it found in `overfull.yml` and can add a CI
workflow, agent instructions and a pre-commit hook; it never touches your
`.tex` or `.bib` files. See
[Add Overfull to an existing project](https://amet13.github.io/overfull/docs/existing-project/).

## Where you work

**In your browser, on Overleaf.** Choose Menu, Download, Source and drop the zip on
the [browser check](https://amet13.github.io/overfull/check/). Nothing is installed
or uploaded. After the reviews, [proofback](https://amet13.github.io/proofback/app/)
maps their marks to your source. The whole loop is in
[From draft to camera-ready](https://amet13.github.io/overfull/docs/paper-workflow/).

**On every pull request.** The Action reads the log, PDF and `.bib` your
workflow already produces, annotates the changes and writes a summary. It can
also write SARIF for code scanning.

```yaml
- uses: amet13/overfull@v0
  with:
    checks: build,output,references,accessibility,venue
```

The check-only image `ghcr.io/amet13/overfull:0-check` has the CLI and veraPDF
without TeX Live; `ghcr.io/amet13/overfull:0-slim` also builds. See
[GitHub Action](https://amet13.github.io/overfull/docs/action/).

**With an agent.** Claude Code, Codex, Cursor, Copilot and Gemini CLI read the
`AGENTS.md` and skills that `overfull init --here --agents` adds. The agent adds
references only through `overfull cite`, runs `overfull check --json` after each
change, and a hook stops it from editing `.bib` files by hand (Claude Code,
Codex CLI and Gemini CLI). In Claude Code, the plugin installs the skills, the hook and the
MCP server in one step:

```text
/plugin marketplace add amet13/overfull
/plugin install overfull@overfull
```

Agents without a shell can use `overfull mcp`. See
[Working with an agent](https://amet13.github.io/overfull/docs/with-an-agent/).

**More on Overleaf.** For a check on every change, sync the project to GitHub and
use the Action. See
[Use with Overleaf](https://amet13.github.io/overfull/docs/migrate-from-overleaf/).

**Before a commit.** `overfull guard --staged` refuses a commit that adds a
bibliography entry that neither came from `overfull cite`, nor carries your own
note, nor verifies. It also works with the [pre-commit](https://pre-commit.com/)
framework (`id: overfull-guard`).

## How good is the reference check

<!-- bench:start (generated by node bench/refs/headline.mjs --write) -->
Measured on 2026-12-04 against the live indexes, with 124 real and 90 fabricated entries:

- **1.6% (2 of 124)** of real works were reported as not found
  (95% CI 0.4% to 5.7%).
- **90.0% (81 of 90)** of fabricated entries were reported
  (95% CI 82.1% to 94.6%).
- Of the real works with no DOI or other identifier (looked up by title only),
  **5.0% (2 of 40)** were reported as not found and
  **12.5% (5 of 40)** could not be checked.

Each class, the undecided entries, the time per entry and the method are in
[How accurate is the reference check](https://amet13.github.io/overfull/docs/accuracy/).
<!-- bench:end -->

The build-log rules are scored on every pull request against the 55 recorded logs of
`corpus/` (per-rule recall and precision on the same page); that shows no rule has
regressed, not how often one is right on a paper you have not tried.

## Commands

```text
overfull check [files]          run the checks
overfull init --here            add Overfull to this project
overfull init [template] [dir]  start from a template
overfull build [main.tex]       compile (local TeX or Docker)
overfull cite <doi | arXiv:id | ACL id | PMID | PMCID | "title">
                                add a verified reference
overfull guard --staged         block hand-written .bib entries (also --hook for agents)
overfull mcp                    Model Context Protocol server
overfull pages <range>          render pages to PNG
overfull diff [--base ref]      PDF with changes highlighted
overfull pack [--strip-comments] [--verify]  arXiv / camera-ready source archive
overfull fix [--apply]          mechanical fixes for build errors, as a diff first
overfull explain <rule>         what a rule means and how to fix it
overfull doctor                 check your setup
```

Every command takes `--help`, and all but `mcp` print JSON with `--json`. Every
flag, the exit codes and the JSON shapes:
[CLI reference](https://amet13.github.io/overfull/docs/cli/).

## Templates

For a new document, start from a template that already passes every check:

```bash
overfull init paper my-paper     # or thesis
```

| Template | For | Accessible by default |
| ---------- | ----- | ----------------------- |
| [`thesis`](templates/thesis) | bachelor's, master's, PhD theses (A4, 14pt, 1.5 spacing) | yes, tagged PDF/UA-2 |
| [`paper`](templates/paper) | research papers and preprints | yes, tagged PDF/UA-2 |

Both use LuaLaTeX, biblatex and TeX Live 2026 (the paper template also builds
with pdfLaTeX for arXiv) and are licensed MIT-0. For a venue's own style, start
from the venue's author kit and run `overfull init --here` in it.

## Contributing

The repository is a pnpm monorepo: `packages/core` (browser-safe checks),
`packages/cli` (the command, the MCP server and the Action's API), `venues/`
(venue profiles as data), `templates/`, `skills/`, `corpus/` (failing LaTeX
documents that prove each log rule on TeX Live 2026), `bench/` and `evals/`,
`docker/` and `site/`. See [CONTRIBUTING.md](CONTRIBUTING.md) and
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Adding a venue is the most useful
contribution: [Adding a venue](CONTRIBUTING.md#adding-a-venue).

*The name comes from LaTeX's `Overfull \hbox` warning.*

## Related

[proofback](https://github.com/Amet13/proofback) starts where overfull stops: a
reviewer returns your PDF with comments, and proofback maps each comment to the
LaTeX source, tracks what you did about it and writes the response letter. Use
overfull before you submit and again before you resubmit; use proofback in
between, while you answer the reviews.

## The paper pipeline

overfull is one of three tools that cover a paper from experiment to camera-ready:
[paperlock](https://github.com/Amet13/paperlock) checks that the numbers in the paper match
your results, overfull checks the build and the venue's rules before you submit,
[proofback](https://github.com/Amet13/proofback) handles the reviews. overfull also packs the final
source for the venue and arXiv (`overfull pack`; the `shipout` packer in the
[paper-pipeline](https://github.com/Amet13/paper-pipeline) hub is folding into it).
Each works alone and they share one contract (exit codes, `file:line  rule-id  message`, `--json`).
See [the pipeline](https://github.com/Amet13/paper-pipeline/blob/main/docs/pipeline.md).

## License

Code: [MIT](LICENSE). Templates, skills and agent instructions: MIT-0.
