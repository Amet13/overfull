# AGENTS.md

Instructions for agents working on the Overfull repository itself. The
`AGENTS.md` that paper and thesis projects get is `shared/agents/AGENTS.md`.

## Layout

- `packages/core`: the checks (log, PDF, references, venue rules).
- `packages/cli`: the `overfull` command; `action/`: the GitHub Action.
- `templates/`: the thesis and paper templates.
- `skills/` and `shared/agents/`: the agent skills and agent files that are
  copied into every template. Edit them there, never the copies in
  `templates/*/.agents/`, `templates/*/AGENTS.md` or the other synced files.
  Then run `pnpm templates:sync` and commit the copies.
- `venues/`: venue profiles; `node scripts/build-venues.mjs` regenerates
  `packages/core/src/venue/venues.generated.ts` (never edit it by hand).
- `docs/guide/`: the user documentation; `CHANGELOG.md`: add a line under
  `## [Unreleased]` for every user-visible change.
- Releases need no approval: `RELEASING.md` is the process (cadence, goals, checklists, gates). When its
  entry checklist is a GO and `main` is green, release; fix failed release jobs yourself.

## Before you commit

```sh
pnpm lint && pnpm typecheck && pnpm test:coverage && pnpm templates:check && pnpm venues:check
```

Add or update tests (Vitest, next to the existing ones) for every behaviour
change. Never skip or loosen a test to get green. If you change anything that
ships in `action/dist`, run `pnpm --filter overfull-action build` and commit it.

A template change must still build in the slim image and pass its own check
(veraPDF included): `bash scripts/e2e-templates.sh <image> out` with Docker.

## Style

Plain, short English in docs, messages and comments. Biome formats the code
(`pnpm fmt`). Biome also caps cognitive complexity in `packages/*/src` and
`action/src` (`maxAllowedComplexity` in `biome.json`): split a long function into
named steps instead of raising the cap, and lower the cap when you bring the
maximum down. `packages/core` must not use Node APIs; its typecheck enforces it. See `CONTRIBUTING.md` for the rest.

## CI minutes (free plan: keep them low)

- Opening, labelling or readying a PR now starts automerge by itself (pull_request event),
  and every finished `ci`/`codeql` run starts it too; nothing needs a re-run to "kick" it.
- A PR that is red must be fixed by pushing a fix (the push runs CI once). Never re-run an
  unchanged commit. If a PR head has no push/`pull_request` CI run (for example the head is a `web-flow`/bot merge commit from "Update branch" or automerge), push a real commit with your own credentials: rebase the `claude/*` branch onto main and `git push --force-with-lease`, or add a small genuine commit (a CHANGELOG line); never an empty commit. A push run satisfies the required check; a dispatched run does not, so never dispatch `ci.yml` for a `claude/*` PR and never use "Update branch".
- If a PR passed CI but is not merged, read the "cannot be merged yet" issue or the
  automerge run log and fix the cause (conflict: merge main into the branch; behind: the
  automation does it).
- Re-run only a job that failed for a runner or network reason, once, and only that job
  (`rerun-failed-jobs`).
- Don't push several commits in a row; batch them, each push starts a full run.

## Code scanning alerts

Agents cannot read the code-scanning alerts API (the token gets 403). The `code-scanning-issue`
workflow mirrors every open alert into one issue titled "Open code-scanning alerts". Security
routines read that issue each run and fix every alert listed in code, never by dismissing it.

## Keeping PRs conflict-free

Many scheduled agents work in parallel, so PRs collide on a few shared files. Before
starting new work, list your open `claude/*` PRs (`gh api repos/Amet13/overfull/pulls`)
and bring each one up to date with `main` (merge `origin/main`, never rebase or force-push);
a PR that is still conflicted gets fixed first, new work waits.

- Never hand-merge generated files. On a conflict in `tests/golden/**`, `action/dist/**`,
  `pnpm-lock.yaml` or a generated `CHANGELOG` block, take `main`'s version
  (`git checkout --theirs <file>`) and regenerate it with its script
  (`node scripts/checks-fuzz.mjs --capture`, `pnpm --filter overfull-action build`,
  `pnpm install`). Commit the regenerated result.
- Run that merge right before the final push too, so the PR is current when CI starts.
- Keep one open PR per role, and claim the issue first; do not start a slice that another
  open `claude/*` PR already touches.
- Close a PR that `main` has superseded, with a one-line comment saying which PR replaced it.
- A pull request opened by a workflow with GITHUB_TOKEN (`automation/*`: package manifests, recordings, release) gets only a dispatched CI run, and the ruleset's required "CI passed" stays "expected" for it, so it can never merge. When the issue "Automation pull request #N cannot be merged yet" is open, push the same commit on a `claude/*` branch, open a ready PR labelled `automerge` (a push-triggered run satisfies the check), then close the automation PR and the issue.

## Before every push

Run the same lint, format and type checks CI runs, locally, and push only when they all pass. A push that goes red costs free CI minutes and holds up the merge queue. Never push a fix you did not run.

```sh
pnpm install --frozen-lockfile
pnpm lint            # biome, markdownlint, portable paths
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Move or delete `target/` before `pnpm lint`, or biome lints build output. `pnpm typecheck` needs `pnpm build` first. CI uses the newest stable clippy: prefer `assert_eq!(x.len(), 0)` over `assert!(x.is_empty())`. After merging main into a branch, run the checks again before pushing the merge.
