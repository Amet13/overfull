---
name: pipeline
description: Run the paper-pipeline tools in order (paperlock, overfull, proofback, and the shipout packer while it lasts) and read their findings. Use when the author asks to get a paper ready for submission or camera-ready, or asks which tool to run.
---

# Run the paper pipeline

Three small, offline tools cover a paper from experiment to camera-ready, plus
the `shipout` packer from the paper-pipeline hub, which is folding into
`overfull pack`. Each works alone. Run only the ones the project has installed, in this order:

| Step | Tool | Job | When |
| ---- | ---- | --- | ---- |
| 1 | `paperlock` | Paper numbers match the result files | After each new experiment run |
| 2 | `overfull` | Build, references, anonymity, page limit, venue rules | Before every submission |
| 3 | `proofback` | Reviewer comments tied to source edits | Rebuttal week |
| 4 | `shipout` (hub; becoming `overfull pack`) | Flatten, strip, check anonymity, pack for arXiv or camera-ready | Last, before upload |

Check what is installed with `command -v paperlock overfull proofback shipout`.
Skip a missing tool and say so; do not install anything the author did not ask
for. The author submits and uploads. You never do.

## Steps

1. Run `paperlock check --json` if the project has a `paperlock.yml`. A finding
   means a number in the text differs from the result file. Fix the text or
   regenerate the macros; never edit the result files to make it pass.
2. Run `overfull build` then `overfull check --json`. Fix errors first. See the
   `fix-build`, `fit-page-limit` and `make-accessible` skills for common ones.
3. After reviews arrive, use `respond-to-reviewers` (proofback). Rerun step 2.
4. Run `shipout check --json` (and `shipout pack` for arXiv, with the
   `prepare-arxiv` skill) only on a build that step 2 passes.

## Reading findings

Every tool prints `file:line  rule-id  message` and, with `--json`, a list of
findings with the same fields: `tool`, `rule`, `severity`, `file`, `line`,
`message`, a fix hint and a docs URL. Exit code 0 means clean and 1 means
findings at the failing severity. Any other code means the tool could not do
its job (usage error or internal failure); treat it as a setup problem, not a
paper problem, and read the message.

- Fix `error` before `warning`. Quote the `rule` id when you report.
- `overfull explain <rule-id>` says what a rule means and how to fix it.
- A finding marked unknown means the tool could not decide (for example no
  network for a reference lookup). Report it; do not guess.

## Done

- Each installed tool ran on the current files and exits 0, or the remaining
  findings are listed for the author with their rule ids.
- You said which tools were missing or skipped.
- Nothing private (reviews, notes, agent files) is in anything the author will
  upload.

## Pitfalls

- Do not run a later step on output of an earlier step that failed.
- Do not switch `overfull.yml` profiles or silence a rule to get green; ask.
- Do not call a tool's network features unless the project config allows them.
