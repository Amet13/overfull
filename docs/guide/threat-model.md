---
title: Threat model
description: What Overfull's agent guard and reference check stop, what they only make visible, and what they do not stop.
order: 52
section: Project
---

Overfull guards against one thing above all: an invented or wrong reference
reaching a submitted paper, whether an agent or a person wrote it. This page goes
through the ways that can happen and says, for each, which layer stops it, which
only shows it, and what nothing stops. [SECURITY.md](https://github.com/amet13/overfull/blob/main/SECURITY.md)
covers the rest: building untrusted projects, reading files from untrusted
sources, and the supply chain.

## The layers

| Layer | When it runs | What it does |
| --- | --- | --- |
| Agent rules (`AGENTS.md`, the skills) | Every turn | Ask the agent to add references only with `overfull cite`. A request, not enforcement. |
| Pre-tool guard (`overfull guard --hook`) | Before an agent's file tool writes | Denies a write or edit that adds or changes a `.bib` entry. |
| After-tool guard (`overfull guard --after`) | After every tool call | Tells the agent about each new entry `overfull cite` did not add. Undoes nothing. |
| Pre-commit guard (`overfull guard --staged`) | At `git commit` | Refuses a new or changed entry unless `overfull cite` added it, the author vouched for it, or an index confirms it. |
| Reference check (`overfull check`, the Action) | Locally and in CI | Looks up every entry and reports invented works, identifiers of other works and wrong metadata. |

The guards are set up in [the agent guide](./with-an-agent.md#guard). The
check is what a pull request shows; the guards only make it less likely that
there is anything to show.

## Case by case

**An agent writes an entry with its file tools.** Stopped before the write in
Claude Code (`Write`, `Edit`, `MultiEdit`), Gemini CLI (`write_file`, `replace`)
and Codex CLI (`apply_patch`, once you trust the project's `.codex/` folder).
Cursor's hooks cannot block a write yet, so it gets only the rules and the
pre-commit guard.

**An agent writes an entry through the shell, a script or a download**
(`cat >> refs.bib`). Not stopped: Overfull does not parse shell commands. The
after-tool guard tells the agent right after the call, and the pre-commit guard
refuses the commit unless an index confirms the entry.

**An agent marks its own entry as the author's** (`note = {overfull:
author-provided}`). The rules forbid it, but an agent with a shell can write it,
and the guards accept the note: it is the author's word. Not stopped, but shown:
`guard --staged` and the job summary list every entry that passes on the note
alone ("Vouched for by the author, not verified"). Check that you wrote each one.

**An agent copies or forges the marker of `overfull cite`.** The
`x-overfull = {cite … <hash>}` field makes later edits evident; it is not
authentication, since anyone can compute the hash. The guards accept a valid
marker. The check does not: it looks the entry up like any other, and an invented
work is still `reference-not-found`. The marker counts only when the indexes could
not be asked (offline, or every index failed).

**A commit skips the hook** (`git commit --no-verify`, a commit made on GitHub,
a hook that was never installed). Not stopped by the guard. The check in CI (the
Action, or the workflow `overfull init --here --ci` writes) still fails on an
invented entry. Make it a required status check to block the merge.

**A real paper cited with wrong details.** The guards pass entries an index
confirms. The check reports wrong authors, a wrong year, and a DOI or arXiv id of
another work. It does not compare the venue, and a shortened author list passes:
[How accurate is the reference check](./accuracy.md) has the numbers.

**An index that cannot be reached.** An entry no index could answer is reported
as "could not be checked" (a warning), never as verified and never as not found.
The report says which index failed.

**A repository that ships its own answers.** A reference cache inside the project
(`.overfull/cache/refs.json`) could claim that invented entries were verified. It
is read only when the person running Overfull asks for it (`--project-cache`),
never because `overfull.yml` says so, never in CI and never through a symlink.

**Text that tries to act as a command.** Entry fields, log lines and file names
end up in front of agents and CI runners. In GitHub Actions, workflow commands in
everything Overfull prints are neutralized, inside `::stop-commands::` with a
random token. `guard --after` shows keys and file names to the agent only as
plain names (letters, digits and `_ . : / + -`, at most 80 characters), so a
downloaded entry's key cannot read as an instruction. BibTeX that `overfull cite`
takes from a publisher keeps only an allowlist of TeX commands.

**A project you build.** Not covered. A LaTeX project is code: latexmk runs its
`.latexmkrc` as Perl, and TeX can read and write files. Build only projects you
trust. `overfull check` on outputs built elsewhere runs no project code.

## What no layer does

- Judge whether a cited work supports the sentence that cites it.
- Decide with a model: every verdict comes from what the indexes answer.
- Stop a person. An author can add any entry and vouch for it; the report then
  lists it as vouched for, not verified.
