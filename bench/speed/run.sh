#!/usr/bin/env bash
# Speed benchmark for the Rust rewrite (docs/design/rust-rewrite.md, phase 0).
#
#   bench/speed/run.sh                      # the TypeScript reference build
#   OVERFULL_BIN=target/release/overfull bench/speed/run.sh
#
# Needs `hyperfine` (https://github.com/sharkdp/hyperfine). Prints a Markdown table of the
# median of RUNS runs (default 20) for the commands the design doc sets targets for.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
bin="${OVERFULL_BIN:-node $root/packages/cli/dist/bin.js}"
runs="${RUNS:-20}"

if ! command -v hyperfine >/dev/null 2>&1; then
  echo "hyperfine is not installed (cargo install hyperfine, or your package manager)" >&2
  exit 2
fi

case_dir="$(mktemp -d)"
trap 'rm -rf "$case_dir"' EXIT
cp -R "$root/corpus/clean-document/." "$case_dir/"
export NO_COLOR=1 CI= GITHUB_ACTIONS=

json="$(mktemp)"
hyperfine --shell=default --warmup 3 --runs "$runs" --export-json "$json" --ignore-failure \
  -n 'overfull --version' "$bin --version" \
  -n 'overfull check --json (clean-document)' "cd $case_dir && $bin check --offline --json" \
  >/dev/null

node -e '
const { results } = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8"));
console.log("| Command | Median |\n| --- | --- |");
for (const r of results) {
  const median = r.summary?.time_wall_clock?.median ?? r.median;
  console.log(`| ${r.name ?? r.command} | ${(median * 1000).toFixed(1)} ms |`);
}
' "$json"
rm -f "$json"
