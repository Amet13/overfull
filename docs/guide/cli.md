---
title: CLI reference
description: Every overfull command and flag, exit codes, the --json output of each command, and the JSON report schema with an example.
order: 40
section: Reference
---

```text
overfull init [thesis|paper] [dir] [--force] [--no-git] [--yes] [--json]
overfull init --here [--main file] [--agents] [--ci] [--make] [--hooks] [--vscode] [--all]
                     [--force] [--dry-run] [--yes] [--json]
overfull build [main.tex] [--engine auto|local|docker] [--image name] [--verbose] [--force]
               [--json] [--config file]
overfull check [file... | folder] [--main file] [--checks a,b] [--profile name] [--offline] [--refresh]
               [--project-cache] [--watch] [--fail-on error|warning|never]
               [--json | --markdown | --annotations | --sarif | --html | --gcc] [--with-fixes]
               [--max-problems N] [--rule id]
               [--verbose] [--write format=file ...]
               [--pdf file] [--log file] [--aux file] [--synctex file] [--bib a.bib,b.bib]
               [--mailto address] [--supplement path] [--supplement-max-mb N] [--supplement-author a,b] [--no-verapdf] [--engine auto|local|docker] [--image name]
               [--config file]
overfull cite <doi | arXiv:id | ACL id | PMID | PMCID | "title"> [--bib file] [--key k]
              [--author name] [--year yyyy] [--dry-run] [--json] [--mailto addr] [--config file]
overfull pages <range> [--main file] [--pdf file] [--out dir] [--dpi n] [--json] [--config file]
overfull diff [--base ref] [--main file] [--out file] [--engine auto|local|docker] [--json]
              [--config file]
overfull pack [--out file] [--strip-comments] [--list] [--verify] [--main file] [--json] [--config file]
overfull fix [--apply] [--force] [--rule id] [--main file] [--log file] [--json | --html]
             [--config file]
overfull explain <rule> [--json]
overfull explain --list [--json]
overfull doctor [--json] [--config file]
overfull guard --staged [--offline] [--json]
overfull guard --hook [claude|gemini|codex]
overfull guard --after [claude|gemini|codex]
overfull mcp [--cwd dir] [--allow-build]
```

`overfull --version` prints the version (for example `3.1.0`). `overfull <command> --help` (or
`-h`) prints the options of one command.

