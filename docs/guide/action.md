---
title: GitHub Action
description: Run Overfull checks in GitHub Actions with amet13/overfull@v0, its inputs and outputs, and how it differs from the template workflow that builds in Docker.
order: 4
section: Start
---

There are three ways to run Overfull in GitHub Actions. Pick the lightest one
that does what you need.

- **No image: the Action alone.** Fastest to start. It checks the log, PDF
  and bibliography your workflow built. veraPDF is not installed on the
  runner, so the accessibility check reports `verapdf-not-run` unless you
  install it.
- **The `-check` image** (`ghcr.io/amet13/overfull:0-check`). The CLI, veraPDF
  and poppler without TeX Live. Use it as a job container, or with
  `docker run`, when you build the PDF elsewhere but want the full
  accessibility check. It cannot build a document.
- **The slim image** (`ghcr.io/amet13/overfull:0-slim`). Adds TeX Live's basic
  scheme and the packages most papers need, so it also builds the PDF;
  `overfull build` installs any other package on demand. This is what the template
  workflow and `overfull init --here` use. v4 has no full TeX Live image.

```yaml
    steps:
      - uses: actions/checkout@v7
      # ... build paper.pdf elsewhere ...
      - run: docker run --rm -v "$PWD:/work" -w /work ghcr.io/amet13/overfull:0-check overfull check
```

The rest of this page covers the Action and the template workflow.

- **The Action** (`amet13/overfull@v0`) checks files your workflow already
  produced: the log, the PDF, the bibliography. Use it to add Overfull to an
  existing LaTeX workflow.
- **The template workflow** (`.github/workflows/preflight.yml` in each template)
  builds the PDF in the Overfull Docker image, runs every check including
  veraPDF, and builds a highlighted-changes PDF for pull requests.

## The Action

```yaml
name: paper
on: [push, pull_request]

permissions:
  contents: read

jobs:
  check:
    runs-on: ubuntu-26.04
    steps:
      - uses: actions/checkout@v7
      # ... your existing step that builds paper.pdf and paper.log ...
      - uses: amet13/overfull@v0
        id: overfull
        with:
          pdf: paper.pdf
          log: paper.log
          bib: references.bib
          aux: paper.aux
          profile: paper
          mailto: you@example.org
          fail-on: error
      - run: echo "Overfull status ${{ steps.overfull.outputs.status }}"
        if: always()
```

The file names must match your build's jobname: `paper` in the paper
template, `thesis` in the thesis template, set in `.latexmkrc` (`$jobname`) or
in `overfull.yml` (`jobname:`). Without a jobname, latexmk names the files after
the main file (`main.pdf`). You can leave `pdf`, `log` and `aux` out: the Action
then uses `<jobname>.pdf` and so on from `overfull.yml`. A file you name
explicitly must exist: if it does not, the step fails with a message naming
the missing file, so a wrong name cannot silently skip a check.

**Pinning.** `@v0` follows every 0.x release. For fully reproducible CI, pin
a release commit by its full 40-character SHA instead,
`uses: amet13/overfull@<full commit SHA> # v4.0.0`; GitHub rejects short SHAs
in `uses:`, and Dependabot keeps SHA pins up to date.

