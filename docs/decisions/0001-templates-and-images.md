# 0001: Templates and TeX Live images

Status: **proposed** (2026-12-01). The maintainer accepts or changes it in the
pull request review. Nothing is removed or moved by this record.

## Context

The product promise is "the check you run on the paper you already have". The
repository also keeps parts that come from its start as a thesis template:

- Three templates in `templates/` (`thesis`, `paper`, `slides`). Each carries
  `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, the synced skills, a workflow and a Dev
  Container. CI builds each one and requires it to pass its own check.
- Three images from `docker/Dockerfile`: `ghcr.io/amet13/overfull:3` (all of TeX
  Live 2026), `:3-slim` and `:3-check` (no TeX Live).

No record said why each part stays. These are the numbers, collected on
2026-12-01, with the command that produced each.

### 1. Release downloads (last three releases)

`gh api "repos/Amet13/overfull/releases?per_page=3" --jq '.[] | .tag_name, (.assets[] | "\(.name) \(.download_count)")'`

| File | v3.2.0 | v3.1.2 | v3.1.1 |
| --- | --- | --- | --- |
| `overfull-linux-x64` and `.gz` | 1 + 1 | 1 + 3 | 2 + 1 |
| `overfull-darwin-arm64` and `.gz` | 1 + 1 | 1 + 1 | 1 + 1 |
| `overfull-win-x64.exe` and `.gz` | 1 + 1 | 1 + 1 | 1 + 1 |
| `overfull.cjs` | 1 | 1 | 1 |
| `thesis.pdf` | 1 | 4 | 2 |
| `paper.pdf` | 1 | 3 | 1 |
| `slides.pdf` | 1 | 3 | 1 |
| `SHA256SUMS` | 2 | 3 | 1 |

Every other file (the other executables, the attestations, `overfull.json`,
`overfull.rb`) has 1 or 2 downloads per release. Most counts of 1 are the
release's own checks (Homebrew, Scoop, `install.sh` tests). There is no
measurable outside use of any file, templates included.

### 2. CI time and failures (last 30 runs)

`gh api "repos/Amet13/overfull/actions/workflows/<file>/runs?per_page=30"` for
the runs (18–30 November 2026), and `gh api "repos/Amet13/overfull/actions/runs/<id>/jobs?per_page=100"`
for the jobs and steps of each ci run.

| Workflow or step | Runs | Failed | Time |
| --- | --- | --- | --- |
| `image.yml` (all of it) | 26 | 3 (all three: "wait for ci", not a build) | median 8 min, max 19 min |
| `ci.yml` (all of it) | 30 | 2 | median 5 min, max 12 min |
| ci step "Templates build and pass their own preflight in the slim image" | 27 | 0 (2 skipped) | mean 100 s |
| ci step "The paper template's arXiv build" | 27 | 0 (2 skipped) | mean 16 s |
| ci job "Full image, corpus" | 30 | 0 | mean 283 s |
| ci job "Image (full, arm64)" | 16 | 0 | mean 272 s |
| ci job "Image (slim, arm64)" | 16 | 0 | mean 74 s |
| ci job "Check-only image" / "Image (check, arm64)" | 30 / 16 | 0 | mean 46 s / 36 s |

The templates cost about two minutes of one job per CI run and never failed. The
full image costs two jobs of about 4.5 minutes each (amd64 and arm64) per run.
The jobs run in parallel, so the full image sets the length of a CI run.

### 3. Image sizes

Compressed layer sizes from the registry manifests
(`https://ghcr.io/v2/amet13/overfull/manifests/<tag>` with an anonymous pull
token, then the sum of `.layers[].size` of the platform's manifest):

| Tag | linux/amd64 | linux/arm64 |
| --- | --- | --- |
| `:3` | 2,749 MiB | 2,741 MiB |
| `:3-slim` | 709 MiB | 707 MiB |
| `:3-check` | 169 MiB | 168 MiB |

### 4. Public use of the templates

GitHub code search, `gh api -X GET search/code -f q='<query>'`:

| Query | Count | Repositories |
| --- | --- | --- |
| `filename:metadata.tex overfull` | 2 | this repository; one unrelated repository |
| `filename:overfull.yml profile` | 4 | this repository only |
| `"amet13/overfull@" path:.github/workflows` | 1 | this repository only |
| `"ghcr.io/amet13/overfull"` | 41 | this repository only |
| `x-overfull extension:bib` | 4 | this repository; one thesis repository |

Code search sees only public repositories on default branches, so these are
lower bounds. They still show no public project made from a template.

### 5. Issues and pull requests (last 12 months)

The repository started on 2026-09-07, so this covers its whole life.
`gh api -X GET search/issues -f q='repo:Amet13/overfull created:>=2025-12-01 <filter>'`
and `git log origin/main --since=2025-12-01 --no-merges` (each commit is a merged
pull request, squashed):

