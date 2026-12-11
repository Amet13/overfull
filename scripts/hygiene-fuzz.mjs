#!/usr/bin/env node
// Differential fuzzing of the entry hygiene helpers `truncatesAuthors` and
// `unprotectedAcronyms` (packages/core/src/refs/extra.ts) against the Rust module
// `overfull-refs::hygiene` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example hygiene
//   node scripts/hygiene-fuzz.mjs [--rounds 500] [--seed 1]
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
const { truncatesAuthors, unprotectedAcronyms } = await import(
  '../packages/core/src/refs/extra.ts'
);

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 500);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const bin = join(ROOT, 'target/release/examples/hygiene');

const AUTHOR_PARTS = [
  'Vaswani, Ashish',
  'Shazeer, Noam',
  'and',
  'AND',
  'others',
  'Others',
  'et',
  'al',
  'al.',
  'et.',
  'Et',
  'Al.',
  '...',
  '…',
  '..',
  '.',
  ',',
  ' ',
  '\u00a0',
  '\u2003',
  '\ufeff',
  '\u200b',
  '\t',
  '\n',
  '{',
  '}',
  '{Open et al Team}',
  'ſ',
  'K',
  'x',
  'Ünï',
  '😀',
  'and others',
  'et al.',
  'and  others',
];
const TITLE_PARTS = [
  'BERT',
  'GPT-4',
  'ImageNet',
  'LSTM',
  'a',
  'the',
  'Pre-training',
  'of',
  ' ',
  ':',
  '-',
  '$',
  '$x_A B$',
  '{',
  '}',
  '{BERT}',
  '\\alpha',
  '\\&',
  '\\',
  '\\ABC',
  'A',
  'AB',
  'ABC',
  'ABCD',
  'iPhone',
  'x2Y3',
  'é',
  'É',
  '😀',
  'ſ',
  '\u212a',
  'McDonald',
  'NASA',
  ' and ',
  'ΑΒ',
];
const make = () => {
  const n = 1 + int(8);
  const author = int(2) === 0;
  const parts = author ? AUTHOR_PARTS : TITLE_PARTS;
  let a = '';
  for (let i = 0; i < n; i++) a += pick(parts) + (int(3) === 0 ? ' ' : '');
  return { op: author ? 'authors' : 'acronyms', input: { a } };
};
const typescript = (c) =>
  c.op === 'authors' ? truncatesAuthors(c.input.a) : unprotectedAcronyms(c.input.a);

const cases = Array.from({ length: rounds }, make);
const expected = cases.map(typescript);
const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`hygiene-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(expected[i]);
  const b = JSON.stringify(got[i]);
  if (a !== b) {
    console.error(
      `hygiene-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a}\nrust: ${b}`,
    );
    process.exit(1);
  }
}
console.log(`hygiene-fuzz: ${cases.length} cases agree`);
