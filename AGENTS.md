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

## Before you commit and push

Run what CI runs and push only when it passes; a red push costs free CI minutes.

```sh
pnpm install --frozen-lockfile
pnpm lint && pnpm build && pnpm typecheck && pnpm test:coverage && pnpm templates:check && pnpm venues:check
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Add or update Vitest tests for every behaviour change; never skip or loosen one. If you
change anything in `action/dist`, run `pnpm --filter overfull-action build` and commit it.
A template change must still build in the slim image: `bash scripts/e2e-templates.sh <image> out`.
Move `target/` away before `pnpm lint`. CI uses the newest stable clippy (prefer
`assert_eq!(x.len(), 0)`). After merging main, run the checks again.

## Style

Plain, short English in docs, messages and comments. Biome formats the code
(`pnpm fmt`). Biome also caps cognitive complexity in `packages/*/src` and
`action/src` (`maxAllowedComplexity` in `biome.json`): split a long function into
named steps instead of raising the cap, and lower the cap when you bring the
maximum down. `packages/core` must not use Node APIs; its typecheck enforces it. See `CONTRIBUTING.md` for the rest.

## CI minutes (free plan)

- Fix a red PR by pushing a fix; never re-run an unchanged commit or dispatch `ci.yml`
  for a `claude/*` PR (only a push-triggered run satisfies the required check). If a PR
  head has no such run (bot merge commit, "Update branch"), push a small real commit with
  your own credentials; never an empty one.
- Batch commits: every push starts a full run. Re-run only a job that failed for a runner
  or network reason, once (`rerun-failed-jobs`).
- Opening, labelling or readying a PR starts automerge by itself. If a green PR is not
  merged, read the "cannot be merged yet" issue or the automerge log and fix the cause.

## Code scanning alerts

Agents cannot read the code-scanning alerts API (the token gets 403). The `code-scanning-issue`
workflow mirrors every open alert into one issue titled "Open code-scanning alerts". Security
routines read that issue each run and fix every alert listed in code, never by dismissing it.

## Keeping PRs conflict-free

Do not bring a green PR up to date with `main`: it is not a required-up-to-date branch
(strict policy off), and a green PR that is behind merges as it is (squash). Never use
"Update branch", the update-branch API or any workflow step using `GITHUB_TOKEN` to merge
`main` into a branch: commits made with `GITHUB_TOKEN` start no push or pull_request run,
so the required `CI passed` check never reports and automerge stalls. Only on a real
conflict, merge `origin/main` locally (never rebase or force-push) and push with your own
git credentials, which starts a push run.

- On a conflict in generated files (`tests/golden/**`, `action/dist/**`, `pnpm-lock.yaml`,
  generated `CHANGELOG` blocks) take `main`'s version and regenerate it with its script.
- One open PR per role; claim the issue first; close a PR `main` has superseded with a
  one-line comment.
- Workflows never open PRs (a PR or push made with `GITHUB_TOKEN` starts no CI). They push a
  plain `automation/<name>` branch and keep one issue "Automation change ready:
  automation/<name>" (label `automation-change`). Every PR-doctor / release-manager run
  starts with `bash .github/scripts/apply-automation.sh`: it pushes that commit as
  `claude/automation-<name>` with your own credentials and opens the ready PR labelled
  `automerge`, so push CI runs and automerge merges it. No secret is needed.

## Shared files

These files are copies from the hub, [paper-pipeline](https://github.com/Amet13/paper-pipeline) (`shared/MANIFEST` lists them): `CODE_OF_CONDUCT.md`, `docs/repo-standards.md`, `.github/scripts/issue.sh`, `.github/scripts/label-dependabot.sh` and the site CSS `pipeline.shared.css`. Change them there and run `scripts/sync-shared.sh`, never here. The shared Rust code is the `pipeline-core` crate in the hub.