| What | Count |
| --- | --- |
| Issues | 22 (10 opened by the watchdog, 2 by sources-health) |
| Pull requests | 103 (67 from Dependabot) |
| Commits not from Dependabot | 318 |
| … that change template content (not only the synced agent files) | 34 |
| … that change only the synced agent files in `templates/` | 6 |
| … that change `docker/` or `image.yml` | 34 |
| … that change the checks (`packages/core/src/`) | 87 |
| Issues about a template | 0 |
| Issues about an image | 4, all "Automation failed: image" |

## Options

### Templates

**A: keep the three templates here.**

- `overfull init`: unchanged; the single-file CLI embeds the templates, so `init`
  works offline.
- `overfull build`, the Action: unchanged.
- Skills sync: `pnpm templates:sync` keeps writing three copies.
- CI time: unchanged (about 2 minutes per run).
- Existing users: no change.

**B: move the templates to a new repository; `overfull init <template>` fetches a
pinned release of it.**

- `overfull init`: needs the network, a pinned version and a checksum in the CLI,
  and a new failure path (offline, GitHub down). The single-file CLI gets smaller.
- `overfull build`, the Action: unchanged.
- Skills sync: crosses repositories. Each skill change needs a release of the
  template repository and a pin update here, or the copies drift.
- CI time: about 2 minutes less here; the other repository needs its own CI with
  the slim image.
- Existing users: a project made from a template is unaffected. Anyone who opens
  `templates/` in this repository needs a new link.

**C: keep `paper` and `thesis`, remove `slides`.**

- `overfull init`: `init slides` stops working; it should print where the last
  version is (the v3 tag) for the rest of 3.x.
- `overfull build`, the Action: unchanged.
- Skills sync: two copies instead of three.
- CI time: about a third of the template step (about 30 s per run).
- Existing users: slide projects keep working; they only lose updates. `slides`
  is the one template that cannot pass the accessibility check (Beamer cannot be
  tagged yet), so it is the template that contradicts the product's own rules.

### Images

**A: keep the three tags.**

- `overfull init --here`: the Makefile and workflow it writes keep using `:3`.
- `overfull build`: unchanged (`:3-slim` by default, `build.image` to change it).
- The Action: unchanged.
- CI time: unchanged; the full image builds take about 4.5 minutes per
  architecture and set the length of a CI run.
- Existing users: no change.

**B: keep `:3-check` and `:3-slim`; stop the full `:3` tag.**

- `overfull init --here`: must change. `LATEXMK_IMAGE` in
  `packages/cli/src/adopt.ts` is `:3` because the generated Makefile and workflow
  run plain `latexmk`, which installs nothing. They would have to run
  `overfull build` (which installs absent packages on demand in `:3-slim`) instead.
- `overfull build`: no change by default. A project that sets
  `build.image: ghcr.io/amet13/overfull:3` keeps the last published `:3` image.
- The Action and its guide: `docs/guide/action.md`, `install.md` and `config.md`
  name `:3` as the image that builds; they would name `:3-slim`.
- CI time: two image jobs of about 4.5 minutes leave every CI run, and about
  2.7 GiB per architecture leaves the registry for each version. The corpus job
  ("Full image, corpus") runs on the full image today and would need the slim
  image with on-demand installs, or its own TeX Live setup.
- Existing users: a build that needs a package outside the slim set needs the
  network on its first run. A document that must build offline loses its image.
  Removing a documented tag inside 3.x breaks `docker pull` for anyone who pinned
  it, so the change belongs in v4.

## Decision

Proposed:

- **Templates: C.** Keep `paper` and `thesis`, remove `slides`. Nothing measured
  shows that any template is used in public, but `paper` and `thesis` are what
  `init` offers to a new author and cost little CI time. `slides` is the one part
  that fails the project's own accessibility rule. B costs offline `init` and a
  second release process for a saving of two minutes per CI run; revisit B only
  if the templates start to change more often than the checks.
- **Images: B, in v4.** Stop the full `:3` tag at the next major version. It is
  the largest artifact (2.7 GiB per architecture), the slowest CI job, and the
  slim image already installs absent packages on demand. Keep publishing `:3`
  through 3.x.

## Consequences

When the maintainer accepts this record, open one issue for each of these, with
requirements and acceptance criteria:

1. Remove `templates/slides`; make `overfull init slides` print where the last
   version is; drop `slides.pdf` from releases; update `README.md`, the guide and
   `scripts/sync-templates.mjs`.
2. Make `overfull init --here` write a Makefile and workflow that run
   `overfull build` in `:3-slim` instead of plain `latexmk` in `:3`.
3. Move the corpus job in `ci.yml` to the slim image, or to a TeX Live set up for
   that job only.
4. For v4: stop building and publishing `:3`; announce it in the 3.x changelog and
   in `docs/guide/install.md` one release before.
5. Record the same numbers again after three monthly usage runs
   (`metrics/usage.json`) and reopen this record if they change the picture.
