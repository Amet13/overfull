#!/bin/sh
# Runs the launcher's own tests, then the neutral contract test through it:
#   OVERFULL_RUST_BIN=target/release/overfull sh scripts/test-npm-wrapper.sh
# The contract test then sees `node npm/bin/overfull.js`, so a pass means the launcher
# passes arguments, streams and exit codes through exactly.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${OVERFULL_RUST_BIN:-$root/target/release/overfull}"
[ -x "$bin" ] || { echo "test-npm-wrapper: no binary at $bin (cargo build --release -p overfull-cli, or set OVERFULL_RUST_BIN)" >&2; exit 2; }
OVERFULL_RUST_BIN="$bin"
export OVERFULL_RUST_BIN
node --test "$root"/npm/test/*.test.js
OVERFULL_BIN="node $root/npm/bin/overfull.js" node "$root/scripts/contract.mjs"
