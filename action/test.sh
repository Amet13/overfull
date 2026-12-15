#!/usr/bin/env bash
# Runs action/run.sh against a corpus case with the given overfull executable and checks
# the outputs. Usage: bash action/test.sh /path/to/overfull
set -euo pipefail
bin="${1:?usage: test.sh /path/to/overfull}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/ws/paper" "$work/tmp"
cp "$here"/corpus/ampersand-in-text/main.{tex,log} "$work/ws/paper/"
: > "$work/out"
: > "$work/summary"

run() {
  env GITHUB_WORKSPACE="$work/ws" RUNNER_TEMP="$work/tmp" GITHUB_OUTPUT="$work/out" \
    GITHUB_STEP_SUMMARY="$work/summary" ACTION_PATH="$here" INPUT_BINARY="$bin" \
    INPUT_WORKING_DIRECTORY=paper INPUT_OFFLINE=true "$@" bash "$here/action/run.sh"
}

set +e
log="$(run INPUT_SARIF=paper/overfull.sarif 2>&1)"
code=$?
set -e
[ "$code" -eq 1 ] || { echo "expected exit 1, got $code"; echo "$log"; exit 1; }
grep -q '^::error file=main.tex,line=3' <<< "$log" || { echo "no annotation"; echo "$log"; exit 1; }
grep -q '^status<<' "$work/out" && grep -q '^fail$' "$work/out" || { echo "no status output"; exit 1; }
test -s "$work/tmp/overfull-report.json"
test -s "$work/ws/paper/overfull.sarif"
grep -q 'Overfull preflight' "$work/summary"

# fail-on never: the step passes with the same findings.
run INPUT_FAIL_ON=never > /dev/null 2>&1

# A bad input is a usage error, and a sarif path outside the workspace is refused.
set +e
run INPUT_FAIL_ON=sometimes > /dev/null 2>&1; [ $? -eq 2 ] || { echo "bad fail-on accepted"; exit 1; }
run INPUT_SARIF=../../escape.sarif > /dev/null 2>&1; [ $? -eq 2 ] || { echo "sarif escaped the workspace"; exit 1; }
set -e
echo "action/run.sh ok"
