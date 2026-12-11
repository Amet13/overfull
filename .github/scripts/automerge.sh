#!/usr/bin/env bash
# Merges the open same-repository pull request for <branch> labelled `automerge` when its
# head is <sha>, every check run on <sha> passed and the branch is not behind main, then
# starts on main what the merge would have started (a merge made with GITHUB_TOKEN starts
# no workflows by itself): ci, codeql and regenerate always, image and pages when a
# changed file matches their push path filters.
#
# A branch behind main was tested without main's newest commits, so it is not merged:
# main is merged into it and ci starts again on it (that run merges it when it passes).
#
# A pull request that adds a pre-release version to pnpm-lock.yaml is not merged:
# prerelease-guard.sh removes its label and comments with the versions.
#
# Only pull requests opened by the repository owner, the repository's own workflows
# (GitHub Actions) or Dependabot are merged; anyone else's is left for a person, even
# with the label (adding a label needs triage access, so this matters only for people
# given access to the repository).
#
#   .github/scripts/automerge.sh <branch> <sha> [check suite to ignore]
#
# The third argument is the calling run's own check suite: its jobs are still running
# while it asks, and the caller has already checked them. AUTOMERGE_WAIT (seconds,
# default 0) waits that long for checks still running (codeql started next to ci).
# Needs GH_TOKEN (contents: write, pull-requests: write, actions: write, checks: read,
# issues: write) and GH_REPO; reads the workflows' path filters from .github/workflows,
# and needs node and scripts/lockfile-prereleases.mjs for the pre-release check.
set -euo pipefail
branch="$1"
sha="$2"
ignore_suite="${3:-0}"
wait="${AUTOMERGE_WAIT:-0}"
here="$(cd "$(dirname "$0")" && pwd)"
workflows="${WORKFLOWS_DIR:-$here/../workflows}"

owner="${GH_REPO%%/*}"
# gh names apps "app/<slug>"; the REST form "<slug>[bot]" is accepted too.
pr="$(SHA="$sha" OWNER="$owner" gh pr list --head "$branch" --state open \
  --json number,headRefOid,labels,isCrossRepository,author \
  --jq '[.[] | select(.isCrossRepository == false and .headRefOid == env.SHA
      and any(.labels[]; .name == "automerge")
      and (.author.login | IN(env.OWNER, "app/github-actions", "github-actions[bot]",
        "app/dependabot", "dependabot[bot]")))][0].number // empty')"
if [ -z "$pr" ]; then
  echo "No open same-repository PR labelled automerge at $sha opened by $owner, GitHub Actions or Dependabot."
  exit 0
fi

# The checks that decide a merge run the branch's own workflow files, and the label can be
# put on by anyone who can write to the repository (a workflow on any branch can open a pull
# request as the GitHub Actions bot and label it). So whoever opened it, a pull request that
# changes .github/ (workflows, these scripts), the pre-release guard or supply-chain
# settings is never merged here: a person merges it. Only Dependabot's pull requests, which
# GitHub itself authors, may bump action pins. Fails closed when the files cannot be read.
author="$(gh pr list --head "$branch" --state open --json number,author \
  --jq ".[] | select(.number == $pr) | .author.login")" || author=""
# A rename lists both paths (the old one may be protected); the API stops at 3000 files.
pr_files="$(gh api "repos/$GH_REPO/pulls/$pr/files" --paginate --jq '.[] | .filename, (.previous_filename // empty)')" || pr_files=""
if [ -z "$pr_files" ] || [ "$(wc -l <<< "$pr_files")" -ge 2900 ]; then
  echo "Not merging #$pr: its changed files could not be read."
  exit 0
fi
# shellcheck source=protected-files.sh
. "$here/protected-files.sh"
dependabot=false
case "$author" in app/dependabot | dependabot\[bot\]) only_dependabot_commits "$pr" && dependabot=true ;; esac
case "$dependabot" in
  true) ;;
  *)
    if grep -qE "$PROTECTED_ALL" <<< "$pr_files" ||
      { [ "$author" = "$owner" ] && grep -qE "$PROTECTED_AGENT" <<< "$pr_files"; } ||
      pnpm_trust_changed "$pr" "$sha" "$pr_files"; then
      echo "Not merging #$pr: it changes .github/ or supply-chain settings; a person merges it."
      exit 0
    fi
    ;;
esac

