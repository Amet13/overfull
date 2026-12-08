#!/usr/bin/env node
// Differential fuzzing of the build-log analysis: mutates the corpus logs and compares the
// TypeScript analysis with the Rust one (docs/design/rust-rewrite.md, phase 1).
//
//   cargo build --release -p overfull-log --example analyze
//   node scripts/log-fuzz.mjs [--rounds 200] [--seed 1]
//
// Exits 1 on the first divergence it cannot attribute and prints a reduced case.

import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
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
const originalEmit = process.emit;
process.emit = function quiet(event, warning, ...rest) {
  if (event === 'warning' && warning?.name === 'ExperimentalWarning') return false;
  return originalEmit.call(this, event, warning, ...rest);
};
const { analyzeLog } = await import('../packages/core/src/log/index.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 200);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const pick = (list) => list[Math.floor(random() * list.length)];

const bin = join(ROOT, 'target/release/examples/analyze');
const corpus = readdirSync(join(ROOT, 'corpus'), { withFileTypes: true })
  .filter((d) => d.isDirectory())
  .flatMap((d) => {
    try {
      return [[d.name, readFileSync(join(ROOT, 'corpus', d.name, 'main.log'), 'utf8')]];
    } catch {
      return [];
    }
  });

const MUTATIONS = [
  (lines) => lines.filter(() => random() > 0.1),
  (lines) => lines.slice(0, Math.floor(random() * lines.length)),
  (lines) => lines.flatMap((l) => (random() < 0.05 ? [l, l] : [l])),
  (lines) => lines.map((l) => (random() < 0.05 ? `${l}é€😀` : l)),
  (lines) => lines.map((l) => (random() < 0.1 ? l.slice(0, Math.floor(random() * l.length)) : l)),
  (lines) => lines.map((l) => (random() < 0.05 ? `(${l}` : l)),
  (lines) => lines.map((l) => (random() < 0.05 ? `${l})` : l)),
  (lines) => lines.map((l) => (random() < 0.03 ? l.replace(/\.tex/g, '.TEX') : l)),
  (lines) => lines.map((l) => (random() < 0.05 ? `${l}${'x'.repeat(79 - (l.length % 79))}` : l)),
];

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .filter((k) => value[k] !== undefined)
        .map((k) => [k, canonical(value[k])]),
    );
  }
  return value;
}

let bad = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  const [id, log] = pick(corpus);
  let lines = log.split('\n');
  const applied = [];
  for (let n = 1 + Math.floor(random() * 3); n > 0; n--) {
    const m = Math.floor(random() * MUTATIONS.length);
    applied.push(m);
    lines = MUTATIONS[m](lines);
  }
  const text = lines.join(random() < 0.1 ? '\r\n' : '\n');
  const root = random() < 0.3 ? '/work/project' : undefined;
  const want = canonical(JSON.parse(JSON.stringify(analyzeLog(text, { root }))));
  const run = spawnSync(bin, root ? ['--root', root] : [], { input: text, maxBuffer: 1 << 28 });
  if (run.status !== 0) {
    console.error(`rust failed on ${id} mutations ${applied}: ${run.stderr}`);
    bad++;
    break;
  }
  const got = canonical(JSON.parse(run.stdout.toString()));
  if (JSON.stringify(got) !== JSON.stringify(want)) {
    console.error(`DIVERGENCE on ${id} (mutations ${applied}, root ${root})`);
    const w = want;
    for (const part of ['parsed', 'build', 'output']) {
      if (JSON.stringify(got[part]) !== JSON.stringify(w[part])) {
        console.error(`  differs in ${part}`);
        const a = JSON.stringify(got[part], null, 1).split('\n');
        const b = JSON.stringify(w[part], null, 1).split('\n');
        for (let i = 0; i < Math.max(a.length, b.length); i++) {
          if (a[i] !== b[i]) {
            console.error(`  rust: ${a[i]}\n  ts:   ${b[i]}`);
            break;
          }
        }
      }
    }
    const file = join(mkdtempSync(join(tmpdir(), 'log-fuzz-')), 'case.log');
    writeFileSync(file, text);
    console.error(`  case written to ${file}`);
    bad++;
  }
}
if (bad) process.exit(1);
console.log(`${rounds} mutated logs: Rust and TypeScript agree`);
