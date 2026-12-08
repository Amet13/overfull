#!/usr/bin/env node
// Differential run for the Rust rewrite (docs/design/rust-rewrite.md, oracle step 2).
//
//   OVERFULL_BIN=target/release/overfull node scripts/differential.mjs [case...] [--self] [--formats a,b]
//
// Runs the reference build (OVERFULL_REF, default `node packages/cli/dist/bin.js`) and the
// build under test (OVERFULL_BIN) on a copy of each corpus case and compares the exit code,
// stdout and stderr for --json, --sarif, --markdown and --annotations. --self compares the
// reference with itself (a smoke test of this script, no Rust binary needed).
// Exit 0 when every case agrees, 1 when one differs, 2 on a usage error.

import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const args = process.argv.slice(2);
const self = args.includes('--self');
const fmtIdx = args.indexOf('--formats');
const formats = (fmtIdx >= 0 ? args[fmtIdx + 1] : 'json,sarif,markdown,annotations').split(',');
const wanted = args.filter((a, i) => !a.startsWith('--') && args[i - 1] !== '--formats');

const split = (cmd) => cmd.trim().split(/\s+/);
const ref = split(process.env.OVERFULL_REF || `node ${join(ROOT, 'packages/cli/dist/bin.js')}`);
const bin = self ? ref : process.env.OVERFULL_BIN ? split(process.env.OVERFULL_BIN) : null;
if (!bin) {
  console.error('set OVERFULL_BIN to the binary under test (or pass --self)');
  process.exit(2);
}

const cases = readdirSync(join(ROOT, 'corpus'), { withFileTypes: true })
  .filter((d) => d.isDirectory() && existsSync(join(ROOT, 'corpus', d.name, 'main.log')))
  .map((d) => d.name)
  .filter((id) => wanted.length === 0 || wanted.includes(id))
  .sort();
if (cases.length === 0) {
  console.error('no corpus case selected');
  process.exit(2);
}

const run = (cmd, cwd, flag) => {
  const [exe, ...pre] = cmd;
  const r = spawnSync(exe, [...pre, 'check', '--offline', `--${flag}`], {
    cwd,
    encoding: 'utf8',
    // Under GITHUB_ACTIONS the CLI wraps its output in a random stop-commands token.
    env: { ...process.env, NO_COLOR: '1', CI: '', GITHUB_ACTIONS: '' },
  });
  return { status: r.status, stdout: r.stdout, stderr: r.stderr };
};

const tmp = mkdtempSync(join(tmpdir(), 'overfull-diff-'));
let bad = 0;
try {
  for (const id of cases) {
    const dir = join(tmp, id);
    cpSync(join(ROOT, 'corpus', id), dir, { recursive: true });
    for (const flag of formats) {
      const a = run(ref, dir, flag);
      const b = run(bin, dir, flag);
      const parts = ['status', 'stdout', 'stderr'].filter((k) => a[k] !== b[k]);
      if (parts.length > 0) {
        bad++;
        console.error(`differs: ${id} --${flag} (${parts.join(', ')})`);
      }
    }
  }
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(
  `${cases.length} cases x ${formats.length} formats: ${bad === 0 ? 'all agree' : `${bad} differ`}`,
);
process.exit(bad === 0 ? 0 : 1);
