#!/usr/bin/env node
// Differential test of the Rust CLI against the Node.js one for what the Rust binary implements:
// `explain` (every rule, list, JSON, colors, errors), `--help` of every command, the main help,
// `--version`, unknown commands with their hint, usage errors, the --json error shape and the
// GitHub Actions output guard (the stop-commands token is masked, it is random).
//
//   pnpm build && cargo build --release -p overfull-cli && node scripts/cli-differential.mjs
//
// OVERFULL_BIN names the other binary (default target/release/overfull), OVERFULL_REF the reference.

import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runCiteBuildScenarios } from './cli-differential-cite-build.mjs';
import { runFixtureScenarios } from './cli-differential-fixtures.mjs';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const split = (c) => c.trim().split(/\s+/);
const ref = split(process.env.OVERFULL_REF || `node ${join(ROOT, 'packages/cli/dist/bin.js')}`);
const bin = split(process.env.OVERFULL_BIN || join(ROOT, 'target/release/overfull'));
const baseline = JSON.parse(
  readFileSync(join(ROOT, 'packages/cli/test/fixtures/contract-v4.json'), 'utf8'),
);

const run = (cmd, args, env) => {
  const r = spawnSync(cmd[0], [...cmd.slice(1), ...args], {
    encoding: 'utf8',
    env: { PATH: process.env.PATH, HOME: process.env.HOME, ...env },
    timeout: 30000,
  });
  const mask = (s) => s.replace(/overfull-[0-9a-f]{32}/g, 'overfull-TOKEN');
  return { status: r.status, stdout: mask(r.stdout), stderr: mask(r.stderr) };
};

const list = JSON.parse(run(ref, ['explain', '--list', '--json'], {}).stdout);
const ids = list.map((r) => r.id);
const commands = [...new Set([...baseline.commands, 'fix', 'pack'])];
const cases = [
  [],
  ['--help'],
  ['-h'],
  ['help'],
  ['--version'],
  ['-V'],
  ['version'],
  ['explain', '--list'],
  ['explain', '--list', '--json'],
  ['explain'],
  ['explain', '  '],
  ['explain', '--json'],
  ['explain', 'no-such-rule-xyz'],
  ['explain', 'no-such-rule-xyz', '--json'],
  ['explain', 'undefined', '--json'],
  ['explain', 'overfull'],
  ['explain', '--bogus'],
  ['explain', '--bogus', '--json'],
  ['explain', '-x'],
  ['explain', '--list=1'],
  ['explain', 'verapdf-8-2-5-26'],
  ['explain', 'verapdf-7-3', '--json'],
  ['explain', 'verapdf-99-9', '--json'],
  ['explain', 'verapdf-'],
  ['explain', '--version'],
  ['help', 'explain'],
  ['help', 'check'],
  ['help', 'nope'],
  ['chek'],
  ['bild'],
  ['exlain'],
  ['zzzzzzzz'],
  ['--bogus'],
  ['x\u001b[31m\ny'],
  ['doctr', '--version'],
  ...commands.flatMap((c) => [
    [c, '--help'],
    [c, '-h'],
  ]),
  ...ids.flatMap((id) => [
    ['explain', id],
    ['explain', id, '--json'],
  ]),
];
const envs = [
  {},
  { NO_COLOR: '1' },
  { FORCE_COLOR: '1' },
  { GITHUB_ACTIONS: 'true', FORCE_COLOR: '1' },
];
let bad = 0;
let n = 0;
for (const args of process.env.OVERFULL_SCENARIO ? [] : cases) {
  // The id-by-id cases need only the default environment.
  for (const env of args[0] === 'explain' && ids.includes(args[1]) ? envs.slice(0, 1) : envs) {
    n++;
    const a = run(ref, args, env);
    const b = run(bin, args, env);
    for (const k of ['status', 'stdout', 'stderr']) {
      if (a[k] !== b[k]) {
        if (bad++ < 8)
          console.error(
            `cli-differential: ${JSON.stringify(args)} ${JSON.stringify(env)}: ${k} differs\n  node: ${JSON.stringify(a[k])}\n  rust: ${JSON.stringify(b[k])}`,
          );
        break;
      }
    }
  }
}
// Commands that work on a project: fixture repositories in temporary folders (guard, ...).
const fixtures = runFixtureScenarios(ref, bin, process.env.OVERFULL_SCENARIO);
n += fixtures.n;
bad += fixtures.bad;
// cite (recorded indexes) and build (stub latexmk/docker/tlmgr on PATH): offline, replayed.
const citeBuild = runCiteBuildScenarios(ref, bin, process.env.OVERFULL_SCENARIO);
n += citeBuild.n;
bad += citeBuild.bad;
if (bad) {
  console.error(`cli-differential: ${bad} of ${n} runs differ`);
  process.exit(1);
}
console.log(`cli-differential: ${n} runs agree (${ids.length} rules, ${commands.length} commands)`);
