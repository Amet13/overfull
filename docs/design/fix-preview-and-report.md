# Design: `overfull fix` with a preview, and a shareable report

Status: approved. Steps 1 and 2 of the rollout are implemented (`fix` preview and
`--apply`, two fixers); the HTML section and the MCP tool are not. Needs approval because it adds to the v4
interface (a command, a JSON field, an MCP tool). Nothing here removes or
renames anything, so `packages/cli/test/contract-v4.test.ts` stays valid.

## What exists today

- `overfull check --html` and `--write html=report.html` already print one
  self-contained HTML page (light and dark, printable, no scripts).
  `packages/core/src/report/html.ts` renders it.
- There is no `overfull fix`. 33 of the 55 corpus cases have a `fixed.tex`
  that proves a mechanical fix exists, but nothing applies it.
- Each problem has a text `fix` ("what to do"), not a change a tool can apply.

So the "HTML report" part is an extension of what ships, not a new feature.

## Goals

1. Show the user the exact change before anything is written.
2. Fix only what is mechanical and has one right answer.
3. Never touch `.bib` content, never invent research content, never use the
   network, never use a model.
4. Let the HTML report carry the proposed changes, so a co-author can review
   them without running anything.

## `overfull fix`

```text
overfull fix [--apply] [--rule id] [--json | --html] [--main file] [--config file]
```

- **Default is a preview.** It prints a unified diff of every proposed change
  and writes nothing. Exit codes follow `check`: 0 when no problem is left
  after the proposed changes, 1 when some remain, 2 for a usage error.
- **`--apply`** writes the changes. It refuses to run when a file to change
  has uncommitted edits in git (a clean undo is `git checkout`), unless
  `--force` is given. Outside a git repository it writes `file.tex.orig` first.
- **`--rule id`** limits the run to one rule (repeatable).
- `--json` prints `{patches, skipped}` (below). `--html` prints the report
  page with a "Proposed fixes" section.
- It runs the build check first, so it works from the same log the user
  already has (output and venue problems have no fixers yet). The references check is never fixed
  here: those problems need a human or `overfull cite`.

### Fixers

A fixer is a pure function for one rule id: it gets the problem and the source
text and returns edits `{file, start, end, old, new}`, or nothing. Rules:

- An edit is valid only if `old` still matches the file exactly. Otherwise it
  goes to `skipped` with a reason, and nothing is written for that problem.
- No two edits in one file may overlap. All edits to a file apply or none do.
- Only `.tex` files inside the project, never symlinks, with the same path
  checks `check --write` already uses (`safety.ts`).
- Verbatim, comments and math are respected: a fixer must not edit inside
  `verbatim`, `lstlisting`, `minted` or after `%`.

First set, each backed by an existing corpus `fixed.tex`: `&` and `_` in running
text (`ampersand-in-text`, `underscore-in-text`). `^` is left out: `x^2` could
be wrapped in `$` or rewritten, so it has no single right answer. Every fixer ships with a corpus case whose `fixed.tex` is the
expected output, and `scripts/corpus.mjs` checks that applying the fixer to
`main.tex` gives `fixed.tex` byte for byte and that `check` is clean after.

### JSON (additive)

```json
{
  "patches": [
    { "rule": "ampersand-in-text", "file": "main.tex", "line": 3,
      "diff": "--- a/main.tex\n+++ b/main.tex\n@@ ...", "applied": false }
  ],
  "skipped": [{ "rule": "undefined-control-sequence", "reason": "no mechanical fix" }]
}
```

Plus one optional field on `problems[]` in `check --json`: `fixable: boolean`
(true when `fix` would propose a change). Fields are added, never renamed.

### Agents

A read-only MCP tool `fix_preview` returns the same JSON. There is no MCP tool
that applies changes: an agent that wants one runs `overfull fix --apply`
through its shell, where the user's permission prompt applies.

## HTML report

Keep `--html` as it is, and add three things, all optional in the page:

- A "Proposed fixes" section with each diff (added and removed lines marked by
  text and a symbol, not by colour alone), shown by `fix --html` and
  `check --html --with-fixes`.
- Problems grouped by file, with a count per file, and a link from each
  problem to its rule page on `/rules/`.
- A footer with the overfull version, the date, and the command that made the
  page, so a co-author knows how to reproduce it.

Still one file, no scripts, no network requests, every string escaped as in
`html.ts` today. No new command: `overfull report` is not added.

## Tests

- Unit tests per fixer, including the "must not edit" cases above.
- The corpus round trip described above, in CI.
- A contract test addition: `fix` is a command; the JSON keys are listed in
  the baseline when 4.2 is cut.
- HTML: snapshot with a diff section, plus the existing escaping tests on a
  diff that contains `<script>` text.

## Rollout

1. `fix` preview for two rules, `--json`, docs page, changelog line.
2. `--apply`, the git check, the `.orig` fallback.
3. More fixers, one rule per pull request, each with its corpus case.
4. HTML section and `--with-fixes`.
5. `fix_preview` MCP tool.

Steps 1 and 2 are a minor release (4.2). Nothing is breaking.

## Decisions for Amet

1. **Preview by default** (`--apply` to write) or `--dry-run` as in the plan?
   Recommended: preview by default. It is the safer default and matches the
   promise that overfull never changes a paper silently.
2. **Refuse on uncommitted edits** by default? Recommended: yes, with `--force`.
3. **Extend `--html`** instead of adding `overfull report`? Recommended: extend.
