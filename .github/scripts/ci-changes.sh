#!/usr/bin/env bash
# Which groups of CI jobs a commit needs, from the files it changes. Prints one
# `name=true|false` line per group (ci.yml writes them to the job outputs):
#
#   code    unit tests on macOS and Windows, and on Node 22 and 24
#   tex     the slim and check-only images, the templates and the Action in them
#   corpus  the corpus of build-log cases on TeX Live
#   rust    the Rust workspace and its differential fuzz
#   windows the Windows unit tests on pull requests (installer, packaging)
#   arm64   the arm64 images on pull requests (Dockerfile, Action)
#   site    the website build and its browser tests
#
#   .github/scripts/ci-changes.sh <event> <base> <head>
#
# <event> is the GitHub event name. For a pull request <base> and <head> are its base
# and head commits; for a push, the commit before the push and the pushed commit. A
# schedule or workflow_dispatch run, a push with no usable <base> (a new branch, a
# force push), an empty diff and any change to ci.yml or this script run everything.
# Lint, types and the Linux unit tests are not here: they run on every commit.
set -euo pipefail
event="$1"
base="${2:-}"
head="${3:-HEAD}"

all() {
  printf '%s\n' code=true tex=true corpus=true site=true rust=true windows=true arm64=true
  exit 0
}

# A manual or push run on a branch other than main (the automation starts ci that way) tests what
# the branch changes against main, not everything: a full run costs ten times as much.
if { [ "$event" = workflow_dispatch ] || [ "$event" = push ]; } && [ -n "${REF_NAME:-}" ] && [ "$REF_NAME" != main ]; then
  event=pull_request
  git fetch --quiet --no-tags origin main 2> /dev/null || true
  base="$(git merge-base origin/main "$head" 2> /dev/null || true)"
fi

case "$event" in pull_request | push) ;; *) all ;; esac
if [ -z "$base" ] || [ "$base" = 0000000000000000000000000000000000000000 ] ||
  ! git cat-file -e "$base^{commit}" 2> /dev/null; then
  all
fi
if [ "$event" = pull_request ]; then range="$base...$head"; else range="$base..$head"; fi
files="$(git diff --name-only "$range")"
[ -n "$files" ] || all
echo "$files" >&2
grep -qE '^\.github/(workflows/ci\.yml|scripts/ci-changes\.sh)$' <<< "$files" && all

# Files that the tools, packages and tests are built from.
deps='package\.json|pnpm-lock\.yaml|pnpm-workspace\.yaml|tsconfig[^/]*\.json|vitest\.config\.ts|biome\.json'
any() { grep -qE "$1" <<< "$files" && echo true || echo false; }

echo "code=$(any "^(packages/|action/|scripts/|bench/|evals/|templates/|skills/|shared/|venues/|corpus/|packaging/|install\.(sh|ps1)$|$deps$)")"
echo "tex=$(any "^(docker/|packages/|action/|templates/|skills/|shared/|venues/|scripts/e2e-templates\.sh$|action\.yml$|$deps$)")"
echo "corpus=$(any "^(corpus/|packages/core/src/log/|scripts/corpus\.mjs$|docker/Dockerfile$)")"
echo "rust=$(any "^(crates/|npm/|Cargo\.(toml|lock)$|packages/core/src/|scripts/[a-z-]*fuzz\.mjs$|tests/golden/|corpus/|venues/|rust-toolchain|\.cargo/)")"
echo "windows=$(any "^(install\.ps1$|scripts/test-install\.ps1$|scripts/build-standalone\.mjs$|packaging/)")"
echo "arm64=$(any "^(docker/|action/|action\.yml$)")"
echo "site=$(any "^(site/|docs/|packages/core/|bench/refs/results\.json$|evals/results/|README\.md$|$deps$)")"
