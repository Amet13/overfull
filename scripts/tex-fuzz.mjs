#!/usr/bin/env node
// Differential fuzzing of the LaTeX scanning layer: compares the TypeScript
// (packages/core/src/venue/tex.ts) with the Rust module `overfull-venue::tex`
// (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-venue --example tex
//   node scripts/tex-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/tex-fuzz.mjs --capture   rewrite tests/golden/tex/cases.json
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
const { stripComments, readGroup, findCommands, grepTex, citeLocations } = await import(
  '../packages/core/src/venue/tex.ts'
);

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
const bin = join(ROOT, 'target/release/examples/tex');

const FRAGMENTS = [
  '\\usepackage',
  '\\usepackage*',
  '\\RequirePackage',
  '\\author',
  '\\cite',
  '\\citep',
  '\\nocite',
  '\\parencite*',
  '\\textcite',
  '\\citeauthor',
  '\\cites',
  '\\input',
  '\\todo',
  '\\textcolor',
  '\\%',
  '\\\\',
  '\\{',
  '\\}',
  '%',
  '% comment',
  '{',
  '}',
  '[',
  ']',
  ',',
  ', ',
  ' ',
  '\n',
  '\r\n',
  '\n\n',
  'a',
  'b',
  'key1',
  'key2',
  'smith:2020',
  'x',
  'review',
  'red',
  'Ünï',
  '日本語',
  '😀',
  ' ',
  '﻿',
  ' ',
  '　',
  '@',
  'x'.repeat(4090),
  'é'.repeat(2050),
  '😀'.repeat(1030),
];
const text = () => {
  let s = '';
  for (let i = int(14); i > 0; i--) s += pick(FRAGMENTS);
  return s;
};
// Mostly well-formed uses with some noise, so the interesting paths run often.
const use = () =>
  `${pick(['\\cite', '\\citep', '\\usepackage', '\\author', '\\nocite', '\\todo'])}${pick(['', '*', '', 'x'])}${pick(['', ' ', '\n'])}${pick(['', '', '[opt]', '[a][b]', '[x{y]'])}${pick(['', ' ', '\n'])}{${pick(['a', 'a,b', ' a , b ', 'k{x}', '', 'ünï', 'smith:2020, doe'])}}`;
const source = () => {
  const parts = [];
  for (let i = int(6); i > 0; i--) parts.push(chance(0.6) ? use() : text());
  return parts.join(pick(['\n', ' ', '', '% c\n']));
};
const files = () =>
  Array.from({ length: 1 + int(3) }, (_, i) => ({ path: `f${i}.tex`, content: source() }));
const NAMES = [
  ['usepackage'],
  ['usepackage', 'RequirePackage'],
  ['cite', 'citep', 'nocite'],
  ['author'],
  ['todo', 'textcolor'],
];
const PATTERNS = [
  '\\\\todo(?![A-Za-z])',
  '\\\\[a-z]+',
  'key\\d',
  '[Üü]n',
  '\\\\(?:cite|citep)\\{',
  '(?<=\\\\)usepackage',
];

function makeCase() {
  switch (int(6)) {
    case 0:
      return { op: 'strip', text: text() };
    case 1: {
      const t = chance(0.7) ? `${pick(['', 'ab', '😀', '\\'])}{${source()}}${source()}` : text();
      const open = chance(0.8) ? [...t.slice(0, 40)].length : int(t.length + 2);
      let at = t.indexOf('{');
      if (at < 0 || chance(0.2)) at = int(t.length + 1);
      return { op: 'group', text: t, open: chance(0.9) ? at : open };
    }
    case 2:
      return { op: 'commands', files: files(), names: pick(NAMES) };
    case 3:
      return { op: 'grep', files: files(), pattern: pick(PATTERNS) };
    default:
      return {
        op: 'cites',
        files: files(),
        keys: chance(0.6)
          ? null
          : Array.from({ length: int(4) }, () => pick(['a', 'b', 'key1', 'smith:2020', 'ünï'])),
      };
  }
}

function typescript(c) {
  switch (c.op) {
    case 'strip':
      return stripComments(c.text);
    case 'group':
      return readGroup(c.text, c.open);
    case 'commands':
      return findCommands(c.files, c.names);
    case 'grep':
      return grepTex(c.files, new RegExp(c.pattern));
    default:
      return [...citeLocations(c.files, c.keys ?? undefined)].map(([key, v]) => ({ key, ...v }));
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => JSON.parse(JSON.stringify(typescript(c) ?? null)));

if (capture) {
  const file = join(ROOT, 'tests/golden/tex/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 300).map((input, i) => ({ input, output: expected[i] })),
      null,
      1,
    )}\n`,
  );
  console.log(`tex-fuzz: wrote 300 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`tex-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(sortKeys(expected[i]));
  const b = JSON.stringify(sortKeys(got[i]));
  if (a !== b) {
    console.error(
      `tex-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1000)}\nrust: ${b.slice(0, 1000)}`,
    );
    process.exit(1);
  }
}
console.log(`tex-fuzz: ${cases.length} cases agree`);

function sortKeys(v) {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === 'object')
    return Object.fromEntries(
      Object.keys(v)
        .sort()
        .map((k) => [k, sortKeys(v[k])]),
    );
  return v;
}
