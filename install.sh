#!/bin/sh
# Installs the overfull CLI from GitHub Releases.
#
#   curl -fsSL https://amet13.github.io/overfull/install.sh | sh
#
# It installs the native executable (a Rust binary of about 16 MB, no Node.js needed).
# The overfull.cjs and Node.js launcher of an install made before the Rust switch
# is replaced.
#
# Environment:
#   OVERFULL_VERSION      release tag to install, e.g. v4.0.0 (default: latest)
#   OVERFULL_INSTALL_DIR  target directory (default: $HOME/.local/bin)
#   OVERFULL_NATIVE      ignored (kept so old command lines work)
#   OVERFULL_BASE_URL     download base URL (for tests; overrides the release URL)
#
# The download is checked against the release's SHA256SUMS. Nothing is
# installed when the checksum does not match or cannot be checked. When the
# GitHub CLI (gh) is installed and logged in, the build provenance is also
# checked with `gh attestation verify`; without gh that step is skipped. No sudo.
set -eu

repo="amet13/overfull"

err() {
  printf 'overfull install: %s\n' "$*" >&2
  exit 1
}

os="$(uname -s)"
cpu="$(uname -m)"
case "$os" in
  Linux)
    case "$cpu" in
      x86_64 | amd64) asset="overfull-linux-x64" ;;
      aarch64 | arm64) asset="overfull-linux-arm64" ;;
      *) err "no build for Linux on $cpu. Use the Docker image (ghcr.io/amet13/overfull) or build from source." ;;
    esac
    ;;
  Darwin)
    case "$cpu" in
      arm64) asset="overfull-darwin-arm64" ;;
      x86_64) asset="overfull-darwin-x64" ;;
      *) err "no macOS build for $cpu. Use Docker (ghcr.io/amet13/overfull) or build from source." ;;
    esac
    ;;
  *) err "no build for $os. On Windows use install.ps1. Otherwise use Docker (ghcr.io/amet13/overfull) or build from source." ;;
esac

if [ -n "${OVERFULL_BASE_URL:-}" ]; then
  base="${OVERFULL_BASE_URL%/}"
elif [ -n "${OVERFULL_VERSION:-}" ]; then
  base="https://github.com/$repo/releases/download/$OVERFULL_VERSION"
else
  base="https://github.com/$repo/releases/latest/download"
fi

dir="${OVERFULL_INSTALL_DIR:-${HOME:?HOME is not set}/.local/bin}"

if command -v curl >/dev/null 2>&1; then
  fetch() { curl -fsSL -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
  fetch() { wget -q -O "$2" "$1"; }
else
  err "curl or wget is required"
fi

if command -v sha256sum >/dev/null 2>&1; then
  hash_of() { sha256sum "$1" | cut -d ' ' -f 1; }
elif command -v shasum >/dev/null 2>&1; then
  hash_of() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
else
  err "sha256sum or shasum is required to verify the download"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM

fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" || err "download of SHA256SUMS failed"
sum_of() { awk -v f="$1" '{ n = $2; sub(/^\*/, "", n); if (n == f) { print $1; exit } }' "$tmp/SHA256SUMS"; }
want="$(sum_of "$asset")"
[ -n "$want" ] || err "SHA256SUMS has no entry for $asset"

# Releases also ship each executable gzip-compressed (about a third of the size). Both the compressed download and the unpacked file are checked.
want_gz="$(sum_of "$asset.gz")"
if [ -n "$want_gz" ] && command -v gzip >/dev/null 2>&1; then
  printf 'Downloading %s.gz from %s\n' "$asset" "$base"
  fetch "$base/$asset.gz" "$tmp/$asset.gz" || err "download of $asset.gz failed"
  got="$(hash_of "$tmp/$asset.gz")"
  [ "$got" = "$want_gz" ] || err "checksum mismatch for $asset.gz (expected $want_gz, got $got); nothing installed"
  gzip -dc "$tmp/$asset.gz" > "$tmp/$asset" || err "could not unpack $asset.gz"
else
  printf 'Downloading %s from %s\n' "$asset" "$base"
  fetch "$base/$asset" "$tmp/$asset" || err "download of $asset failed"
fi
got="$(hash_of "$tmp/$asset")"
[ "$got" = "$want" ] || err "checksum mismatch for $asset (expected $want, got $got); nothing installed"

# SHA256SUMS comes from the same release as the file. With gh, also check that the
# file was built by this repository's release workflow (its signed attestation).
if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 &&
  gh attestation verify --help >/dev/null 2>&1; then
  printf 'Checking the build provenance with gh attestation verify\n'
  gh attestation verify "$tmp/$asset" --repo "$repo" >/dev/null ||
    err "gh attestation verify failed for $asset (not built by $repo, or gh could not reach GitHub); nothing installed"
else
  printf 'Skipped the provenance check (needs the GitHub CLI, logged in); the checksum matched.\n'
fi

mkdir -p "$dir"
chmod +x "$tmp/$asset"
mv -f "$tmp/$asset" "$dir/overfull" 2>/dev/null || { cp "$tmp/$asset" "$dir/overfull" && chmod +x "$dir/overfull"; }
# The overfull.cjs of an install made before the Rust binary is no longer used.
rm -f "$dir/overfull.cjs"
printf 'Installed %s/overfull\n' "$dir"
case ":${PATH:-}:" in
  *":$dir:"*) ;;
  *)
    printf '%s is not on your PATH. Add this line to your shell profile:\n' "$dir"
    printf '  export PATH="%s:$PATH"\n' "$dir"
    ;;
esac
"$dir/overfull" --version
