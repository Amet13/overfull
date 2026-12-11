#!/usr/bin/env node
// Differential fuzzing of the cache keys, lifetimes and freshness of the reference lookups
// (packages/core/src/refs/cache.ts) and of the SHA-256 (sha256.ts) against the Rust module
// `overfull-refs::cache` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example cache
//   node scripts/cache-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/cache-fuzz.mjs --capture   rewrite tests/golden/refs/cache.json
//
// Exits 1 on the first divergence.

import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join, resolve } from 'node:path';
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
const { doiCacheKey, arxivCacheKey, titleCacheKey, cacheMaxAge, isFresh } = await import(
  '../packages/core/src/refs/cache.ts'
);
const { sha256Hex } = await import('../packages/core/src/refs/sha256.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 500);
const capture = process.argv.includes('--capture');
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const chance = (p) => random() < p;
const bin = join(ROOT, 'target/release/examples/cache');

const TEXTS = [
  '10.1000/ABC.def',
  '10.1145/3292500.3330701',
  'Ünïcödé İSTANBUL ΣΑΣ',
  '1706.03762v5',
  '1706.03762',
  'v1v2',
  'hep-th/9901001v12',
  'math.GT/0309136v',
  'v',
  '12',
  '',
  'x1v٣',
  'Attention is all you need',
  'The {B}ayesian $\\alpha$ approach',
  'Müller & <Gödel>',
  '日本語 😀',
  'a'.repeat(200),
];
const text = () => pick(TEXTS) + (chance(0.3) ? pick(TEXTS) : '');
const num = () => pick([0, 1, 2, 7, 30, 0.5, 1e-7, 1e21, -3, 365, int(100), 1.5, 123456789.123]);
const NOW = 1_800_000_000_000;

const makeCase = () => {
  const roll = int(8);
  if (roll === 0) return { op: 'doi', input: { a: text() } };
  if (roll === 1) return { op: 'arxiv', input: { a: text() } };
  if (roll === 2) {
    const input = { a: text() };
    if (chance(0.7)) input.year = pick([2017, 2020, 0, -1, 1e21, 1e-7, 2020.5, 1999]);
    if (chance(0.5)) input.isTex = chance(0.5);
    return { op: 'title', input };
  }
  const option = () => {
    const roll2 = int(5);
    if (roll2 === 0) return undefined;
    if (roll2 === 1) return num();
    const o = {};
    if (chance(0.7)) o.negative = num();
    if (chance(0.7)) o.positive = num();
    return o;
  };
  if (roll === 3) {
    const input = {};
    const o = option();
    if (o !== undefined) input.option = o;
    return { op: 'max-age', input };
  }
  if (roll === 4 || roll === 5) {
    const input = { negative: chance(0.5), now: NOW };
    const o = option();
    if (o !== undefined) input.option = o;
    const at = int(5);
    if (at === 0) input.cachedAt = null;
    else if (at === 1) input.cachedAt = 'x';
    else if (at > 1) input.cachedAt = NOW - Math.floor(random() * 40 * 86_400_000);
    return { op: 'fresh', input };
  }
  return { op: 'sha256', input: { a: text().repeat(chance(0.2) ? 1 + int(40) : 1) } };
};

const typescript = (c) => {
  const i = c.input;
  switch (c.op) {
    case 'doi':
      return doiCacheKey(i.a);
    case 'arxiv':
      return arxivCacheKey(i.a);
    case 'title':
      return titleCacheKey(i.a, i.year, i.isTex);
    case 'max-age':
      return cacheMaxAge(i.option);
    case 'fresh':
      return isFresh(i.cachedAt, i.negative, cacheMaxAge(i.option), i.now);
    case 'sha256':
      return sha256Hex(i.a);
    default:
      throw new Error(c.op);
  }
};

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map(typescript);

if (capture) {
  const file = join(ROOT, 'tests/golden/refs/cache.json');
  mkdirSync(dirname(file), { recursive: true });
  const chosen = cases.map((input, i) => ({ input, output: expected[i] ?? null })).slice(0, 700);
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`cache-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`cache-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(expected[i] ?? null);
  const b = JSON.stringify(got[i]);
  if (a !== b) {
    console.error(
      `cache-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`cache-fuzz: ${cases.length} cases agree`);
