#!/bin/sh
# Runs the launcher's own tests, then checks that it passes the output and exit code through:
#   OVERFULL_RUST_BIN=target/release/overfull sh scripts/test-npm-wrapper.sh
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${OVERFULL_RUST_BIN:-$root/target/release/overfull}"
[ -x "$bin" ] || { echo "test-npm-wrapper: no binary at $bin (cargo build --release -p overfull-cli, or set OVERFULL_RUST_BIN)" >&2; exit 2; }
OVERFULL_RUST_BIN="$bin"
export OVERFULL_RUST_BIN
node --test "$root"/npm/test/*.test.js
want="$("$bin" --version)"
[ "$(node "$root/npm/bin/overfull.js" --version)" = "$want" ] || { echo "FAIL: --version differs through the launcher" >&2; exit 1; }
set +e
"$bin" explain no-such-rule > /dev/null 2>&1; direct=$?
node "$root/npm/bin/overfull.js" explain no-such-rule > /dev/null 2>&1; wrapped=$?
set -e
[ "$direct" = "$wrapped" ] || { echo "FAIL: exit code $direct directly, $wrapped through the launcher" >&2; exit 1; }
echo "launcher ok"
