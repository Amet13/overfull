---
title: Configuration
description: Reference for overfull.yml, the project configuration file read by every overfull command and the GitHub Action.
order: 41
section: Reference
---

`overfull.yml` lives at the project root (`overfull.yaml` also works, and
`--config file` names another file). Every command reads it, and command flags
override it for a single run. All fields are optional; the templates ship a
filled-in file. Unknown keys are an error: Overfull stops with exit code 2 and
suggests the closest valid key. Paths are relative to the folder that holds the
config file.

```yaml
main: main.tex
jobname: thesis           # output is thesis.pdf / thesis.log
bib: [references.bib]
profile: thesis           # built-in name; venue fields below override it
checks: [build, output, references, accessibility, venue, paperlock]
references:
  mailto: you@example.org # polite pool for CrossRef (and OpenAlex)
  ignore: [rfc9110]
  requireCite: true       # unverified entries need an `overfull cite` marker or an author-provided note
venue:
  pageLimit: { max: 9, endLabel: overfull:main-end }
  anonymous: false
  disclosure: required
build:
  engine: auto            # local latexmk if present, else Docker
  image: texlive/texlive:latest
  outDir: build           # latexmk output folder (optional)
```

## Top level

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `main` | path | `main.tex`, else the only `.tex` file in the project folder with a `\documentclass` | Main `.tex` file. With several candidates and no match, `check` asks for `--main` or this key. |
| `jobname` | string | `main` without `.tex` | Output name. Overfull looks for `<jobname>.pdf`, `<jobname>.log` and `<jobname>.aux`. Without `jobname`, `overfull build other.tex` names the output `other`. |
| `bib` | string or list of paths | the files named by `\addbibresource` or `\bibliography` in `main`, else every `.bib` in the project folder | Bibliography files. `overfull cite` writes to the first one unless `--bib` is given (and to `references.bib` if there is none). |
| `profile` | string | `generic` | Venue profile: `generic`, `thesis`, `paper`, `arxiv` or `double-blind`. See [Venues](./venues.md). A mapping with the `venue` fields is also accepted. |
| `checks` | string or list | the profile's checks (all five for every built-in profile) | Checks to run: `build`, `output`, `references`, `accessibility`, `venue`. |

