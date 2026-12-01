#!/usr/bin/env bash
# Keeps a pull request that adds a pre-release version to pnpm-lock.yaml out of the
# automatic merge: removes its `automerge` label, leaves one comment that names the
# versions, and exits 3. Exits 0 when the pull request adds none (or does not change
# pnpm-lock.yaml). Any other failure exits non-zero too, so the caller does not merge.
#
#   .github/scripts/prerelease-guard.sh <pull request number>
#
# Compares pnpm-lock.yaml at the merge base with main and at the pull request's head,
# read through the API (no code from the pull request runs), with
# scripts/lockfile-prereleases.mjs. Needs GH_TOKEN (contents: read, pull-requests: write)
# and GH_REPO; node and git on PATH.
set -euo pipefail
pr="$1"
here="$(cd "$(dirname "$0")" && pwd)"
finder="${PRERELEASE_FINDER:-$here/../../scripts/lockfile-prereleases.mjs}"

files="$(gh api "repos/$GH_REPO/pulls/$pr/files?per_page=100" --paginate --jq '.[].filename')"
if ! grep -qx 'pnpm-lock.yaml' <<< "$files"; then
  exit 0
fi

head="$(gh api "repos/$GH_REPO/pulls/$pr" --jq .head.sha)"
base="$(gh api "repos/$GH_REPO/compare/main...$head" --jq .merge_base_commit.sha)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/a" "$work/b"
gh api -H "Accept: application/vnd.github.raw" "repos/$GH_REPO/contents/pnpm-lock.yaml?ref=$base" > "$work/a/pnpm-lock.yaml"
gh api -H "Accept: application/vnd.github.raw" "repos/$GH_REPO/contents/pnpm-lock.yaml?ref=$head" > "$work/b/pnpm-lock.yaml"
# git diff --no-index exits 1 when the files differ.
(cd "$work" && git diff --no-index --no-color a/pnpm-lock.yaml b/pnpm-lock.yaml) > "$work/lock.diff" || true
found="$(node "$finder" "$work/lock.diff")"
if [ -z "$found" ]; then
  exit 0
fi

echo "Pull request #$pr adds pre-release versions to pnpm-lock.yaml:"
echo "$found"
gh pr edit "$pr" --remove-label automerge > /dev/null || true
marker='<!-- overfull:prerelease-guard -->'
already="$(MARKER="$marker" gh api "repos/$GH_REPO/issues/$pr/comments?per_page=100" --paginate \
  --jq '[.[] | select(.body | contains(env.MARKER))] | length' | awk '{ s += $1 } END { print s + 0 }')"
if [ "$already" -eq 0 ]; then
  body="$(mktemp)"
  {
    echo "$marker"
    echo "This pull request adds pre-release versions to \`pnpm-lock.yaml\`, so it is not merged"
    echo "automatically (the \`automerge\` label was removed):"
    echo
    sed 's/^/- `/; s/$/`/' <<< "$found"
    echo
    echo "A pre-release broke main once (issue 127). Pin a stable version (an update of the"
    echo "parent package, or an override in \`pnpm-workspace.yaml\`), or merge by hand after a look."
  } > "$body"
  gh pr comment "$pr" --body-file "$body" > /dev/null
fi
exit 3
