#!/bin/sh
# Installs what scripts/build-wasm.sh needs on a Linux x64 machine: the wasm32 Rust target and
# the wasm-bindgen CLI of the version the crate pins (checked against its SHA-256), into
# $HOME/.local/bin (add it to PATH).
set -eu
version=0.2.100
sha=63d6a38deb65bd7023c02bdf382ab66b0d2c0241c8582fd3413b5a808b8aeb5b
rustup target add wasm32-unknown-unknown
bin="${HOME:?}/.local/bin"
if [ "$("$bin/wasm-bindgen" --version 2>/dev/null || true)" = "wasm-bindgen $version" ]; then exit 0; fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
name="wasm-bindgen-$version-x86_64-unknown-linux-musl"
curl -fsSL -o "$tmp/$name.tar.gz" "https://github.com/rustwasm/wasm-bindgen/releases/download/$version/$name.tar.gz"
echo "$sha  $tmp/$name.tar.gz" | sha256sum -c -
tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
mkdir -p "$bin"
install -m 755 "$tmp/$name/wasm-bindgen" "$bin/wasm-bindgen"
