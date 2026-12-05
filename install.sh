#!/bin/sh
# Installs the overfull CLI from GitHub Releases.
#
#   curl -fsSL https://amet13.github.io/overfull/install.sh | sh
#
# With Node.js 22 or newer on PATH it installs overfull.cjs (about 3 MB) and a
# two-line `overfull` launcher that runs it with that Node.js. Without, it installs the
# native executable (about 50 MB to download, 150 MB on disk), which carries its own.
#
# Environment:
#   OVERFULL_VERSION      release tag to install, e.g. v4.0.0 (default: latest)
#   OVERFULL_INSTALL_DIR  target directory (default: $HOME/.local/bin)
#   OVERFULL_NATIVE=1     install the native executable even when Node.js 22+ is on PATH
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

# Node.js 22 or newer on PATH, unless OVERFULL_NATIVE=1.
use_node() {
  [ "${OVERFULL_NATIVE:-}" != 1 ] && command -v node >/dev/null 2>&1 || return 1
  major="$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null)" || return 1
  case "$major" in '' | *[!0-9]*) return 1 ;; esac
  [ "$major" -ge 22 ]
}

os="$(uname -s)"
cpu="$(uname -m)"
if use_node; then
  asset="overfull.cjs"
else
  case "$os" in
    Linux)
      case "$cpu" in
        x86_64 | amd64) asset="overfull-linux-x64" ;;
        aarch64 | arm64) asset="overfull-linux-arm64" ;;
        *) err "no build for Linux on $cpu. Install Node.js 22 or newer and run this again (it then installs overfull.cjs), or use the Docker image." ;;
      esac
      ;;
    Darwin)
      case "$cpu" in
        arm64) asset="overfull-darwin-arm64" ;;
        x86_64) asset="overfull-darwin-x64" ;;
        *) err "no macOS build for $cpu. Install Node.js 22 or newer and run this again (it then installs overfull.cjs), or use Docker (ghcr.io/amet13/overfull)." ;;
      esac
      ;;
    *) err "no build for $os. On Windows use install.ps1. Otherwise install Node.js 22 or newer and run this again (it then installs overfull.cjs), or use Docker." ;;
  esac
fi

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

# Releases since 3.1.1 also ship each executable gzip-compressed (about a third of the
# size). Both the compressed download and the unpacked file are checked.
want_gz=""
[ "$asset" = overfull.cjs ] || want_gz="$(sum_of "$asset.gz")"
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
if [ "$asset" = overfull.cjs ]; then
  # The launcher names overfull.cjs by its absolute path, quoted for sh.
  cjs="$(cd "$dir" && pwd -P)/overfull.cjs"
  quoted="'$(printf '%s' "$cjs" | sed "s/'/'\\\\''/g")'"
  {
    printf '#!/bin/sh\n# Runs overfull.cjs with the Node.js on PATH (written by install.sh).\n'
    printf 'command -v node >/dev/null 2>&1 || { echo "overfull: needs Node.js 22 or newer on PATH. Install it, or install the executable that carries its own: curl -fsSL https://amet13.github.io/overfull/install.sh | OVERFULL_NATIVE=1 sh" >&2; exit 127; }\n'
    printf 'exec node %s "$@"\n' "$quoted"
  } > "$tmp/overfull"
  chmod +x "$tmp/overfull"
  mv -f "$tmp/overfull.cjs" "$cjs" 2>/dev/null || cp "$tmp/overfull.cjs" "$cjs"
  mv -f "$tmp/overfull" "$dir/overfull" 2>/dev/null || { cp "$tmp/overfull" "$dir/overfull" && chmod +x "$dir/overfull"; }
  printf 'Installed %s/overfull (overfull.cjs, run with Node.js %s)\n' "$dir" "$(node -v)"
else
  chmod +x "$tmp/$asset"
  mv -f "$tmp/$asset" "$dir/overfull" 2>/dev/null || { cp "$tmp/$asset" "$dir/overfull" && chmod +x "$dir/overfull"; }
  # An overfull.cjs left by an earlier install is no longer used.
  rm -f "$dir/overfull.cjs"
  printf 'Installed %s/overfull\n' "$dir"
fi
case ":${PATH:-}:" in
  *":$dir:"*) ;;
  *)
    printf '%s is not on your PATH. Add this line to your shell profile:\n' "$dir"
    printf '  export PATH="%s:$PATH"\n' "$dir"
    ;;
esac
"$dir/overfull" --version
