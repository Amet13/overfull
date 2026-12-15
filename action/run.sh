#!/usr/bin/env bash
# Runs `overfull check` (and `overfull pack`) for the composite Action in action.yml. Inputs
# arrive as INPUT_* environment variables; nothing is interpolated into this script.
set -euo pipefail

workspace="${GITHUB_WORKSPACE:-$PWD}"
action_path="${ACTION_PATH:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
tmp="${RUNNER_TEMP:-$(mktemp -d)}"

fail() { printf '::error::%s\n' "$*"; exit 2; }
trim() { local v="${1-}"; v="${v#"${v%%[![:space:]]*}"}"; printf '%s' "${v%"${v##*[![:space:]]}"}"; }
flag() {
  local v; v="$(trim "${1-}")"; v="${v,,}"
  case "$v" in
    "") [ "$2" = true ] ;;
    true | yes | 1 | on) return 0 ;;
    false | no | 0 | off) return 1 ;;
    *) fail "Input \"$3\" must be true or false, got \"$v\"" ;;
  esac
}
set_output() {
  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    local d="OVERFULL_EOF_$RANDOM$RANDOM"
    printf '%s<<%s\n%s\n%s\n' "$1" "$d" "$2" "$d" >> "$GITHUB_OUTPUT"
  else
    printf '%s=%s\n' "$1" "$2"
  fi
}

working="$(trim "${INPUT_WORKING_DIRECTORY:-}")"; working="${working:-.}"
fail_on="$(trim "${INPUT_FAIL_ON:-}")"; fail_on="${fail_on:-error}"
case "$fail_on" in error | warning | never) ;; *) fail "Input \"fail-on\" must be error, warning or never, got \"$fail_on\"" ;; esac

# The executable: a given path (tests), or the release that matches this Action.
bin="$(trim "${INPUT_BINARY:-}")"
if [ -z "$bin" ]; then
  case "${RUNNER_OS:-$(uname -s)}" in
    Linux | macOS | Darwin) ;;
    *) fail "This Action runs on Linux and macOS runners. On Windows, install overfull with install.ps1 and run it in a step." ;;
  esac
  version="$(sed -n 's/^ *"version": *"\([^"]*\)".*$/\1/p' "$action_path/crates/overfull-cli/data/cli.json" | head -n 1)"
  [ -n "$version" ] || fail "Cannot read the version of this Action."
  bindir="$tmp/overfull-bin"
  OVERFULL_VERSION="v$version" OVERFULL_INSTALL_DIR="$bindir" sh "$action_path/install.sh"
  bin="$bindir/overfull"
fi

case "$working" in /*) cd "$working" ;; *) cd "$workspace/$working" ;; esac

args=()
list() { local IFS=$',\n'; for x in $1; do x="$(trim "$x")"; [ -n "$x" ] && printf '%s\n' "$x"; done; true; }
join() { local out="" x; while IFS= read -r x; do out="${out:+$out,}$x"; done; printf '%s' "$out"; }
checks="$(list "${INPUT_CHECKS:-}" | join)"
bib="$(list "${INPUT_BIB:-}" | join)"
[ -n "$checks" ] && args+=("--checks=$checks")
[ -n "$bib" ] && args+=("--bib=$bib")
opt() { local v; v="$(trim "$2")"; [ -n "$v" ] && args+=("--$1=$v"); true; }
opt profile "${INPUT_PROFILE:-}"
opt pdf "${INPUT_PDF:-}"
opt log "${INPUT_LOG:-}"
opt aux "${INPUT_AUX:-}"
opt mailto "${INPUT_MAILTO:-}"
if flag "${INPUT_OFFLINE:-}" false offline; then args+=(--offline); fi
args+=("--fail-on=$fail_on" --engine=local)

mkdir -p "$tmp"
report="$tmp/overfull-report.json"
summary="$tmp/overfull-summary.md"
annotations="$tmp/overfull-annotations.txt"
writes=("--write=json=$report")
if flag "${INPUT_SUMMARY:-}" true summary; then writes+=("--write=markdown=$summary"); fi
if flag "${INPUT_ANNOTATIONS:-}" true annotations; then writes+=("--write=annotations=$annotations"); fi
sarif="$(trim "${INPUT_SARIF:-}")"
if [ -n "$sarif" ]; then
  case "$sarif" in /*) sarif_path="$sarif" ;; *) sarif_path="$workspace/$sarif" ;; esac
  resolved="$(realpath -m "$sarif_path")"
  case "$resolved" in "$(realpath -m "$workspace")"/*) ;; *) fail "Input \"sarif\" must stay inside the workspace." ;; esac
  writes+=("--write=sarif=$resolved")
fi

set +e
"$bin" check "${args[@]}" "${writes[@]}"
code=$?
set -e

if [ -s "$annotations" ]; then head -n 50 "$annotations"; fi
if [ -s "$summary" ] && [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  cat "$summary" >> "$GITHUB_STEP_SUMMARY"
  printf '\nEvery item is in the JSON report named by this step'"'"'s `report` output; upload it with `actions/upload-artifact` to keep it.\n' >> "$GITHUB_STEP_SUMMARY"
fi
if [ -s "$report" ] && command -v jq > /dev/null; then
  set_output status "$(jq -r '.status // empty' "$report")"
fi
[ -s "$report" ] && set_output report "$report"
[ -n "$sarif" ] && [ -s "${resolved:-}" ] && set_output sarif "$resolved"

pack="$(trim "${INPUT_PACK:-}")"
if [ -n "$pack" ]; then
  packargs=(pack "--out=$pack")
  if flag "${INPUT_PACK_STRIP_COMMENTS:-}" false pack-strip-comments; then packargs+=(--strip-comments); fi
  set +e
  "$bin" "${packargs[@]}" 2>&1
  pcode=$?
  set -e
  case "$pcode" in 0 | 1) set_output pack "$(realpath -m "$pack")" ;; esac
  if [ "$pcode" -ne 0 ]; then
    printf '::error::overfull pack failed (exit code %s); see the log above.\n' "$pcode"
    [ "$code" -eq 0 ] && code=1
  fi
fi
exit "$code"
