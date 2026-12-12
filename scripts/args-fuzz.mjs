#!/usr/bin/env node
// Differential fuzz of the Rust argument parser (crates/overfull-cli/src/args.rs) against Node's
// strict util.parseArgs, which packages/cli/src/args.ts uses: the same options, random argument
// lists, equal values, positionals and error messages (cut at ". To specify", as the CLI does).
//
//   cargo build --release -p overfull-cli --example parse && node scripts/args-fuzz.mjs [--rounds N] [--seed S]

import { spawnSync } from 'node:child_process';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const flag = (n, d) => {
  const i = process.argv.indexOf(n);
  return i > 0 ? Number(process.argv[i + 1]) : d;
};
const rounds = flag('--rounds', 20000);
let seed = flag('--seed', 1);
const rnd = (n) => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return seed % n;
};
const options = {
  help: { type: 'boolean', short: 'h' },
  json: { type: 'boolean' },
  all: { type: 'boolean', short: 'a' },
  out: { type: 'string', short: 'o' },
  base: { type: 'string' },
  tag: { type: 'string', multiple: true },
  n: { type: 'string', short: 'n' },
};
const atoms = [
  '--json',
  '--help',
  '--all',
  '--out',
  '--base',
  '--tag',
  '--n',
  '-h',
  '-a',
  '-o',
  '-n',
  '-x',
  '-',
  '--',
  '---',
  '--out=x',
  '--out=',
  '--json=1',
  '--tag=a',
  '--=x',
  '--x=1',
  '-ah',
  '-ao',
  '-oa',
  '-ofile',
  '-n1',
  '-ha=1',
  '-o=x',
  '-a=1',
  '--base=-x',
  '-1',
  'file',
  'a b',
  '',
  '=',
  '--h',
  '-é',
  '--é=1',
  '-ahn',
  '-nho',
  '-hn5',
  '-aoh',
  '-aox',
  '-hoa',
  '-ao=1',
];
const cases = Array.from({ length: rounds }, () =>
  Array.from({ length: rnd(5) }, () => atoms[rnd(atoms.length)]),
);
const expected = cases.map((args) => {
  try {
    const { values, positionals } = parseArgs({
      args,
      options,
      allowPositionals: true,
      strict: true,
    });
    return { values, positionals };
  } catch (err) {
    return { error: err.message.replace(/\. To specify.*$/s, '') };
  }
});
const sort = (o) =>
  o && typeof o === 'object' && !Array.isArray(o)
    ? Object.fromEntries(
        Object.keys(o)
          .sort()
          .map((k) => [k, sort(o[k])]),
      )
    : o;
const bin = process.env.OVERFULL_PARSE || join(ROOT, 'target/release/examples/parse');
const r = spawnSync(bin, [], {
  input: cases.map((c) => JSON.stringify(c)).join('\n') + '\n',
  encoding: 'utf8',
  maxBuffer: 1 << 28,
});
if (r.error || r.status !== 0) {
  console.error(`args-fuzz: cannot run ${bin}: ${r.error?.message ?? r.stderr}`);
  process.exit(2);
}
const got = r.stdout
  .trim()
  .split('\n')
  .map((l) => JSON.parse(l));
let bad = 0;
for (let i = 0; i < cases.length; i++) {
  if (JSON.stringify(sort(got[i])) !== JSON.stringify(sort(expected[i]))) {
    if (bad++ < 5)
      console.error(
        `args-fuzz: ${JSON.stringify(cases[i])}\n  node: ${JSON.stringify(expected[i])}\n  rust: ${JSON.stringify(got[i])}`,
      );
  }
}
if (bad) {
  console.error(`args-fuzz: ${bad} of ${cases.length} differ`);
  process.exit(1);
}
console.log(`args-fuzz: ${cases.length} argument lists agree`);
