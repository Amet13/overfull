#!/usr/bin/env bash
# Commits the working-tree changes to a plain branch `automation/<name>` and opens (or
# updates) ONE issue that says the change is ready. It opens no pull request and starts no
# CI: a pull request or push made with GITHUB_TOKEN starts no push/pull_request run, so the
# required "CI passed" check would never report and the pull request could never merge.
# An agent (release manager / PR doctor, AGENTS.md) runs apply-automation.sh with its own
# credentials: that pushes the same commit as `claude/automation-<name>` and opens the
# pull request, so normal CI runs and automerge merges it. No secret is needed.
#
#   .github/scripts/automation-pr.sh <name> <title> <body file>
#
# AUTOMATION_NO_AUTOMERGE=1 asks apply-automation.sh to leave the pull request unlabelled
# (a person reads it first). Needs GH_TOKEN (contents: write, issues: write) and a checkout.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
branch="automation/$1"
title="$2"
body_file="$3"
issue_title="Automation change ready: $branch"
label="automation-change"

if git diff --quiet && [ -z "$(git ls-files --others --exclude-standard)" ]; then
  echo "No changes; closing the issue for $branch if one is open."
  : > "$body_file.empty"
  bash "$here/issue.sh" "$issue_title" "$body_file.empty" "$label" || true
  exit 0
fi

git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
git checkout -B "$branch"
git add -A
git commit -q -m "$title" -m "Opened by the $GITHUB_WORKFLOW workflow (run $GITHUB_RUN_ID)."
git push -q --force "https://x-access-token:${GH_TOKEN}@github.com/${GITHUB_REPOSITORY}.git" "HEAD:refs/heads/$branch"

issue_body="$(mktemp)"
{
  echo "<!-- automation-change: title=$title -->"
  [ "${AUTOMATION_NO_AUTOMERGE:-0}" = 1 ] && echo "<!-- automation-no-automerge -->"
  echo "The $GITHUB_WORKFLOW workflow (run $GITHUB_RUN_ID) pushed \`$branch\`. An agent opens the"
  echo "pull request with \`bash .github/scripts/apply-automation.sh\` (its own credentials, so CI"
  echo "runs); this issue closes when it does."
  echo
  cat "$body_file"
} > "$issue_body"
bash "$here/issue.sh" "$issue_title" "$issue_body" "$label"
echo "Branch $branch pushed; issue \"$issue_title\" asks an agent to open the pull request."
