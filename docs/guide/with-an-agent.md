---
title: Working with an agent
description: Set up Claude Code, Codex, Cursor, GitHub Copilot or Gemini CLI on an Overfull project, the build-and-check loop agents follow, how to review their pull requests, and what they must not do.
order: 10
section: With an agent
---

AI coding agents are good at LaTeX mechanics: fixing build errors, formatting
tables, writing pgfplots code, restructuring files. They are unreliable at facts
they cannot look up, and references are the classic case. Overfull gives the
agent tools for those facts and a clear definition of done.

## What the template gives the agent

| File | Purpose |
| --- | --- |
| `AGENTS.md` | The rules, in about 600 words: layout, the check loop, and guardrails on references, content, venue settings, accessibility and the build. Each problem in `overfull check` carries its own fix, and `overfull explain <rule>` says more. |
| `CLAUDE.md` | One line, `@AGENTS.md`, so Claude Code reads the same rules. |
| `GEMINI.md` | `@AGENTS.md` for Gemini CLI. |
| `.github/copilot-instructions.md` | A short pointer to `AGENTS.md` for GitHub Copilot. |
| `.cursor/rules/overfull.mdc` | An always-on Cursor rule pointing to `AGENTS.md`. |
| `.agents/skills/` | Task instructions in the [Agent Skills](https://agentskills.io) format, one folder per task. |
| `.claude/skills/` | A symlink to `.agents/skills/` for Claude Code. |
| `.claude/settings.json`, `.gemini/settings.json` | The [guard](#guard) hook for Claude Code and Gemini CLI. |
| `overfull.yml` | Project facts: main file, bibliography, profile, venue rules. |

The skills cover starting a paper and moving to a venue's style kit
(`start-paper`), adding citations
(`add-citation`), fixing the build (`fix-build`), adding figures (`add-figure`),
accessibility (`make-accessible`), page limits (`fit-page-limit`), arXiv
(`prepare-arxiv`), AI disclosure (`write-disclosure`), preparing a PR
(`review-changes`) responding to reviewers (`respond-to-reviewers`) and running the four
paper-pipeline tools in order (`pipeline`).

## Setting up each agent

All of them work best with the `overfull` command on `PATH`: from the release
download, or inside the Dev Container (see [Install](./install.md)). Building
also needs Docker or a local TeX Live. With Docker only, `AGENTS.md` tells the
agent to use the Makefile instead (`make build`, `make check ARGS=--json`,
`make cite ARGS=...`, `make explain RULE=...`, `make doctor`), which runs the
same commands in the image; the guard hook then only shows a notice.

**Claude Code** reads `CLAUDE.md`, which imports `AGENTS.md`, and loads skills
from `.claude/skills/`. Start it in the project folder with `claude`.

**Codex** (CLI, IDE extension and cloud) reads `AGENTS.md` at the repository root.

**Cursor** reads `AGENTS.md` and the always-on rule in `.cursor/rules/overfull.mdc`.

**GitHub Copilot** coding agent and Copilot in VS Code read `AGENTS.md` and
`.github/copilot-instructions.md`. For the
cloud coding agent, make sure the environment can run Docker or install the
CLI; see GitHub's documentation on customizing the agent environment.

**Gemini CLI** reads `GEMINI.md`, which imports `AGENTS.md`.

Other agents (Windsurf, Cline, Zed, Aider and more) read `AGENTS.md` or can be
told to; every instruction they need is in that file and in plain-Markdown skills.

Agents that support Agent Skills find them in `.agents/skills/` or
`.claude/skills/`, depending on the tool. Agents that do not can still follow
them: `AGENTS.md` lists each skill and says to read its `SKILL.md` in
`.agents/skills/` first, and each `SKILL.md` is plain Markdown.

## The loop

`AGENTS.md` tells the agent to run this after every change:

```sh
overfull build
overfull check --json
```

It fixes every `error`, reviews every `warning`, and repeats. The task is done
when `overfull check` reports no errors (exit code 0). The JSON is a stable
`Report` (see [CLI reference](./cli.md#json-output)), so the agent gets a rule id,
a file and line or page, and a suggested fix for each problem. For a rule it does
not know, it runs `overfull explain <rule>`.

When layout matters, agents that can read images use `overfull pages 3-4` to
render pages and look at them.

A session in a workshop paper with a nine-page limit, after one request ("Add the
Vaswani et al. transformer paper to related work; stay under the 9-page limit"):

```text
$ overfull cite arXiv:1706.03762
found  arXiv 1706.03762  Attention Is All You Need
       Vaswani, Shazeer, Parmar, Uszkoreit, Jones, Gomez, Kaiser, Polosukhin (2017)
added  vaswani2017attention → references.bib

$ overfull build && overfull check --json
{ "status": "fail", "checks": [ …
  { "check": "venue", "status": "fail", "problems": [
    { "rule": "page-limit-exceeded", "severity": "error",
      "message": "The main text is 10 pages; the limit is 9 (11 pages in total)",
      "location": { "page": 10 } } ] } ] }

$ overfull build && overfull check      # Table 3's per-dataset rows moved to the appendix
overfull paper.pdf  PASS
  ✓ build          Build succeeded (paper.pdf, 11 pages)
  ✓ output         No problems found in the output
  ✓ references     32 of 32 references verified
  ✓ accessibility  Tagged, PDF/UA valid (veraPDF)
  ✓ venue          profile paper, main text 9 pages, limit 9 (11 in total)
```

The agent never typed the BibTeX entry, and it fixed the page limit by moving
content, not by shrinking fonts or margins.

## Reviewing what an agent did

Ask the agent to work on a branch and open a pull request. The `review-changes`
skill has it:

- commit one logical change at a time with descriptive messages,
- run `overfull diff --base main` to produce a PDF with changes highlighted,
- list in the PR what changed, what it could not verify, and remaining warnings.

Read the highlighted PDF, not only the LaTeX diff. Check every new citation is
one you meant, and every claim matches your notes. The template workflow builds
the PDF and runs the checks on the PR, writing the report to the job summary and
as annotations, and attaches the PDFs, including the highlighted-changes PDF, as
an artifact.

## Review rounds

When reviews or an advisor's comments come back, ask the agent to "respond to
the reviewers". The `respond-to-reviewers` skill first checks for
[proofback](https://github.com/Amet13/proofback) (`proofback --version` or a
`.proofback/` directory):

- **With proofback**, the agent imports each review file (an annotated PDF,
  notes from an email, a Word document) into a round, with reviewer names
  anonymized for peer review. It agrees a plan for each item with you, makes one
  commit per item, records each result with `proofback resolve`, and ends with
  `overfull diff`, the response letter and the answered PDF.
- **Without it**, the agent keeps `notes/reviews.md` and `notes/response.md` by
  hand, as before.

Either way, before the first import it asks whether git may keep the review
record, it never quotes reviewer text in a commit or pull request, new results
come only from you, and new references only through `overfull cite`. Before you
upload the source, `overfull check --profile arxiv` reports review records left
in the project (`review-records-in-source`).

## Prompts that work

Point the agent at sources and tell it what done means:

- "Add citations for the three papers in `notes/related.md` using `overfull cite`,
  and cite them in the related-work section where the notes say."
- "The build fails. Fix it without changing the engine or removing content."
- "Make a figure from `figures/data/ablation.csv` comparing the four variants.
  Write alt text from the data."
- "We're one page over the limit. Show me options; don't cut content without asking."
- "Run `overfull check --profile arxiv` and fix what it finds. Ask me before
  stripping comments."
- "Draft the AI-use statement for this venue. Here is the policy: <link>."

Prompts that cause trouble: "write the introduction", "add some references on
X", "make it shorter" with no constraints. They ask the agent to supply facts it
does not have.

## What agents must not do

`AGENTS.md` makes these hard rules:

- Add references only with `overfull cite`. Never write BibTeX from memory, and
  never cite a key that check reports as `reference-not-found`.
- Never invent data, results, numbers or quotes. Research claims come from
  `notes/` or from you.
- Never weaken `overfull.yml` (venue rules, profile, checks, ignore lists) to make
  a check pass.
- Never shrink fonts, margins or spacing to meet a page limit.
- Keep tagging on and give every figure real alt text.
- Never claim that no AI was used in a disclosure.

If an agent breaks one, the check report or the PR diff usually shows it. See
[Responsible use](./responsible-use.md) for the reasoning.

## Guard

Rules in `AGENTS.md` are requests. The guard enforces the one that matters most:
no hand-written bibliography entries. It works at three points: before the agent's
file tools write, after every tool call, and at commit time. The
[threat model](./threat-model.md) says what each one stops, and what none does.

**In the agent.** `overfull guard --hook` answers an agent's pre-tool-use hook.
When the agent's file tools try to add or change an entry in a `.bib` file, the
hook denies the call and tells the agent to use `overfull cite`. An edit that only
removes whole entries is allowed (the agent may delete an entry you asked it to
remove): the hook works out the new file from the file on disk and the edit, and
every entry in it must be an unchanged entry of the old file. Reading a `.bib`
file, and every other tool and file, is allowed. The hook acts only in an Overfull
project: when no `overfull.yml` is found in the file's folder or a folder above it
(up to the Git root), it allows the call, so the Claude Code plugin does not get in
the way of other projects. The template ships the hook settings for
three agents; the formats were read from their documentation on 2026-11-10, and the
after-tool formats below on 2026-12-04.

| Agent | Settings file | Event and tools | Documentation |
| --- | --- | --- | --- |
| Claude Code | `.claude/settings.json` | `PreToolUse`: `Write`, `Edit`, `MultiEdit` | <https://code.claude.com/docs/en/hooks> |
| Gemini CLI | `.gemini/settings.json` | `BeforeTool`: `write_file`, `replace` | <https://geminicli.com/docs/hooks/> |
| Codex CLI | `.codex/hooks.json` | `PreToolUse`: `apply_patch` (files named in the patch) | <https://developers.openai.com/codex/hooks> |

Codex loads project hooks only when you trust the project's `.codex/` folder.

Cursor has hooks too, but its documentation does not list the input of its
`Write` tool, and the hook that names the edited file runs after the edit and
cannot block it, so there is no hook for Cursor yet. It still gets the rules in
`AGENTS.md` and the pre-commit guard below.

`overfull init --here --agents` writes these files. If one already exists, the
Overfull hook is added and your other settings are kept; a file that is not
valid JSON is left alone. The guard is a small command that is not run through
Docker. When `overfull` is not on `PATH`, the hook command cannot check anything:
for a `.bib` write in a folder with `overfull.yml` it shows a one-line notice
(`systemMessage`, which all three agents display) and lets the call through:

```sh
if command -v overfull >/dev/null 2>&1; then overfull guard --hook claude;
elif [ -f overfull.yml ] && grep -qi '\.bib'; then echo '{"systemMessage":"overfull is not on PATH, ..."}'; fi
```

It uses a POSIX shell, so on Windows it needs Git Bash or WSL. An unreadable or
unknown payload is always allowed: a broken guard must not stop the agent's
other tools.

**After every tool call.** The hook above sees only the file tools. A shell
command, a script or a download can still write a `.bib` file (`cat >> refs.bib`),
and Overfull does not try to parse shell. So a second hook, `overfull guard --after`,
runs after every tool call and looks at the files instead. It keeps a snapshot of
the project's `.bib` files (those `overfull.yml` names and any in the project
folder) in the user cache directory, outside the project. A file whose size and
modification time did not change is not read. In one that changed, every entry
that is new since the last tool call and was not added by `overfull cite` is
reported to the agent once, by file, line and key, with the instruction to remove
it and use `overfull cite`, or, if the author added it, to leave it and say so.
The tool's own result is not hidden. The first call in a project only takes the
snapshot.

| Agent | Settings file | Event | How the agent is told |
| --- | --- | --- | --- |
| Claude Code | `.claude/settings.json` | `PostToolUse`, every tool | `decision: "block"` with the reason, shown next to the tool result |
| Gemini CLI | `.gemini/settings.json` | `AfterTool`, every tool | `additionalContext`, added to the tool result |
| Codex CLI | `.codex/hooks.json` | `PostToolUse`, every tool | `additionalContext`, added as developer context |

It runs only in a folder with `overfull.yml` and with `overfull` on `PATH`, and
takes about a tenth of a second. It reports and never undoes a write: the
pre-commit guard below still decides what is committed.

**At commit time.** `overfull guard --staged` compares the staged `.bib` files
with `HEAD`, entry by entry. A new or changed entry passes when it was added by
`overfull cite`, when it carries `note = {overfull: author-provided}` (or
`overfull: skip`), or when the indexes confirm it. Otherwise the commit is
refused and each entry is listed with the `overfull cite` command to use:

```text
refs.bib:12  ongaro2014search
  not added by `overfull cite`, and no index confirms it
  add it properly:  overfull cite "In search of an understandable consensus algorithm"
  or, if you wrote it yourself, add to the entry:  note = {overfull: author-provided}
```

Moved entries, removed entries and whitespace or order changes pass. Use
`--offline` to skip the lookup. Install it in one of three ways:

- `overfull init --here --hooks` writes `.git/hooks/pre-commit` if there is none.
  If one exists it is not changed and the line to add is printed. Without
  `overfull` on `PATH` that hook prints a notice and lets the commit through.
- With the [pre-commit](https://pre-commit.com) framework: the templates ship a
  `.pre-commit-config.yaml` with a local hook, so `pre-commit install` is enough.
  In another project add to `.pre-commit-config.yaml`:

  ```yaml
  repos:
    - repo: https://github.com/amet13/overfull
      rev: v3.1.0  # a release tag
      hooks:
        - id: overfull-guard
  ```

- By hand: put `overfull guard --staged || exit 1` in your pre-commit hook.

The author can still add an entry by hand: write it, add
`note = {overfull: author-provided}`, and commit. That note is the author's
statement; the agent rules forbid the agent to add it. An agent can still write
it through the shell, so the guard names every new entry that passes on the note
alone ("Vouched for by the author, not verified: …"), and the job summary lists
all of them: check that you wrote each one.

## Install as a Claude Code plugin

The repository is also a Claude Code plugin and a plugin marketplace
(`.claude-plugin/plugin.json` and `.claude-plugin/marketplace.json`, read from
<https://code.claude.com/docs/en/plugins-reference> and
<https://code.claude.com/docs/en/plugin-marketplaces> on 2026-11-10). The plugin
loads the ten skills from `skills/` (the same files the templates carry) and both
guard hooks. It needs the `overfull` command on `PATH`. In a shell:

```sh
claude plugin marketplace add amet13/overfull
claude plugin install overfull@overfull
```

Or inside Claude Code:

```text
/plugin marketplace add amet13/overfull
/plugin install overfull@overfull
```

Plugin skills are namespaced, for example `/overfull:add-citation`. The plugin
does not write `AGENTS.md` or `overfull.yml` into a project; run
`overfull init --here` for that.

## Install as a Gemini CLI extension

The repository is also a Gemini CLI extension (`gemini-extension.json`, format
read from <https://geminicli.com/docs/extensions/reference/> on 2026-11-10). It
adds the skills from `skills/` and the MCP server; the guard hook comes from the
project's `.gemini/settings.json`, which `overfull init --here --agents` writes.

```sh
gemini extensions install https://github.com/amet13/overfull
```

Codex and Cursor package plugins differently; there is no package for them in
this release. `overfull init --here --agents` sets up both.

## Agents without a shell

Desktop apps and cloud editors cannot run `overfull` in a terminal. For them,
`overfull mcp` offers the same checks as a Model Context Protocol server. See
[Using Overfull over MCP](./mcp.md).
