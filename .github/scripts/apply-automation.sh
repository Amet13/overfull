#!/usr/bin/env bash
# Opens the pull requests for the changes the workflows prepared (automation-pr.sh): for every
# open issue labelled `automation-change`, pushes the commit on `automation/<name>` as
# `claude/automation-<name>` and opens (or updates) a ready pull request labelled `automerge`,
# then closes the issue and deletes the plain branch.
#
# Run it with a real token (an agent's or a person's gh login), never from a workflow: a
# push made with GITHUB_TOKEN starts no CI, so the pull request could never merge.
#
#   .github/scripts/apply-automation.sh
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
gh label create automerge --color 0e8a16 --description "Merged automatically when CI passes" 2>/dev/null || true
gh issue list --state open --label automation-change --limit 50 --json number,title,body |
  jq -c '.[]' | while read -r issue; do
    n="$(jq -r .number <<< "$issue")"
    src="$(jq -r '.title | sub("^Automation change ready: "; "")' <<< "$issue")"
    case "$src" in automation/*) ;; *) echo "#$n: not an automation branch ($src)."; continue ;; esac
    name="${src#automation/}"
    head="claude/automation-$name"
    pr_title="$(jq -r '.body | capture("<!-- automation-change: title=(?<t>[^\n]*?) -->").t // empty' <<< "$issue")"
    [ -n "$pr_title" ] || pr_title="Automation: $name"
    if ! git fetch -q origin "$src"; then
      gh issue close "$n" --comment "Branch $src no longer exists; nothing to open." || true
      continue
    fi
    git push -q --force origin "FETCH_HEAD:refs/heads/$head"
    body="$(mktemp)"
    jq -r .body <<< "$issue" | sed '1,/^$/d' > "$body"
    labels=(--label automerge)
    jq -e '.body | contains("automation-no-automerge")' <<< "$issue" > /dev/null && labels=()
    pr="$(gh pr list --head "$head" --state open --json number,isCrossRepository \
      --jq 'map(select(.isCrossRepository == false)) | .[0].number // empty')"
    if [ -n "$pr" ]; then
      gh pr edit "$pr" --title "$pr_title" --body-file "$body" "${labels[@]}"
    else
      gh pr create --base main --head "$head" --title "$pr_title" --body-file "$body" "${labels[@]}"
    fi
    gh issue close "$n" --comment "Pull request opened from $head; CI runs on the push." || true
    git push -q origin --delete "$src" || true
  done