# A push made with GITHUB_TOKEN (an agent's, update-branch) starts no workflow, so a head
# commit can have no ci.yml run at all and would wait forever. Dispatch one (a dispatch
# made with GITHUB_TOKEN is allowed); the run's own automerge step merges when it passes.
#
# Not for the owner's claude/* branches: a ci run made by dispatch does not satisfy the
# ruleset's required "CI passed" check on their heads ("expected", the merge is refused),
# only a run started by a push of a person's token does. Those are left alone here: the PR
# doctor pushes them (update-branch with the owner's token) and the push run merges them.
runs="$(gh run list --workflow ci.yml --commit "$sha" --limit 1 --json databaseId --jq length)"
if [ "$runs" = "0" ]; then
  case "$branch" in claude/*) echo "#$pr has no ci.yml run at $sha; the PR doctor starts it with a push."; exit 0 ;; esac
  gh workflow run ci.yml --ref "$branch"
  echo "#$pr has no ci.yml run at $sha (pushed with a token that starts no workflows): started one."
  exit 0
fi

waited=0
while :; do
  # "failed <name>" or "pending <name>" for every check run that has not passed.
  checks="$(gh api "repos/$GH_REPO/commits/$sha/check-runs?per_page=100" --paginate \
    --jq ".check_runs[] | \"seen\", (select(.check_suite.id != $ignore_suite) |
      if .status != \"completed\" then \"pending \" + .name
      elif (.conclusion as \$c | [\"success\",\"skipped\",\"neutral\"] | index(\$c)) then empty
      else \"failed \" + .name end)")"
  if ! grep -q '^seen$' <<< "$checks"; then
    echo "Not merging #$pr yet: no check has started on $sha."
    exit 0
  fi
  checks="$(grep -v '^seen$' <<< "$checks" || true)"
  if grep -q '^failed ' <<< "$checks"; then
    echo "Not merging #$pr; failed:"
    sed -n 's/^failed //p' <<< "$checks"
    exit 0
  fi
  [ -n "$checks" ] || break
  if [ "$waited" -ge "$wait" ]; then
    echo "Not merging #$pr yet; waiting for:"
    sed -n 's/^pending //p' <<< "$checks"
    exit 0
  fi
  sleep 30
  waited=$((waited + 30))
done

if ! bash "$here/prerelease-guard.sh" "$pr"; then
  echo "Not merging #$pr: it adds a pre-release version to pnpm-lock.yaml, or that could not be checked."
  exit 0
fi

behind_title="Automation pull request #$pr is behind main"
behind="$(gh api "repos/$GH_REPO/compare/main...$sha" --jq .behind_by)"
# main is not a required-up-to-date branch (strict policy off), and updating a claude/*
# branch with GITHUB_TOKEN would only give it a dispatch-started ci that cannot merge it:
# merge it as it is; GitHub refuses a real conflict and the issue below says so.
case "$branch" in claude/*) behind=0 ;; esac
if [ "$behind" -gt 0 ]; then
  if gh api -X PUT "repos/$GH_REPO/pulls/$pr/update-branch" -f expected_head_sha="$sha" > /dev/null; then
    gh workflow run ci.yml --ref "$branch"
    echo "#$pr is $behind commit(s) behind main: merged main into $branch and started ci on it; that run merges it."
    exit 0
  fi
  # GITHUB_TOKEN cannot write a merge that changes workflow files, for one.
  body="$(mktemp)"
  {
    echo "Pull request #$pr passed CI but is $behind commit(s) behind main, and the automation"
    echo "could not merge main into \`$branch\`. Press \"Update branch\" on the pull request (CI"
    echo "then runs again and the pull request merges itself), or close it."
    echo
    echo "This issue closes itself when the pull request is merged."
  } > "$body"
  bash "$here/issue.sh" "$behind_title" "$body"
  exit 0
fi

# Does a push of these files start <workflow>? Yes when it has no push path filter (or one
# this cannot read), or when a file matches one of its paths. "**" is read as "*", which
# can only start a workflow more often than GitHub would, never less.
paths_of() {
  [ -f "$1" ] || return 0
  awk '
    /^"?on"?:/ { on = 1; next }
    on && /^[^ #]/ { on = 0 }
    on && /^  push:/ { push = 1; next }
    push && /^  [^ #]/ { push = 0 }
    push && /^    paths:/ { paths = 1; next }
    paths && /^      - / { sub(/^      - /, ""); sub(/[ ]+#.*$/, ""); print; next }
    paths && /^    [^ #]/ { paths = 0 }
  ' "$1" | tr -d "\"'"
}
starts() {
  local patterns pattern file
  patterns="$(paths_of "$workflows/$1")"
  [ -n "$patterns" ] && [ -n "$files" ] || return 0
  while IFS= read -r file; do
    while IFS= read -r pattern; do
      case "$pattern" in "!"*) return 0 ;; esac
      # shellcheck disable=SC2254 # the pattern is a glob on purpose
      case "$file" in ${pattern//\*\*/*}) return 0 ;; esac
    done <<< "$patterns"
  done <<< "$files"
  return 1
}

# The files the squash commit will change; when they cannot be read, everything starts.
files="$(gh api "repos/$GH_REPO/pulls/$pr/files?per_page=100" --paginate --jq '.[].filename')" || files=""

# A pull request the rules do not let through yet (a ruleset requirement, say) is reported
# in an issue, not as a red job: the pull request still shows what is missing, and the issue
# closes itself when it is merged.
blocked_title="Automation pull request #$pr cannot be merged yet"
if ! out="$(gh pr merge "$pr" --squash --delete-branch --match-head-commit "$sha" 2>&1)"; then
  echo "$out"
  if [ "$(gh pr view "$pr" --json state --jq .state)" = "MERGED" ]; then
    echo "#$pr was merged meanwhile."
  elif grep -qi 'not mergeable\|merge commit cannot be cleanly\|base branch policy\|required' <<< "$out"; then
    body="$(mktemp)"
    {
      echo "Pull request #$pr passed CI but GitHub will not merge it yet:"
      echo
      echo '```'
      echo "$out"
      echo '```'
      echo
      echo "Look at the pull request for what is missing (an approval, a conflict, a required"
      echo "check) and merge it by hand. This issue closes itself when the pull request is merged."
    } > "$body"
    bash "$here/issue.sh" "$blocked_title" "$body"
    exit 0
  else
    exit 1
  fi
fi
empty="$(mktemp)"
: > "$empty"
bash "$here/issue.sh" "$behind_title" "$empty" > /dev/null || true
bash "$here/issue.sh" "$blocked_title" "$empty" > /dev/null || true
started=()
for w in ci.yml codeql.yml regenerate.yml image.yml pages.yml; do
  if starts "$w"; then
    gh workflow run "$w" --ref main
    started+=("${w%.yml}")
  fi
done
echo "Merged #$pr and started ${started[*]} on main."