## references

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mailto` | email | `$OVERFULL_MAILTO`, else none | Contact address sent to CrossRef and OpenAlex for their polite pool (see [What leaves your machine](./references.md#what-leaves-your-machine)). `--mailto` overrides it. |
| `ignore` | string or list of keys | `[]` | Entries not to verify. |
| `cache` | `user` \| `project` | `user` | Ignored. A project cannot choose to keep its own cache: `project` here gives a `refs-cache-ignored` notice. Use `--project-cache` or `OVERFULL_REFS_CACHE=project` instead (see [Cache](#cache)). |
| `requireCite` | boolean | `false` | Every cited entry that is not verified must carry an intact `x-overfull = {cite … <hash>}` field from `overfull cite` (the hash makes edits evident; it is not authentication) and a DOI, eprint or URL, or the author's `note = {overfull: author-provided}` (authors only, never agents); otherwise `reference-unproven` (error), also offline. Offline, a valid marker gives `reference-not-reverified` (warning). Off by default; the templates turn it on. If you write entries yourself and use no agents, you can turn it off. See [References](./references.md#provenance). |

`mailto` does not turn OpenAlex on. With the `OPENALEX_API_KEY` environment
variable set, OpenAlex is one of the title searches; without it, OpenAlex is asked
without a key only when DBLP gives no answer, or for one DOI when doi.org cannot
answer. There is no config key for the key, so it never ends up in the
repository. What each service receives: [What leaves your machine](./references.md#what-leaves-your-machine).

You can also skip a single entry with `note = {overfull: skip}` in the `.bib`.
See [References](./references.md).

## venue

Fields here override the chosen profile. `profile` can also hold these fields
as a mapping.

| Field | Type | Meaning |
| --- | --- | --- |
| `pageLimit` | number or mapping | A number is shorthand for `{ max: <number> }`. |
| `pageLimit.max` | number | Maximum pages that count. |
| `pageLimit.endLabel` | string | Count only up to the page of this `\label`, conventionally `overfull:main-end`. |
| `paper` | `a4` \| `letter` \| `any` | Expected paper size. Wrong size is a warning (3 mm tolerance). |
| `anonymous` | boolean | Check for author-identifying information. |
| `disclosure` | `required` \| `recommended` \| `off` | A missing AI-use disclosure is an error with `required`, `info` with `recommended`, and not checked with `off`. An unfinished one is an error with `required`, a warning with `recommended`. |
| `accessibility` | `required` \| `recommended` \| `off` | Accessibility problems are errors with `required`, warnings with `recommended`, and the check is skipped with `off`. |
| `arxiv` | boolean | Apply the arXiv packaging rules. |
| `reviewRecords` | `check` \| `ignore` | `ignore` turns off `review-records-in-source`, which reports review records (`.proofback/`, `notes/reviews.md`, `notes/response.md`, `*-answered.pdf`) under `arxiv` and anonymous profiles. Default `check`. |
| `leftoversAllow` | list | Macros (`\todo`, `\hl`) and words (`XXX`, `red`) to keep on purpose: `placeholder-text`, `leftover-color` and `draft-leftovers` do not report them. Case-sensitive. Default: none. |
| `leftovers` | `warn` \| `error` \| `off` | Severity of `placeholder-text`, `leftover-color`, `draft-leftovers` and `acm-front-matter`. Default `error` for arXiv profiles (`leftover-color` stays `warn`), `warn` for the rest. |
| `figures` | mapping | `minDpi` (default 150) and `minTextPt` (default 5) set the thresholds of `low-resolution-image` and `figure-text-too-small`; `severity` (`warn`, `error` or `off`, default `warn`) sets how they count. Type 3 fonts are not affected. |
| `checks` | list | Checks to run, as the top-level `checks` (the top-level key wins). |
| `name`, `description` | string | Label for the profile. |
| `extends` | string | Built-in profile to start from (default: `profile`, else `generic`). |

## build

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `engine` | `auto` \| `local` \| `docker` | `auto` | How `overfull build` and `overfull diff` run their tools. `auto` uses a local `latexmk` if found, else Docker. |
| `image` | string | `texlive/texlive:latest` | Docker image for `overfull build`, `diff` and `pages`. Pin it to keep builds reproducible. The `OVERFULL_IMAGE` environment variable overrides it, and `overfull build --image` overrides both. `overfull check` ignores it: it runs veraPDF/pdffonts only in `--image`, `$OVERFULL_IMAGE` or the default image. |
| `outDir` | path | the `$out_dir` of a `.latexmkrc`, else `.` | Where latexmk writes the PDF, log and aux files. `overfull build` passes it as `-outdir`/`-auxdir`, and `overfull check` reads from it. |

`main`, `jobname` and `outDir` may contain only letters, digits, `.`, `_`, `-`
(and `/` except in `jobname`), and no `..`: latexmk passes them to a shell.
Paths (`bib`, `--pdf`, `--log`, `--aux`) must stay inside the project folder.
Files Overfull writes (`cite --bib`, `diff --out`, `pages --out`, a relative
`check --write` file) must stay inside it after resolving symlinks, and a report
file must not be a symlink itself; otherwise the command exits with 2. A `.bib` named by `\bibliography{../shared/refs}`
outside the project is not read: the check warns (`bib-outside-project`).

## Cache

Reference lookups are cached outside the project, in your user cache folder:
`$XDG_CACHE_HOME/overfull` (else `~/.cache/overfull`), or
`%LOCALAPPDATA%\overfull` on Windows, one subfolder per project. A cache inside
the repository could be committed, and a committed cache would let a pull
request mark a made-up reference as verified. Delete the folder to force fresh
lookups.

`overfull check --project-cache`, or `OVERFULL_REFS_CACHE=project` in your
environment, keeps the cache in `.overfull/cache/refs.json` instead. Only you
can turn this on: `references.cache: project` in the project's `overfull.yml`
is ignored with a `refs-cache-ignored` notice, because a repository that trusts
its own cache could ship one that marks made-up references as verified.

The project cache is repository content, so in CI (`CI`, `GITHUB_ACTIONS`,
`TF_BUILD`, `GITLAB_CI`, `BUILDKITE`, `CIRCLECI`, `JENKINS_URL` or
`TEAMCITY_VERSION` set) Overfull never reads it, tracked by git or not, and
uses a fresh cache for the run. Outside CI a cache reached through a symlink
(`.overfull -> somewhere`) is not used either. Both are reported as
`refs-cache-ignored`.

`overfull pages` writes images to `.overfull/pages`, and `overfull diff` builds
in `.overfull/diff`. The templates add `.overfull/` to `.gitignore`.

## Environment variables

| Variable | Effect |
| --- | --- |
| `OVERFULL_MAILTO` | Contact address, used when `references.mailto` and `--mailto` are not set. |
| `OVERFULL_IMAGE` | Docker image, overrides `build.image`; the image `overfull check` may use for veraPDF/pdffonts. |
| `OVERFULL_REFS_CACHE` | Set to `project` to keep the reference cache in `.overfull/cache/refs.json` (like `check --project-cache`). Never used in CI. |
| `OVERFULL_NO_DOCKER` | Set to `1` to never use Docker: no image checks, and no Docker fallback for building, pdffonts or veraPDF. `doctor` shows Docker as not used. |
| `OPENALEX_API_KEY` | Sent to OpenAlex; makes it one of the title searches for `check` and `cite` (without it, OpenAlex is only a fallback). |
| `SEMANTIC_SCHOLAR_API_KEY` | Sent to Semantic Scholar for a higher rate limit. |
| `OVERFULL_DEBUG` | Set to `1` to print a stack trace on an internal error. |

## Agents and this file

`AGENTS.md` tells agents to read this file and not to change the `venue`
section, `profile`, `checks` or `references.ignore` to make a check pass. Review
any pull request that touches it.