Every command except `mcp` (and `guard --hook` and `guard --after`, which answer in
their harness's own format) takes `--json` and then prints JSON on stdout. See
[JSON output](#json-output) for the shape of each one.

Commands read `overfull.yml` (or `overfull.yaml`) for the main file, job name,
bibliography, profile and checks. Flags override it for one run. See
[Configuration](./config.md). Run from a subfolder (`sections/`), `check`,
`build`, `pages`, `diff`, `pack`, `cite`, `doctor` and `mcp` use the nearest
`overfull.yml` in a folder above, up to the root of the Git repository, and say
so on stderr (`Using ../overfull.yml.`). That folder is then the project folder;
file arguments are still read relative to the folder you are in.

`overfull check paper/` is `overfull check` run in `paper/`: paths in other
options, such as `--write`, are read from that folder.

## init

```sh
overfull init paper my-paper
```

`overfull init [thesis|paper] [dir]` copies a template into `dir`. The template
defaults to `thesis` and `dir` to `./<template>`. `overfull init my-thesis`
creates the thesis template in `my-thesis`; a name within two letters of a
template name (`papr`) is taken as a typo and refused with "Did you mean
`paper`?". More than two arguments is a usage error. Each template includes
`overfull.yml`, a Makefile, a GitHub workflow, `AGENTS.md` and skills.

| Flag | Effect |
| --- | --- |
| `--force` | Copy into a directory that is not empty. Existing files are overwritten. |
| `--no-git` | Do not run `git init`. By default a new project outside a Git repository gets `git init -b main` and, when `user.name` and `user.email` are set, an initial commit. |
| `--yes`, `-y` | Ask nothing; take the default answers. |
| `--json` | Print `{template, dir, git}`. |

To add Overfull to a project you already have, run `overfull init --here` in
its folder (alias `overfull adopt`). It detects the main file, engine,
bibliography and venue style file, writes `overfull.yml`, and never touches a
`.tex` or `.bib` file. Options: `--main <file>`, `--agents`, `--ci`, `--make`,
`--hooks`, `--vscode`, `--all`, `--force`, `--dry-run`, `--yes`; `--json` prints `{detected, written, skipped}`.
See [Add Overfull to an existing project](./existing-project.md).

`--vscode` writes `.vscode/tasks.json` with one task, `overfull check`, that runs
`overfull check --gcc` and puts each problem in VS Code's Problems panel, on its
file and line. No extension is needed. Run it with **Terminal → Run Task… →
overfull check**. It is opt-in and not part of `--all`. An existing `tasks.json`
is never changed, even with `--force`; add the task to it by hand:

```json
{
  "label": "overfull check",
  "type": "shell",
  "command": "overfull",
  "args": ["check", "--gcc"],
  "options": { "cwd": "${workspaceFolder}" },
  "group": "test",
  "problemMatcher": {
    "owner": "overfull",
    "source": "overfull",
    "fileLocation": ["relative", "${workspaceFolder}"],
    "pattern": {
      "regexp": "^(.+?):(\\d+):(\\d+): (error|warning|note): (.*) \\[([a-z0-9-]+)\\]$",
      "file": 1, "line": 2, "column": 3, "severity": 4, "message": 5, "code": 6
    }
  }
}
```

The task expects the folder open in VS Code to be the project folder (the one
with `overfull.yml`).

`init` asks questions (which extras to add, whether to set `references.mailto`)
only when both stdin and stdout are terminals, and not with `--yes` or `--json`.
Every answer defaults to no, and the end of input (Ctrl-D, a closed stdin) counts
as no. Otherwise nothing is asked: only `overfull.yml` (and a `.latexmkrc` when
needed) is written, and the output lists what was written and what was not.

## build

```sh
overfull build
overfull build main.tex --engine docker
```

Compiles the document with `latexmk`, then checks the build log and the PDF
(the `build` and `output` checks) and prints the report. `main.tex` defaults to
`main` in `overfull.yml`, else the detected main file. When there is none, or
several `.tex` files could be the main file, `build` exits with 2 and says why.

`--engine auto` (the default) uses a local `latexmk` if one is found and the
Docker image otherwise. `local` and `docker` force one. Without a `.latexmkrc`,
Overfull runs `latexmk -lualatex`. If the project has a `.latexmkrc` (all
templates do), `latexmk` follows it.

| Flag | Effect |
| --- | --- |
| `--engine e` | `auto` (default), `local` or `docker`. |
| `--image name` | Docker image. Overrides `$OVERFULL_IMAGE` and `build.image`. |
| `--verbose`, `-v` | Show `latexmk` output and the fix for each problem. |
| `--force` | Rebuild even when nothing changed since the last build. |
| `--json` | Print the report as JSON, the same shape as `overfull check --json` (schema below). |
| `--config file` | Config file (default `overfull.yml`). |

When no source changed since the last good build (the main file, the `.bib`
files, the other inputs `latexmk` recorded, and `.latexmkrc`), and the log shows
nothing left to rerun, `build` does not start `latexmk`. It prints
`<main> is up to date` on stderr and reports on the existing log and PDF. Use
`--force` to run `latexmk` anyway (it passes `-g`).

Output goes to `build.outDir` from `overfull.yml` (passed as `-outdir` and
`-auxdir`), else the `$out_dir` of a `.latexmkrc`, else the project folder.
Only build projects you trust: a `.latexmkrc` is Perl code that `latexmk` runs.

Without `--image`, the image is `$OVERFULL_IMAGE` if set, else `build.image`
from `overfull.yml`, else `texlive/texlive:latest`. Exit codes: 0 built,
1 build failed, 2 usage error, 70 internal error. With `--json`, a build that fails before LaTeX
writes a log prints `{"error": {"code": "build-failed", "message", "exitCode"}}`.

## check

```sh
overfull check
overfull check --json
overfull check --checks build,output --fail-on warning
overfull check --profile arxiv
overfull check paper.tex
overfull check refs.bib
```

Runs the checks on the output of the last build. It reads `<jobname>.log`,
`<jobname>.pdf` and `<jobname>.aux` and the `.bib` files, and does not build
anything.

Without `overfull.yml` and without `main:`, the main file is `main.tex` if it
exists, unless it is no document (no `\documentclass`, no `\begin{document}`) and
another document `\input`s it. Otherwise it is the one `.tex` file in the project folder (not in
subfolders) with an uncommented `\documentclass`; the jobname is its name without
`.tex`. If several files qualify, the one with a matching `.log` or `.pdf` is
used; if that does not decide it, `check` exits with 2 and lists the candidates.
Pick one with `--main file.tex` or set `main:` in `overfull.yml`. Without
`overfull.yml` and `--profile`, the profile is the one `init --here` would choose:
the venue whose style or class file the project uses (`\usepackage{neurips_2026}`
checks the paper as `neurips-2026`), `thesis` for a report-like class with
chapters, else `generic`. When there is no `overfull.yml`, `check` prints one line
on stderr (not with `--json`, `--markdown` or `--annotations`) saying which main
file and profile it assumed and why, and the JSON report gains an `assumed`
object.

Files can be given as arguments. A `.tex` file is the main file (like `--main`);
`.bib`, `.log`, `.pdf` and `.aux` files work like `--bib`, `--log`, `--pdf` and
`--aux`. When only `.bib` files are given, only the references check runs, on
those files. Any other extension is a usage error (exit 2).

| Flag | Effect |
| --- | --- |
| `--main file` | Main `.tex` file. Overrides `main:` in `overfull.yml` and detection. `pages` and `diff` take it too. |
| `--checks a,b` | Run only these checks: `build`, `output`, `references`, `accessibility`, `venue`, `paperlock`. |
| `--profile name` | Use this venue profile instead of the one in `overfull.yml`: `generic`, `thesis`, `paper`, `arxiv`, `double-blind`, or a venue id such as `neurips-2026` (see [Venues](./venues.md); an unknown name lists them all). |
| `--offline` | Do not look references up online. The references check is skipped. Missing keys and `.bib` syntax errors are still reported. |
| `--refresh` | Ignore cached reference answers and look every reference up again. The new answers are still written to the cache. |
| `--project-cache` | Keep the reference cache in `.overfull/cache/refs.json` instead of your user cache folder (same as `OVERFULL_REFS_CACHE=project`). Never used in CI. `references.cache` in `overfull.yml` cannot turn it on. See [Cache](./config.md#cache). |
| `--watch` | Keep running and check again whenever the log, PDF, `.aux` or a `.bib` file changes. References are looked up again only when a `.bib` file changed; otherwise each entry keeps its last answer, so a verified entry stays verified. Stop with Ctrl-C. Human output only. |
| `--fail-on level` | `error` (default), `warning` or `never`. |
| `--json` | Print the report as JSON (schema below). |
| `--markdown` | Print a Markdown summary, for PR comments and job summaries: the first 20 problems of each rule, and at most 900 KB (GitHub shows no job summary over 1 MiB). When items are left out it says how many, and names the HTML, JSON or SARIF file the same run writes with `--write`. |
| `--annotations` | Print GitHub workflow annotations. |
| `--sarif` | Print a SARIF 2.1.0 log, for GitHub code scanning (see [the Action](./action.md#code-scanning-sarif)). Problems without a source file point at the main file, line 1. |
| `--html` | Print the report as one self-contained HTML page (light and dark, printable, no scripts): to keep, attach to a CI run or send to a co-author. |
| `--gcc` | Print one line per problem in the format compilers use, `file:line:col: error\|warning\|note: message [rule]`, errors first. Editors read it without an extension: a VS Code task (`init --here --vscode`), Vim's quickfix (`:set makeprg=overfull\ check\ --gcc`), Emacs `M-x compile`. The column is always 1, and the line is 1 for a problem in a whole file. A problem in no file (a PDF page, the bibliography as a whole) starts with `overfull:` instead, which editors show in the output but do not attach to a file. |
| `--with-fixes` | With `--html` (or `--write html=file`): add a "Proposed fixes" section with the diffs that [`overfull fix`](#fix) would make. Nothing is written. |
| `--write format=file` | Also write the report to a file, in `json`, `markdown`, `annotations`, `sarif`, `html` or `gcc`. Repeat it for several formats from one run: `--write json=report.json --write html=report.html`. A relative path (or an absolute one inside the project) must stay inside the project and must not be a symlink; an absolute path outside the project, such as `$GITHUB_STEP_SUMMARY`, is fine. |
| `--max-problems N` | Show at most `N` problems of each rule, the first ones, in every output format. Each check's `omitted` (JSON) or a closing line (terminal, Markdown) says how many more there are. The status, the counts and the exit code still include them. For agents: `--json --max-problems 20`. |
| `--rule id` | Show only the problems of this rule; repeat it, or separate ids with commas, for several. The others are counted in `omitted` (JSON) or a closing line, and the status, the counts and the exit code still include them. An unknown id is a usage error (exit 2). In the terminal, without `--rule`, `--max-problems` or `--verbose`, a rule with more than 20 problems in a check shows its first 10 and a line such as `… 1594 more undefined-reference in output (--rule undefined-reference)`. |
| `--verbose`, `-v` | Show why each problem happened and how to fix it. |
| `--pdf file` | PDF to check (default `<jobname>.pdf`). |
| `--log file` | Build log (default `<jobname>.log`). |
| `--aux file` | `.aux` file (default `<jobname>.aux`). |
| `--synctex file` | SyncTeX file (default `<jobname>.synctex.gz` next to the PDF). With it and proofback installed, findings from the PDF also get the source file and line. |
| `--bib a.bib,b.bib` | Bibliography files (default: `bib` in `overfull.yml`, else the files named in `main.tex`). |
| `--mailto address` | Contact address for CrossRef's polite pool. |
| `--supplement path` | Also check a supplementary folder or zip: forbidden entries, README, author names, emails and home paths. See [Venues](venues.md). |
| `--supplement-max-mb N` | Size limit of the supplement in MB, from the venue call. |
| `--supplement-author a,b` | Author names to look for in the supplement (git user names are added). |
| `--no-verapdf` | Do not run veraPDF, even if it is installed. |
| `--engine e` | Where veraPDF and `pdffonts` run when they are not installed: `auto` (the image, when Docker already has it), `docker` or `local`. |
| `--image name` | Docker image for veraPDF and `pdffonts`. Default: `$OVERFULL_IMAGE`, else `texlive/texlive:latest`. |
| `--config file` | Config file (default `overfull.yml`). |

Use only one of `--json`, `--markdown`, `--annotations`, `--sarif`, `--html` and `--gcc` for what is printed; combining them is a usage error (exit 2). `--write` adds files on top of any of them, so one run can print annotations and write the job summary: `overfull check --annotations --write markdown="$GITHUB_STEP_SUMMARY"`. The exit code is the same for every format.

On an interactive terminal, the references check shows one updating line (`references 12/31`) on stderr. It is not shown in CI, when stderr is redirected, or with `--json`, `--markdown`, `--annotations`, `--sarif`, `--html` or `--gcc`.

If `verapdf` is on
the `PATH`, the accessibility check runs it (PDF/UA-2, falling back to PDF/UA-1
for PDFs older than 2.0). Without it, the check reports `verapdf-not-run` as
`info`.

`check` never uses `build.image` from `overfull.yml`. A project that is only
checked must not choose which container image runs on your machine, so the
image comes from `--image`, `$OVERFULL_IMAGE` or the default. (`build`, `diff`
and `pages` do use `build.image`; only build projects you trust.)

## cite

```sh
overfull cite 10.1145/3442188.3445922
overfull cite arXiv:1706.03762 --key vaswani2017
overfull cite 2020.acl-main.1
overfull cite PMID:19872477
overfull cite "Attention Is All You Need" --dry-run
```

Looks up a DOI (doi.org), an arXiv id (arXiv), an ACL Anthology id
(`2020.acl-main.1`), a PubMed id (`PMID:19872477`) or PubMed Central id
(`PMC2323736`, through Europe PMC), or a title (CrossRef, DBLP, arXiv, then
OpenAlex, Semantic Scholar and Europe PMC), and appends a BibTeX entry built from
the indexed record to the bibliography. Prints the citation key as its last
line. What each service receives:
[What leaves your machine](./references.md#what-leaves-your-machine).

`cite` writes the published version of a preprint, so you cite the version of
record, and keeps the arXiv id in `eprint`. When the arXiv record names the DOI of
the published version (a journal or proceedings article with the same title),
that DOI's entry is written. Most conference papers' arXiv records name none
(NeurIPS, ICLR, ICML): `cite` then searches CrossRef, DBLP and the other indexes
(not arXiv) by title and first author for a journal or proceedings paper with the
same title and an author in common. A title query gives the same entry as the
arXiv id. When no index has a published version, the preprint is written
(`@misc`). DBLP's short venue names are written in full: `NIPS` becomes
`Advances in Neural Information Processing Systems`.

| Flag | Effect |
| --- | --- |
| `--bib file` | Write to this file (default: the first file in `bib`, else `references.bib`). |
| `--key k` | Use this citation key. |
| `--author name` | Narrow a title query to works with this author surname. |
| `--year yyyy` | Narrow a title query to works from this year (±1). |
| `--dry-run` | Print the entry, write nothing. |
| `--json` | Print `{key, entry, source, confidence, added, bib}`. Ambiguous and not-found results have their own shapes (see below). |
| `--mailto addr` | Contact address for CrossRef's polite pool. |
| `--config file` | Config file (default `overfull.yml`). |

The file given with `--bib` (or the first `bib` file) must be inside the project,
also after resolving symlinks.

Every entry `cite` writes ends with a provenance marker:

```bibtex
  x-overfull = {cite doi.org 2026-11-09 514dc6c201be}
```

The last part is a hash over the entry's type, key, title, authors, year, DOI and
eprint. It makes later edits evident. It is not authentication: anyone can
recompute it. With `references.requireCite`, an entry without an intact marker
is reported as `reference-unproven`. See [References](./references.md#provenance).

If no confident match is found, nothing is written and the command exits with 1.
If the work is already in the bibliography (same DOI, same arXiv id, or same key
and title), nothing is written, the existing key is printed and the command exits
with 0. `cite` never edits or replaces an existing entry. If `--key` names a key
that a different entry already uses, the command exits with 2.

Short or shared titles are ambiguous: for example, several works are titled
"Literate Programming". Then cite lists the candidates with their DOIs, writes
nothing and exits with 1. Cite the right one by DOI, or rerun with `--author`
or `--year`:

```sh
overfull cite "Literate programming" --author Knuth
```

## pages

```sh
overfull pages 3
overfull pages 2-4 --dpi 150 --out .overfull/pages
```

Renders PDF pages to PNG images and prints their paths. The range is a page
(`3`), a range (`2-5`), a list (`1,4,7`) or an open range (`8-`, to the last
page). Useful for agents that can read images, and for quick looks. It uses
`pdftoppm` if installed, otherwise the Docker image.

| Flag | Effect |
| --- | --- |
| `--pdf file` | Render this PDF (default `<jobname>.pdf` in `build.outDir`). Must be inside the project, like `check --pdf`. |
| `--main file` | Main `.tex` file, to find `<jobname>.pdf` (default `main` in `overfull.yml`, else detected). |
| `--out dir` | Write images here (default `.overfull/pages`; files are named `page-<n>.png`). Must be inside the project, also after resolving symlinks. |
| `--dpi n` | Resolution, at most 600 (default 110). A larger value is a usage error. |
| `--json` | Print `{pages: [{page, file}]}`. |
| `--config file` | Config file (default `overfull.yml`). |

Each image is checked after rendering: a missing PNG, or one far from the page
size at that resolution, is a `render-failed` error (exit 1).

## diff

```sh
overfull diff --base main
overfull diff --base submitted-v1 --main main.tex
```

Builds a PDF with changes since a Git ref highlighted, using `latexdiff`. Use it
to review an agent's pull request or to send a marked-up revision to reviewers.
Prints the path of the PDF. The project must be in a Git repository.

| Flag | Effect |
| --- | --- |
| `--base ref` | Revision to compare with. Default: the merge base with `origin/main`, else `HEAD~1`. In a new repository with one commit, the uncommitted changes are compared with `HEAD`; with nothing changed, `diff` exits with 2 and suggests `--base HEAD`. |
| `--main file` | Main `.tex` file (default `main` in `overfull.yml`). |
| `--out file` | Output PDF (default `overfull-diff.pdf`). Must be inside the project, also after resolving symlinks. |
| `--engine e` | `auto` (default), `local` or `docker`. Any other value is a usage error. |
| `--json` | Print `{pdf, base, sha, complete}`. `complete` is `false` when the diff document had LaTeX errors and the PDF may be incomplete. |
| `--config file` | Config file (default `overfull.yml`). |

When the diff document had LaTeX errors, the PDF is still written, but `diff`
exits with 1, with or without `--json`.

## pack

```sh
overfull build
overfull pack --strip-comments
overfull pack --list            # show the plan, write nothing
```

Writes `overfull-pack.tar.gz` for an arXiv or camera-ready source upload: only the
files the last build read (from its `.fls` recorder file), the generated `.bbl` under
the name arXiv expects (`<main>.bbl`), and nothing else. Build products, `.git`,
files the build never read and files over 10 MB (`--max-file-mb`) are left out, and the `.bib` is left
out because the `.bbl` replaces it. Files outside the project (`../x.sty`) are reported
because arXiv has no `../`. Warnings follow the list: `\pdfoutput=1` outside the first five lines of the main file (arXiv ignores it there), a file read under a different letter case than on disk (fine on macOS and Windows, a missing file on arXiv's Linux), and two files whose names differ only in case. The list of what was left out and why goes to stderr. The
working tree is never changed.

| Flag | Effect |
| --- | --- |
| `--out file` | Archive to write (default `overfull-pack.tar.gz`). Must be inside the project. |
| `--strip-comments` | Remove LaTeX comments from `.tex`, `.sty` and `.cls` files in the archive: arXiv publishes the source, comments included. Whole-line comments go; a trailing comment becomes a bare `%`; `\%`, verbatim blocks and `comment` environments are handled. |
| `--flatten` | Put every `\input` and `\include` of the main file (and of the files they pull in) into the main file, so the archive has one `.tex` file. An `\include` gets `\clearpage` before and after. The inlined files are left out of the archive; a name that matches no file stays as it is, with a warning (`flatten-missing`). |
| `--manifest` | Also write `<archive>.manifest.json` next to the archive: the path, size and SHA-256 of every file in it, as they are after `--flatten` and `--strip-comments`. |
| `--verify` | After writing the archive, unpack it into a clean temp directory and compile it with `pdflatex` until the references settle, the way arXiv does: no `.git`, no build products, no `.bib`, no network. A build that needs a file the archive left out exits 1 and prints the engine's error. Not with `--list`. |
| `--list` | Print the plan and write nothing. |
| `--main file` | Main `.tex` file (default `main` in `overfull.yml`). |
| `--json` | Print `{archive, files, excluded, strippedComments, warnings, verify}` (and `flattened`, `manifest` when asked for); `archive` is `null` with `--list`. |
| `--config file` | Config file (default `overfull.yml`). |

Needs a build first (exit 2 otherwise). `tar` must be on the PATH.

`pack` also warns (`comment-author-name`) when a name from `\author` or the git `user.name` (two or more words)
appears in a comment of an archived `.tex`, `.sty` or `.cls` file, because the archive publishes comments. It is
quiet with `--strip-comments`, which removes them.

Three more warnings look at the sources: `unused-file` (a `.tex` file that no `\input`, `\include` or `\subfile` names),
`missing-bbl` (the document has a bibliography but the build left no `.bbl`; arXiv does not run BibTeX or Biber) and
`absolute-path` (an `\input`, `\includegraphics`, `\bibliography` or similar command names a path on your computer, with
its line number).

## fix

```sh
overfull build
overfull fix            # shows a diff, writes nothing
overfull fix --apply    # writes it
```

Shows the changes that fix what the build log reports, as a unified diff, and
writes nothing. With `--apply` it writes them. It reads the log that the last
build wrote, so build first, and check again after `--apply`.

Only mechanical edits of `.tex` files that have one right answer are made. Today
that is an unescaped `&` (`misplaced-alignment-tab`) or `_` (`missing-dollar`) in
running text, which becomes `\&` or `\_`. Math, comments, verbatim blocks,
tables, file names, keys and URLs are left alone, and so is everything before
`\begin{document}`. `fix` never touches a `.bib` file, never uses the network and
never uses a model. Every other problem is listed as not fixed.

| Flag | Effect |
| --- | --- |
| `--apply` | Write the changes. A file with uncommitted changes in Git is refused, so that `git checkout` can undo the fix. Outside Git, each file is first saved as `<file>.orig`. |
| `--force` | With `--apply`: write over uncommitted changes. |
| `--rule id` | Only fix the problems of this rule (repeat it or use commas). |
| `--main file`, `--log file`, `--config file` | As for `check`. |
| `--html` | Print the report as an HTML page with a "Proposed fixes" section (one diff per change; `+` and `-` are in the text, not only in colour). Nothing is written. |
| `--json` | Print `{patches, skipped, applied, remaining}`. Each patch is `{rule, file, line, diff, applied}`; each skipped entry is `{rule, reason, count}`; `remaining` is the number of errors with no mechanical fix. |

Exit codes: 0 when no error is left once the changes are made, 1 when errors are
left (or there was nothing to fix), 2 usage error (also `--apply` over uncommitted
changes), 70 internal error.

## explain

```sh
overfull explain undefined-reference
overfull explain --list
overfull explain verapdf-8-2-5-26 --json
```

Prints what a rule means and how to fix it. Every rule id in a report can be
explained. veraPDF failures have ids of the form `verapdf-<clause>`. An unknown
id prints suggestions and exits with 2 (with `--json`, as a usage error).

| Flag | Effect |
| --- | --- |
| `--list` | List every rule id with its check and title. |
| `--json` | Print the rule (or, with `--list`, an array of all rules) as JSON. |

## doctor

```sh
overfull doctor
overfull doctor --json
```

Reports which tools are available (Node.js, latexmk, LuaLaTeX, Biber, poppler,
veraPDF, latexdiff, Git, Docker), whether the Docker image is pulled, whether
`api.crossref.org` answers (any HTTP response prints "reachable"; `--json` also
has the status code), whether `overfull.yml` is valid, and what is
disabled without each missing tool. It exits with 1 when nothing can build the
document: no local TeX Live (`latexmk`) and no usable Docker image. It also exits
with 1 when the config file is invalid, or the file given with `--config` does
not exist; that line is marked ✕ and shows the whole error. Other missing
tools only limit what can run, and the exit code stays 0. `--json` prints
`{"canBuild", "configValid", "message", "items": [{"name", "ok", "detail", "needFor"?, "status"?, "error"?}]}`.
`--config file` checks a different config file.

## guard

```sh
overfull guard --staged            # git pre-commit hook
overfull guard --staged --offline
overfull guard --hook              # agent pre-tool-use hook, reads JSON on stdin
overfull guard --after             # agent post-tool-use hook, reads JSON on stdin
```

Blocks hand-written bibliography entries when they happen. `--staged` reads the
staged changes to `.bib` files and checks each entry that was added or changed.
An entry passes when it has a valid `overfull cite` marker, carries
`note = {overfull: author-provided}` or `overfull: skip`, or is found in the
indexes (see [What leaves your machine](./references.md#what-leaves-your-machine)).
Removed entries and whitespace or field-order changes pass. Otherwise
the commit is refused and the file, key and the `overfull cite` command to use
are printed. It works before the first commit. `--hook` answers an AI agent's
hook and denies direct writes to `.bib` files by the agent's file tools; anything
it does not recognise is allowed. `--after` runs after every tool call and reports
new `.bib` entries that no `overfull cite` added, such as one a shell command
appended. See [Guard](./with-an-agent.md#guard).

| Flag | Effect |
| --- | --- |
| `--staged` | Check the staged `.bib` changes. |
| `--hook [claude\|gemini\|codex]` | Answer a hook payload from stdin: Claude Code, Gemini CLI or Codex CLI. Without a name, the harness is detected from the payload. |
| `--after [claude\|gemini\|codex]` | Answer a post-tool hook payload from stdin: tell the agent about new `.bib` entries not added by `overfull cite`. |
| `--offline` | With `--staged`: do not ask the indexes. |
| `--json` | With `--staged`: print `{status, files, checked, passed, blocked}`. |

Exit codes: 0 pass, 1 blocked, 2 usage error, 70 internal error. `--hook` and `--after` always exit 0.

## mcp

```sh
overfull mcp
overfull mcp --cwd /path/to/project
overfull mcp --allow-build
```

Runs Overfull as a Model Context Protocol server on stdin and stdout, for AI
tools that have no shell. An MCP client starts it; you do not run it by hand.
It offers the tools `check`, `cite`, `explain`, `pages` and `doctor`, with the
same results as the commands' `--json` output. It cannot build unless started
with `--allow-build`: a person builds the document first. It works on the folder it was
started in, or on `--cwd`, and never on a folder or an output path chosen by the
client. See [Using Overfull over MCP](./mcp.md).

| Flag | Effect |
| --- | --- |
| `--cwd dir` | The project folder. Default: the current directory (or the nearest folder above with `overfull.yml`). |
| `--allow-build` | Add a `build` tool that runs `overfull build`. Only for projects you trust: `latexmk` runs the project's `.latexmkrc` (Perl code), and `build.image` in `overfull.yml` chooses the Docker image. |

## lsp

```sh
overfull lsp
```

A language server, so problems show as squiggles in the editor. When a `.tex` or `.bib`
file is opened or saved it runs `overfull check --offline` on the project (the folder of
the nearest `overfull.yml`, else the file's folder) and publishes the problems. Log and
PDF problems come from the last build, so build first. In Neovim:

```lua
vim.api.nvim_create_autocmd('FileType', {
  pattern = { 'tex', 'bib' },
  callback = function(args)
    vim.lsp.start({ name = 'overfull', cmd = { 'overfull', 'lsp' },
      root_dir = vim.fs.root(args.buf, { 'overfull.yml', '.git' }) })
  end,
})
```

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. For `check`: pass, or warnings without `--fail-on warning`; always 0 with `--fail-on never`. `doctor`: 0 when something can build the document and the config is valid. |
| 1 | Problems found. For `check`: at least one error (or warning with `--fail-on warning`), or nothing was checked (report `status: "skipped"`, for example no log, PDF or `.bib` file was found), or the document was not checked (`status: "incomplete"`: no log and no PDF, but other checks ran). For `build`: the build failed. For `cite`: no confident match, or an ambiguous title. For `pages` and `diff`: rendering or building the PDF failed, or the diff PDF is incomplete. For `doctor`: nothing can build the document, or the config file is invalid or missing. |
| 2 | Usage error: a bad flag, a missing file, an unknown rule or profile, an invalid `overfull.yml`, or a missing tool such as git for `guard --staged`. |
| 70 | Internal error: a bug in Overfull (`EX_SOFTWARE`). Set `OVERFULL_DEBUG=1` for a stack trace and report it. Until 4.0 this was 2. |

Codes 0, 1 and 2 mean the same in proofback (Interop v1); 70 is overfull's own.

Under `--json`, a usage or internal error is also JSON on stdout (see below), with
the same exit code (2 or 70).

## JSON output

A JSON Schema for the `check --json` report is in the repository:
[`docs/schema/report.schema.json`](https://github.com/Amet13/overfull/blob/main/docs/schema/report.schema.json).
Validate a saved report with any draft-07 validator, for example
`npx ajv-cli validate -s report.schema.json -d report.json --spec=draft7`.

Every command except `mcp` prints JSON on stdout with `--json`. Each JSON object
starts with `tool` (`"overfull"`), `version` and `schema_version` (the major version
of these shapes, now `1`; refuse a version you do not know). Only `explain --list`
prints an array, without them. These fields, the location object and the exit codes
follow [Interop v1](https://github.com/amet13/overfull/blob/main/docs/interop.md),
which overfull shares with proofback.

| Command | Output |
| --- | --- |
| `check`, `build` | A `Report` (below). |
| `init` | `{template, dir, git}`; `git` is a note, or `null`. |
| `cite` | `{key, entry, source, confidence, added, bib}`. Ambiguous title: `{ambiguous: true, message, candidates}`. No match or no network: `{found: false, query, searched, failures, message}`. Both exit with 1. |
| `pages` | `{pages: [{page, file}]}`. |
| `diff` | `{pdf, base, sha, complete}`. |
| `pack` | `{archive, files, excluded: [{path, reason, detail?}], strippedComments, warnings: [{rule, path, message}]}`. |
| `fix` | `{patches, skipped, applied, remaining}`. |
| `explain <rule>` | `{id, check, severity, title, summary, fix, corpus?}`. With `--list`, an array of these. |
| `doctor` | `{canBuild, configValid, message, items: [{name, ok, detail, needFor?, status?, error?}]}`. `status` is the HTTP status of the CrossRef probe; `error: true` marks an invalid or missing config file. |
| `guard --staged` | `{status, files, checked, passed, blocked}`. |

Failures that the command itself reports (a failed build, a page that cannot be
rendered, a diff that cannot be built) print `{"error": {"code", "message"}}` and
exit with 1. The codes are `build-failed` (also `exitCode`), `render-failed` (also
`page`) and `diff-failed`. Usage errors (bad flag, missing file, unknown rule,
invalid `overfull.yml`) and internal errors print
`{"error": {"code": "usage" | "internal", "message"}}` and exit with 2 (usage) or
70 (internal). A script
can read stdout as JSON in every case and use the exit code for the verdict.

`overfull check --json` and `overfull build --json` print a `Report`. The schema
is stable; fields may be added, never renamed.

```json
{
  "tool": "overfull",
  "version": "3.1.0",
  "schema_version": 1,
  "target": "paper.pdf",
  "status": "fail",
  "checks": [
    {
      "check": "build",
      "status": "pass",
      "summary": "Build succeeded (paper.pdf, 8 pages)",
      "problems": []
    },
    {
      "check": "references",
      "status": "fail",
      "summary": "11 of 12 references verified (1 not found)",
      "stats": { "error": 0, "mismatch": 0, "notFound": 1, "total": 12, "unverifiable": 0, "verified": 11 },
      "problems": [
        {
          "rule": "reference-not-found",
          "check": "references",
          "severity": "error",
          "message": "`lee2023deep` was not found in CrossRef, dblp or arXiv",
          "location": { "file": "references.bib", "line": 88 },
          "detail": "Searched CrossRef, dblp or arXiv: no similar record. The reference may be mistyped or may not exist; Overfull cannot tell which.",
          "fix": "Check the DOI and title against the publisher page, or re-add it from real metadata with `overfull cite \"Deep Graph Transformers\"`. If it is real but unindexed, add `note = {overfull: skip}`.",
          "data": { "key": "lee2023deep", "status": "not-found" }
        }
      ]
    },
    {
      "check": "accessibility",
      "status": "skipped",
      "skippedReason": "No paper.pdf — run `overfull build` first",
      "problems": []
    }
  ]
}
```

Keys are written in this order. Optional fields are left out when empty, and
the object keys inside `stats` and `data` are sorted. The example is shortened:
a real report has one entry per check that ran.

| Field | Type | Notes |
| --- | --- | --- |
| `tool` | `"overfull"` | |
| `version` | string | Overfull version. |
| `schema_version` | number | Major version of the JSON shapes: `1`. Added in 3.3; a change to an existing field raises it. |
| `target` | string? | The PDF that was checked, or the main file when there is no PDF. |
| `assumed` | object? | Only when there is no `overfull.yml`: `{main, mainSource, jobname, profile, profileHow?, bib}`, what the run assumed. `mainSource` is `--main`, `main.tex`, `detected` or `default`. `profileHow` says how the profile was chosen (left out with `--profile`). |
| `status` | `pass` \| `warn` \| `fail` \| `skipped` \| `incomplete` | Worst status of the checks that ran. Skipped checks do not count. `skipped` means every check was skipped and nothing was checked (each check's `skippedReason` says why). `incomplete` means other checks ran but the document checks that were asked for (`build`, `output`, `accessibility`) were all skipped: there was no log and no PDF. A `fail` still reads `fail`. On `skipped` and `incomplete`, `check` exits with 1, whatever `--fail-on` (except `never`). Added in 4.1; read an unknown value as not a pass. |
| `checks[].check` | string | `build`, `output`, `references`, `accessibility`, `venue`. |
| `checks[].status` | `pass` \| `warn` \| `fail` \| `skipped` | `skipped` has `skippedReason`. |
| `checks[].summary` | string? | Short human summary. |
| `checks[].skippedReason` | string? | Present when `status` is `skipped`. |
| `checks[].stats` | object? | Counters. |
| `checks[].omitted` | `[{ rule, severity, count }]`? | With `--max-problems` or `--rule` (and from the MCP `check` tool): problems left out of `problems`, per rule. The status still counts them. Added in 4.1. |
| `findings` | array | Every problem listed in `checks` as a flat [`paper-pipeline/finding/v1`](https://github.com/Amet13/overfull/blob/main/docs/schema/finding.v1.schema.json) object, in reading order: `{tool, rule, severity, message, file?, line?, column?, fix?, fix_hint?, docs_url}`. The same shape paperlock and proofback use. `fix_hint` is the shared name of `fix`. For a paperlock finding, `docs_url` is paperlock's own page. Added in 4.3. |
| `problems[].rule` | string | Stable kebab-case id. See `overfull explain --list`. |
| `problems[].check` | string | The check that reported it. |
| `problems[].severity` | `error` \| `warning` \| `info` | |
| `problems[].message` | string | One line. |
| `problems[].location` | `{ file?, line?, column?, end_line?, end_column?, page? }` | The Interop v1 location object. `file` is relative to the project root, with forward slashes. Lines, columns and pages are 1-based; columns count Unicode code points and `end_column` is exclusive. Each field is left out when unknown: log rules give `file` and `line`, PDF rules `page`, and a few source rules (`anonymity-link`, `figure-missing-alt` on a `tikzpicture`) the full range. |
| `problems[].detail` | string? | Why it happened. |
| `problems[].fix` | string? | What to do. |
| `problems[].related` | number? | Follow-on problems folded into this one. |
| `problems[].evidence` | string? | Raw log lines or bib entry. |
| `problems[].data` | object? | Machine-readable extras (keys, measurements). |
