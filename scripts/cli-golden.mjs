#!/usr/bin/env node
// CLI-level golden outputs, the oracle for phase 5 of the Rust rewrite
// (docs/design/rust-rewrite.md): exit code, stdout and stderr of `overfull check --offline
// --<format>` on a copy of every corpus case, for each report format.
//
//   node scripts/cli-golden.mjs --capture   write tests/golden/cli/<case>.json from the reference build
//   node scripts/cli-golden.mjs --verify    fail when the reference build differs from the committed files
//   OVERFULL_BIN=target/release/overfull node scripts/cli-golden.mjs --verify
//                                           the same check against another build (the Rust binary)
//
// The reference is `node packages/cli/dist/bin.js` (OVERFULL_REF overrides it); run `pnpm build` first.

import { spawnSync } from 'node:child_process';
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const GOLDEN = join(ROOT, 'tests/golden/cli');
const FORMATS = ['json', 'sarif', 'markdown', 'annotations'];

const mode = process.argv[2];
if (mode !== '--capture' && mode !== '--verify') {
  console.error('usage: cli-golden.mjs --capture | --verify');
  process.exit(2);
}
const split = (cmd) => cmd.trim().split(/\s+/);
const reference = split(
  process.env.OVERFULL_REF || `node ${join(ROOT, 'packages/cli/dist/bin.js')}`,
);
const bin =
  mode === '--verify' && process.env.OVERFULL_BIN ? split(process.env.OVERFULL_BIN) : reference;

const cases = readdirSync(join(ROOT, 'corpus'), { withFileTypes: true })
  .filter((d) => d.isDirectory() && existsSync(join(ROOT, 'corpus', d.name, 'main.log')))
  .map((d) => d.name)
  .sort();

const run = (cmd, cwd, format) => {
  const [exe, ...pre] = cmd;
  const r = spawnSync(exe, [...pre, 'check', '--offline', `--${format}`], {
    cwd,
    encoding: 'utf8',
    // Under GITHUB_ACTIONS the CLI wraps its output in a random stop-commands token.
    env: { ...process.env, NO_COLOR: '1', CI: '', GITHUB_ACTIONS: '' },
  });
  return { status: r.status, stdout: r.stdout, stderr: r.stderr };
};

if (mode === '--capture') mkdirSync(GOLDEN, { recursive: true });
const tmp = mkdtempSync(join(tmpdir(), 'overfull-cli-golden-'));
let bad = 0;
try {
  for (const id of cases) {
    const dir = join(tmp, id);
    cpSync(join(ROOT, 'corpus', id), dir, { recursive: true });
    const result = Object.fromEntries(FORMATS.map((f) => [f, run(bin, dir, f)]));
    const text = `${JSON.stringify(result, null, 2)}\n`;
    const file = join(GOLDEN, `${id}.json`);
    if (mode === '--capture') {
      writeFileSync(file, text);
    } else {
      let want = null;
      try {
        want = readFileSync(file, 'utf8');
      } catch {}
      if (want !== text) {
        console.error(`golden differs: ${id}`);
        bad++;
      }
    }
  }
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
if (bad) process.exit(1);
console.log(`${mode === '--capture' ? 'wrote' : 'verified'} ${cases.length} CLI golden files`);
