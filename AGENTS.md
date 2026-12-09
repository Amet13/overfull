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

- Do not re-run or dispatch `ci`/`Rust` to "kick" automerge. Opening or pushing the PR
  runs CI once; the automerge workflow merges when it finishes. A re-run of an unchanged
  commit never helps and costs the same as the first run.
- If a PR passed CI but is not merged, read the "cannot be merged yet" issue or the
  automerge run log. A base-branch policy block needs Amet; leave it and move on.
- Re-run only a job that failed for a runner or network reason, once, and only that job
  (`rerun-failed-jobs`).
- Don't push several commits in a row; batch them, each push starts a full run.
