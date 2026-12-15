---
title: FAQ
description: Common questions about Overfull, its checks, references, agents, privacy and templates.
order: 50
section: Project
---

## Do I need to use an AI agent?

No. Every check works the same from `make check`. The agent files in the
templates do nothing unless an agent reads them, and you can delete them.

## Do I need to install TeX Live?

No. Docker is enough: `overfull build` compiles in the official TeX Live image. If you already
have TeX Live, `overfull build` uses it.

## Can I use Overfull with my own template or class?

Yes. Add an `overfull.yml` with your main file, job name and bibliography, build
as you normally do, and run `overfull check`. The accessibility check depends on
whether your class supports tagging.

## Does it work with pdfLaTeX or XeLaTeX?

The checks read logs from LuaLaTeX, pdfLaTeX and XeLaTeX. The templates use
LuaLaTeX because LaTeX's tagging support works best with it. The paper template
also builds with pdfLaTeX (`make arxiv`, which writes `paper-arxiv.pdf`),
because arXiv does not support LuaLaTeX. See [Venues](./venues.md#arxiv).

## A real reference is reported as not found. What now?

Add a `doi` field if the work has one, and check the title for typos or LaTeX
markup. Some venues are not indexed. If you are sure the entry is right, opt it
out with `note = {overfull: skip}` or `references.ignore`. See
[References](./references.md#false-positives).

## A reviewer sent my PDF back with comments. What now?

Overfull does not read review comments. Use
[proofback](https://github.com/Amet13/proofback): it imports the annotated PDF
(or notes from an email or a Word file), maps each comment to the source, tracks
what you did and writes the response letter. With an agent, the
`respond-to-reviewers` skill uses proofback when it is installed. When the
changes are done, run `overfull check` again and `overfull diff --base <the
submitted commit>` for a PDF with the changes highlighted.

## Does Overfull say a reference is fake?

No. It reports what the indexes returned: verified, mismatch, not found,
unverifiable, or lookup failed. You decide what that means.

## What data leaves my machine?

Only what the reference lookups need: the identifiers (DOI, arXiv, PubMed or ACL
Anthology id) or the title, first author's surname and year of each cited
entry, and your `mailto` and API keys if you set them. Your sources, PDF and
log are never sent. Use `--offline` to send nothing. The browser check on the
website reads your files in the browser and never uploads them. Which service
receives what, for the command line and the browser check:
[What leaves your machine](./references.md#what-leaves-your-machine).

## Does Overfull use AI?

No. No model decides anything: the checks are log parsing, PDF analysis, index
lookups and fixed rules. The log, PDF and venue checks give the same report for
the same files; the reference verdicts depend on what the indexes answer, which
can change when an index is down or adds a work. It is designed to check work
that AI agents (or people) produced.

## Will a passing check get my paper accepted?

No. It means the document builds cleanly, its references exist, the PDF is
tagged, and it meets the rules you configured. Content, originality and fit for
the venue are up to you and the reviewers.

## Can I make check pass by ignoring a rule?

You can opt individual references out and choose which checks run. Agents are
told never to do this on their own. If a rule seems wrong, run
`overfull explain <rule>` and open an issue if you still disagree.

## How do I count only the main text toward the page limit?

Put `\label{overfull:main-end}` where the counted part ends and set
`venue.pageLimit.endLabel` to that label. See [Venues](./venues.md#page-limits).

## Which agents are supported?

Any agent that reads `AGENTS.md` or `CLAUDE.md`: Claude Code, Codex, Cursor,
GitHub Copilot, Gemini CLI (with a one-line setting) and others. See
[Working with an agent](./with-an-agent.md).

## What licence do the templates use?

MIT-0. You can use them for your thesis or paper without attribution or licence
notices.

## Are the messages available in other languages?

Not yet, and there is no plan to translate them in this project. Every problem
has a stable rule id (`overfull explain --list`), and the English text for each
rule lives in one place: the rule registry (`crates/overfull-cli/data/cli.json`) and
the build-error explanations (`crates/overfull-log`). The
JSON report (`--json`) carries the rule id with every message, so a translation
can be layered on top by id. A contribution that adds a translation layer this
way is welcome; open an issue first so the approach can be agreed.
