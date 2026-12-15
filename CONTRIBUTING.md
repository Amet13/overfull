# Contributing

Thanks for helping. Overfull is maintained by one person, so small, focused
pull requests with tests get merged fastest.

## Setup

```bash
pnpm install
pnpm build
pnpm test
```

You need Node 22 or newer (CI runs 22, 24 and 26) and pnpm 12 (`corepack enable` or
`npm install -g pnpm@12`). Docker is needed for anything that
compiles LaTeX (corpus, templates, end-to-end tests).

No local toolchain? Open the repository in a dev container (VS Code "Reopen in
Container", or GitHub Codespaces); it installs, builds and is ready for `pnpm test`.

## Where things live

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). In short: checks live in
`packages/core`, the command line in `packages/cli`, templates in `templates/`,
agent skills in `skills/`, the website in `site/`.

## The most useful contribution: a corpus case

If Overfull did not recognize a LaTeX error, or explained it badly:

1. Add `corpus/<short-id>/main.tex` that reproduces it with as little code as possible.
2. Add `corpus/<short-id>/case.json` with the engine and the rule you expect.
3. Run `pnpm corpus:capture <short-id>` (needs Docker) to record the real log.
4. Add or improve the rule in `packages/core/src/log/`, then `pnpm test`.

CI recompiles every case on the pinned TeX Live, so rules stay correct when
TeX Live changes.

## Changing a template or a skill

Edit `skills/` or `shared/agents/`, never the copies inside `templates/*/.agents`.
Then run `pnpm templates:sync`. CI fails if templates drift.

## Adding a venue

A venue profile is one YAML file in `venues/`, named `<id>.yml` (for example
`venues/neurips-2027.yml`). Format and field list: [venues/README.md](venues/README.md).

1. Open the venue's official call for papers or author kit. Copy each value from
   there: page limit and what it counts, paper size, anonymity, AI-use disclosure,
   style file names. Leave a field out if you cannot confirm it; a wrong value is
   worse than none.
2. Put the official page URLs under `source` and the day you read them under
   `checkedOn` (`YYYY-MM-DD`). Both are required. Add `sha256` for a style file
   only if you computed it from the official kit (`sha256sum neurips_2027.sty`),
   and `kit` with the URL of that official download (the `.zip`, or the file
   itself), so `scripts/venues-kits.mjs` can keep the hash current.
3. Run `node scripts/build-venues.mjs`. It validates every file and rewrites
   `packages/core/src/venue/venues.generated.ts`; commit that file. Never edit it by hand.
4. Try it on a real paper: `profile: <id>` in `overfull.yml`, then `overfull check`.
5. Add a test in `packages/core/test/` if the profile needs behaviour that is not
   data. Run `pnpm venues:check` and `pnpm test`.
6. Store the text of the pages you read: `node scripts/venues-watch.mjs --accept <id>`
   (it updates `venues/.fingerprints.json`). The monthly watch then shows you only
   what changed on those pages since.

CI runs `pnpm venues:check`. Profiles older than 14 months show a "may be out of
date" note: re-read the pages and update `checkedOn`. Or open a "New venue profile"
issue with the URLs.

## Checks before you push

```bash
pnpm lint            # Biome, markdownlint, portable file names
pnpm build
pnpm typecheck
pnpm test
pnpm templates:check
pnpm venues:check
```

If you changed `site/` or `docs/` (the guide is built into the website), also run
the site checks:

```bash
pnpm --filter site check && pnpm --filter site build
```

If you changed `action/src` or anything it bundles, rebuild the Action and
commit `action/dist`: `pnpm --filter overfull-action build` (CI checks it).

`make help` lists the Docker tasks (`make image`, `make corpus`, `make e2e`).
Two tests are skipped unless asked for: the Docker end-to-end test
(`OVERFULL_E2E=1 pnpm test packages/cli/test/e2e.test.ts`, uses `$OVERFULL_IMAGE` or
`overfull:dev`) and the live reference test (`OVERFULL_LIVE=1 pnpm test
packages/core/test/refs.live.test.ts`, needs network).

## Releases

Maintainers only; releases are automatic. See [RELEASING.md](RELEASING.md) and [MAINTAINING.md](MAINTAINING.md).

## Code of conduct

See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
