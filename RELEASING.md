# Releasing Overfull

Releases are planned, gated and published by agents and workflows. No person
approves one. This page is the whole process: the cadence, each release's goal,
the checklists, the gates and who runs what.

## Release types

| Type | Cadence | Goal of the release | Version rule |
| --- | --- | --- | --- |
| Patch | Mondays, when the last release is at least 7 days old and shipped files changed | Fixes, dependency and TeX Live updates, venue rule updates, no new feature | `[Unreleased]` has no `### Added` entries |
| Minor | Mondays, when the last release is at least 14 days old | The next slice of the roadmap: one sentence naming the new checks, commands or options | `[Unreleased]` has `### Added` entries; the v4 contract takes additions only |
| Hotfix | Any day, at once | Repair a regression, a wrong result or a security problem in the latest release | Patch bump; skips the wait, not the gates |
| Major | When the milestone `vN+1` has no open issue; at most one a quarter | A breaking change that cannot wait: the contract change, the removals and the migration path | Breaking entries in `### Removed` or `### Changed`; released as `N.0.0` after a release candidate |

`autorelease.yml` proposes patch and minor releases (`release-notes.mjs` picks the
level from the CHANGELOG). A major or a hotfix is started by the release-readiness
agent with `autorelease.yml` and the version it names.

## Each release has a goal and a tracking issue

The release-readiness routine (Agent 7) opens the issue "Release vX.Y.Z: <goal>"
as soon as `[Unreleased]` has entries, and keeps it current. The goal is one
sentence taken from the CHANGELOG. The issue holds the two checklists below with
their results, the proposed version and the draft notes. It is closed when the
release is published.

## Entry checklist (before the release pull request)

- [ ] `main` is green: ci, codeql, pages, image and the differential fuzz on the head commit.
- [ ] `[Unreleased]` covers every user-visible change since the last tag, in the right subsection.
- [ ] Docs, the JSON Schema, the venues guide and `docs/interop.md` match the behaviour.
- [ ] The version level follows semver from the CHANGELOG (additions only for patch and minor).
- [ ] `packages/cli/test/contract-v4.test.ts` passes without editing `contract-v4.json`.
- [ ] No open issue labelled `release-blocker`; no open `claude/*` pull request marked as part of this release.
- [ ] Dependencies: no open advisory, no open green Dependabot pull request that automerge skipped.
- [ ] Hotfix: the cause is named in the issue and a test fails without the fix.
- [ ] Major only: the deprecation was announced in an earlier minor, a migration guide is in `docs/`, and `X.0.0-rc.1` has been out for 7 days.

## Gates (all required, none skippable)

1. Pull request ci passed (lint, types, unit tests with coverage, templates, venues).
2. The full ci on `main` passed on the release commit, macOS included (the weekly run or a manual run).
3. CodeQL has no new alert on `main`.
4. Contract tests: the goldens, the CLI goldens and the JSON Schema validation.
5. `release.yml` dry run for a minor or major release builds every asset.
6. `release.yml` itself checks that ci passed on the commit and that the tag is free.
7. Images exist for the commit (`image.yml`) and carry provenance.

## Exit checklist (after publishing)

- [ ] `release.yml` finished green: tag, GitHub release, executables (built from `crates/overfull-cli`), `overfull-node.tgz`, template PDFs, `SHA256SUMS`, provenance, both images, major tag moved.
- [ ] A smoke test of the published files passed: `docker run ghcr.io/amet13/overfull:X.Y.Z --version`, and `install.sh` from the release installs a binary whose `--version` is X.Y.Z (the same for `overfull-node.tgz`: `OVERFULL_RUST_BIN` aside, `node npm/bin/overfull.js --version` from the unpacked tarball).
- [ ] The package-manifests pull request (Homebrew, Scoop, Nix, MCP Registry) is merged.
- [ ] The release notes match the CHANGELOG section.
- [ ] The tracking issue is closed with a link to the release.
- [ ] 24 hours later: no new "Automation failed" issue and no report of a regression. If there is one, cut a hotfix.

## Who runs what

- **Weekly, Monday 06:53 UTC:** `autorelease.yml` (propose) opens "Release vX.Y.Z" when the cadence and the entry checks allow it. `automerge.yml` merges it once ci passes.
- **Daily 07:29 UTC:** `autorelease.yml` (publish) starts `release.yml` for a version that has no tag yet and has green ci. The agent that notices a failed or cancelled release job fixes the cause and starts the run again.
- **Release-readiness routine (Agent 7):** keeps the tracking issue, decides hotfix and major releases, and when the checklist is a GO and `main` is green, cuts the release itself. It never waits for an approval.
- **Watchdog:** opens "Automation failed: release" and closes it on the next success.

## Rules for agents

- Follow semver from the CHANGELOG. Never edit `contract-v4.json` to pass.
- Fix a failed release job yourself. Re-run only the failed job, once, for a runner or network reason; a code failure needs a fix pull request.
- Never skip a gate or a checklist item to ship. If a gate cannot pass, fix the cause or leave the release for the next Monday.
- Never tag by hand while a release run is in progress; never delete or move a published `vX.Y.Z` tag. Fix forward with a patch.
- Keep the CI-cost rules: pull request checks run on Linux only, and no run is re-run or dispatched to force a merge.
- Settings the workflows cannot change: the `release` environment must have no required reviewers, otherwise a release waits for a person.
