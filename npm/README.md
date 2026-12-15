# overfull (Node launcher)

A thin launcher: `bin/overfull.js` runs the native `overfull` binary built from
`crates/overfull-cli` and passes the arguments, the standard streams and the exit code
through. The checks, reports and exit codes are the binary's.

It is not on npm and never will be (see docs/guide/install.md). Releases attach it as
`overfull-node.tgz`, with the binaries for Linux, macOS and Windows in `vendor/`, built by
`packaging/pack-npm.mjs`. Most people want `install.sh` or `install.ps1` instead.

Environment:

- `OVERFULL_RUST_BIN`: run this binary instead of the one in `vendor/`.

Test: `npm test` here; `scripts/test-npm-wrapper.sh` checks that the version and exit code come through the launcher.
