# Packaging

`pack-npm.mjs` builds `overfull-node.tgz`, the `npm/` launcher with the five
executables in `vendor/`. Every release attaches it. It is not published to npm: run
the contract test through it with `scripts/test-npm-wrapper.sh`.