The Action is a composite action: it downloads the `overfull` executable that
matches its own version (checked against the release's `SHA256SUMS`) and runs
`overfull check` and, with `pack`, `overfull pack`. It needs a Linux or macOS
runner and `curl`; on Windows, install overfull with `install.ps1` and run it
in a step. The Action writes problems as annotations (at most 50), adds a Markdown report
to the job summary, and fails the step according to `fail-on`. It does not build
the document or run latexdiff. It runs veraPDF only if `verapdf` is installed on
the runner; otherwise the accessibility check reports `verapdf-not-run` as
`info`. For full PDF/UA validation, use the template workflow (which builds and
checks in the Docker image) or install veraPDF on the runner before this step. An invalid input or `overfull.yml` fails the step with exit code 2.

Text from your documents (log excerpts, titles, file names, error messages)
could contain GitHub workflow commands. Overfull neutralizes it: its output is
escaped and printed inside a `stop-commands` guard, so only the annotations it
writes on purpose take effect.

### Inputs

| Input | Default | Meaning |
| --- | --- | --- |
| `working-directory` | `.` | Project directory, where `overfull.yml`, the log and the PDF are. |
| `checks` | from `overfull.yml`, else all | Comma-separated checks to run: `build,output,references,accessibility,venue`. |
| `profile` | from `overfull.yml` | Venue profile: `generic`, `thesis`, `paper`, `arxiv` or `double-blind`. |
| `pdf` | `<jobname>.pdf` | Built PDF, relative to `working-directory`. Must exist if given. |
| `log` | `<jobname>.log` | TeX log, relative to `working-directory`. Must exist if given. |
| `bib` | from `overfull.yml` or `main.tex` | Comma-separated `.bib` files. |
| `aux` | `<jobname>.aux` | `.aux` file (cited keys, end label page). Must exist if given. |
| `fail-on` | `error` | `error`, `warning` or `never`. |
| `offline` | `false` | `true` to skip reference lookups. |
| `mailto` | `references.mailto`, else `$OVERFULL_MAILTO` | Contact address for CrossRef's polite pool. |
| `annotations` | `true` | Write problems as file annotations. |
| `summary` | `true` | Write a Markdown report to the job summary: the first 20 problems of each rule, and at most 900 KB, since GitHub shows no summary over 1 MiB. Every problem is in the JSON report (the `report` output). |
| `sarif` | empty (off) | Path to write a SARIF 2.1.0 file, relative to the workspace. It must stay inside the workspace and must not be a symlink (the step fails otherwise). See [Code scanning](#code-scanning-sarif). |
| `pack` | empty (off) | Path to write the arXiv or camera-ready source archive, relative to `working-directory` and inside the project: the files the build read (its `.fls` file) plus the `.bbl`, as `overfull pack` makes it. Upload it with `actions/upload-artifact`. The step fails if the archive cannot be made (no `.fls` file: build with `latexmk` first). |
| `pack-strip-comments` | `false` | Remove LaTeX comments from the archived `.tex` files. |

Inputs you leave out come from `overfull.yml` in `working-directory`, where
present. Checks whose default inputs are missing are reported as `skipped`;
an input you give explicitly that points to a missing file fails the step.

### Outputs

| Output | Meaning |
| --- | --- |
| `status` | `pass`, `warn`, `fail`, `skipped` when nothing could be checked (no log, PDF or `.bib` found), or `incomplete` when the log and PDF were missing but other checks ran (build the document in an earlier step, or set `checks: references,venue`). `skipped` and `incomplete` fail the step unless `fail-on: never`. |
| `report` | Path to the JSON report file, written to `$RUNNER_TEMP`. The content has the same schema as `overfull check --json`. |
| `sarif` | Path to the SARIF file. Set only when the `sarif` input is set. |
| `pack` | Path to the source archive. Set only when the `pack` input is set and the archive was written. |

### Code scanning (SARIF)

Set `sarif` to a path and the Action writes a SARIF 2.1.0 file there. Upload it
with `github/codeql-action/upload-sarif` and the problems appear under the
repository's Security tab and as annotations on pull requests:

```yaml
permissions:
  contents: read
  security-events: write

jobs:
  check:
    runs-on: ubuntu-26.04
    steps:
      - uses: actions/checkout@v7
      # ... build the document, then:
      - uses: amet13/overfull@v0
        with:
          sarif: overfull.sarif
      - uses: github/codeql-action/upload-sarif@33d7b85da1a04171e211befe2c739303b9a4c066 # v4.39.3
        if: always()
        with:
          sarif_file: overfull.sarif
```

Use `if: always()` so the upload also runs when Overfull fails the step.
Code scanning shows a result only if it has a file and a line
([SARIF requirements](https://docs.github.com/en/code-security/code-scanning/integrating-with-code-scanning/sarif-support-for-code-scanning)).
Problems that name no source file (PDF, venue and most reference findings) point at the
main file, line 1. Each rule links to its page on this site. On the command
line, `overfull check --sarif > overfull.sarif` writes the same file.

## The template workflow

Projects made with `overfull init` include a workflow that runs its job in
`ghcr.io/amet13/overfull` (TeX Live 2026, pinned) and:

1. builds the PDF with `latexmk` (the paper template also builds with pdfLaTeX,
   `latexmk -pdf -jobname=paper-arxiv`, because arXiv does not run LuaLaTeX);
2. runs `overfull check` three times: once to write the Markdown report to the
   job summary, once to print annotations, and once to set the job status.
   veraPDF is part of the image, so the accessibility check runs it;
3. on pull requests, runs `overfull diff` against the base branch;
4. uploads the PDFs (including the highlighted-changes PDF) and logs as one
   artifact named `pdf`.

Use it as is, or copy its steps into your own workflow. Because the build runs
in the same image as `make build`, a PDF that builds locally builds in CI.

## Reference lookups in CI

The references check queries the public indexes from the runner (see
[What leaves your machine](./references.md#what-leaves-your-machine)).
Shared runners are rate-limited: without a contact e-mail CrossRef answers from
its public pool, which is slower and refuses some requests (HTTP 429), and the
report adds an info note, `refs-no-contact`. Set a repository variable
`OVERFULL_MAILTO` to your e-mail (Settings → Secrets and variables → Actions →
Variables) and, for OpenAlex title search, a secret `OPENALEX_API_KEY`, then pass
them to the step:

```yaml
      - uses: amet13/overfull@v0
        with:
          mailto: ${{ vars.OVERFULL_MAILTO }}
        env:
          OPENALEX_API_KEY: ${{ secrets.OPENALEX_API_KEY }}
```

The templates' workflow and the one `init --here --ci` writes already pass both
to `overfull check`; a variable or secret that is not set is ignored.

For forks or restricted networks, set `offline: true` and run reference checks
locally.

### Cache the lookups

Lookups are cached in `~/.cache/overfull` on the runner. Keep that folder
between runs with `actions/cache` and a run asks the indexes only about new or
changed entries. Restore it on every run, and save it only from pushes to the
default branch, so a pull request cannot change what later runs reuse:

```yaml
      - uses: actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: ~/.cache/overfull
          key: overfull-refs-${{ github.run_id }}
          restore-keys: overfull-refs-
      - uses: amet13/overfull@v0
      - if: ${{ !cancelled() && github.event_name == 'push' && github.ref_name == github.event.repository.default_branch }}
        uses: actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: ~/.cache/overfull
          key: overfull-refs-${{ github.run_id }}-${{ github.run_attempt }}
```

The templates' workflow and the one `init --here --ci` writes already do this.
A found record is reused for 30 days and a "not found" answer for 1 day. To
look everything up again, run `overfull check --refresh` (the Action has no
refresh input: change the `overfull-refs-` prefix in the keys instead).
