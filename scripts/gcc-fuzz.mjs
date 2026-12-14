#!/usr/bin/env node
// Differential fuzzing of the GCC-style output (packages/cli/src/gcc.ts) against the Rust
// `overfull_cli::gcc::format_gcc` (docs/design/rust-rewrite.md, phase 5).
//
//   cargo build --release -p overfull-cli --example gcc
//   node scripts/gcc-fuzz.mjs [--rounds 2000] [--seed 1]
//
// Exits 1 on the first divergence.

import { spawnSync } from 'node:child_process';
import { registerHooks } from 'node:module';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      if (
        error?.code === 'ERR_MODULE_NOT_FOUND' &&
        (specifier.startsWith('./') || specifier.startsWith('../')) &&
        specifier.endsWith('.js')
      ) {
        return nextResolve(`${specifier.slice(0, -3)}.ts`, context);
      }
      throw error;
    }
  },
});
const { formatGcc, VSCODE_TASKS } = await import('../packages/cli/src/gcc.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 2000);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const pick = (list) => list[Math.floor(random() * list.length)];
const CHECKS = ['build', 'output', 'references', 'accessibility', 'venue'];
const TEXTS = [
  'Overfull \\hbox (3.2pt too wide)',
  'two\nlines\r\nhere',
  'tab\there',
  '‮evil\u0007bell',
  'naïve — ünï',
  '',
  'a'.repeat(40),
  'back`tick`',
];
const FILES = ['main.tex', 'sec/intro.tex', 'refs.bib', '', undefined, 'Äb.tex', 'a\nb.tex'];

function problem() {
  const location = pick([undefined, {}, { file: pick(FILES) }, { page: pick([0, 1, 7]) }]);
  const loc = location && { ...location };
  if (loc && random() < 0.6) loc.line = pick([0, 1, 12, 400]);
  if (loc && random() < 0.5) loc.page = pick([0, 2, 9]);
  if (loc && random() < 0.3 && loc.file === undefined) loc.file = pick(FILES);
  const check = pick(CHECKS);
  const p = {
    rule: pick(['overfull-hbox', 'missing-citation', 'pdf-font', 'x-1']),
    check,
    severity: pick(['error', 'warning', 'info']),
    message: pick(TEXTS),
  };
  if (loc) p.location = loc;
  return p;
}

const reports = [];
for (let i = 0; i < rounds; i++) {
  const checks = [];
  for (const id of CHECKS) {
    if (random() < 0.7) {
      const problems = [];
      const n = Math.floor(random() * 5);
      for (let k = 0; k < n; k++) problems.push({ ...problem(), check: id });
      checks.push({ check: id, status: 'fail', problems });
    }
  }
  reports.push({ tool: 'overfull', version: '1.0.0', status: 'fail', checks });
}

const bin = join(ROOT, 'target', 'release', 'examples', 'gcc');
const run = spawnSync(bin, [], { input: JSON.stringify(reports), maxBuffer: 1 << 30 });
if (run.status !== 0) {
  console.error(`gcc example failed: ${run.stderr}`);
  process.exit(1);
}
const rust = JSON.parse(run.stdout.toString());
for (let i = 0; i < reports.length; i++) {
  const expected = formatGcc(reports[i]);
  if (rust[i] !== expected) {
    console.error(
      `DIVERGENCE case ${i}\nreport: ${JSON.stringify(reports[i])}\nts:   ${JSON.stringify(expected)}\nrust: ${JSON.stringify(rust[i])}`,
    );
    process.exit(1);
  }
}
if (rust[reports.length] !== VSCODE_TASKS) {
  console.error('DIVERGENCE: VSCODE_TASKS');
  process.exit(1);
}
console.log(`gcc-fuzz: ${reports.length} reports agree`);
