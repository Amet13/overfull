# Speed baseline: TypeScript build

Recorded before the Rust rewrite (`docs/design/rust-rewrite.md`, phase 0), so
the Rust build is judged against a number and not a feeling.

- Build: Overfull 4.2.0, `pnpm build`, run with `node packages/cli/dist/bin.js`.
- Machine: a shared Linux cloud container, Node 22.23. Numbers are the median
  of 5 runs and are indicative only; the Rust phases re-measure both builds on
  the same runner with `hyperfine`.

| Command | Where | Median |
| --- | --- | --- |
| `overfull --version` | any directory | 73 ms |
| `overfull check --json` | `corpus/clean-document` (log only, no PDF) | 105 ms |

Targets are in the design doc: `--version` under 10 ms, a clean one-page check
under 50 ms.

Re-measure any build with `bench/speed/run.sh` (set `OVERFULL_BIN` for the Rust binary).
