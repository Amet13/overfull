#!/bin/sh
# Builds crates/overfull-wasm and writes the JavaScript glue and the .wasm file the site loads
# to site/src/wasm (not committed). Needs `rustup target add wasm32-unknown-unknown` and
# `cargo install wasm-bindgen-cli --version 0.2.100 --locked` (the version of the crate).
#   sh scripts/build-wasm.sh [--target web|nodejs] [out-dir]
set -eu
target=web
if [ "${1:-}" = "--target" ]; then target="$2"; shift 2; fi
out="${1:-site/src/wasm}"
cd "$(dirname "$0")/.."
cargo build -p overfull-wasm --target wasm32-unknown-unknown --release --locked
wasm-bindgen --target "$target" --out-dir "$out" target/wasm32-unknown-unknown/release/overfull_wasm.wasm
