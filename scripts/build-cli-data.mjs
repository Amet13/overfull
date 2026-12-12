#!/usr/bin/env node
// Writes crates/overfull-cli/data/cli.json: the CLI version, the help text of every command and
// every rule of `overfull explain`, taken from the TypeScript build (run `pnpm build` first). The
// Rust binary embeds the file until each command is ported. `--check` exits 1 when it is stale.

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(root, 'crates/overfull-cli/data/cli.json');
const bin = join(root, 'packages/cli/dist/bin.js');
if (!existsSync(bin)) {
  console.error('build-cli-data: run `pnpm build` first');
  process.exit(2);
}
const run = (...args) => {
  const r = spawnSync('node', [bin, ...args], { encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`overfull ${args.join(' ')} exited ${r.status}`);
  return r.stdout;
};
const { allRules } = await import(pathToFileURL(join(root, 'packages/core/dist/index.js')).href);
const version = JSON.parse(readFileSync(join(root, 'packages/cli/package.json'), 'utf8')).version;
// The keys of COMMANDS in packages/cli/src/main.ts, in order.
const names = [
  ...readFileSync(join(root, 'packages/cli/src/main.ts'), 'utf8').matchAll(
    /^ {2}(\w+): async \(a, io\)/gm,
  ),
].map((m) => m[1]);
const helps = {};
for (const c of names) helps[c] = run(c, '--help');
const main = run('--help');
const data = {
  version,
  main_help: main.replace(version, '{version}'),
  commands: helps,
  rules: allRules(),
};
const text = `${JSON.stringify(data, null, 2)}\n`;
if (process.argv.includes('--check')) {
  if (!existsSync(out) || readFileSync(out, 'utf8') !== text) {
    console.error(
      'build-cli-data: crates/overfull-cli/data/cli.json is stale; run node scripts/build-cli-data.mjs',
    );
    process.exit(1);
  }
} else writeFileSync(out, text);
