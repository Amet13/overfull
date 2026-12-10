#!/usr/bin/env node
// Differential fuzzing of the reference text normalization: compares the TypeScript
// (packages/core/src/refs/normalize.ts) with the Rust module `overfull-refs::normalize`
// (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example normalize
//   node scripts/normalize-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/normalize-fuzz.mjs --capture   rewrite tests/golden/refs/normalize.json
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
const N = await import('../packages/core/src/refs/normalize.ts');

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
const bin = join(ROOT, 'target/release/examples/normalize');

const FRAGMENTS = [
  'Deep',
  'learning',
  'for',
  'the',
  'of',
  'Graph',
  'neural networks',
  'A Survey',
  'Attention Is All You Need',
  ': ',
  '? ',
  '. ',
  '! ',
  ' - ',
  ' — ',
  '—',
  ' – ',
  ' ',
  '  ',
  '\n',
  '\t',
  ' ',
  '﻿',
  ',',
  '-',
  '\\alpha',
  '$\\alpha$',
  '$\\varepsilon$',
  '$$x^2$$',
  '$${{\\mathrm {Latent}}Out}$$',
  '$',
  '{',
  '}',
  '{B}ayesian',
  '{\\"o}',
  "\\'e",
  '\\&',
  '\\emph{x}',
  '\\textbf{bold}',
  '~',
  '--',
  '---',
  '<i>x</i>',
  '<sub>2</sub>',
  '<b>',
  '</b>',
  '<<b>i>',
  '<',
  '>',
  '<![CDATA[',
  ']]>',
  '<![CDATA[x < y]]>',
  '&amp;',
  '&lt;i&gt;',
  '&nbsp;',
  '&NBSP;',
  '&quot;',
  '&apos;',
  '&gt;',
  '&constructor;',
  '&toString;',
  '&hasOwnProperty;',
  '&unknown;',
  '&#38;',
  '&#x26;',
  '&#X41;',
  '&#xD800;',
  '&#55357;',
  '&#1114112;',
  '&#99999999999999999999;',
  '&#xFFFFFFFFFFFFFFFFFFFF;',
  '&#0;',
  '&#x1F600;',
  '&',
  ';',
  'α',
  'β',
  'ο',
  'ς',
  'ϑ',
  'ϕ',
  'Σ',
  'ΑΣ',
  'ß',
  'ø',
  'Æ',
  'œ',
  'Ł',
  'Ð',
  'Þ',
  'ı',
  'İ',
  'ŋ',
  'ﬁ',
  'ｆｕｌｌ',
  '²',
  'é',
  'é',
  'Ünï',
  'Müller',
  'Erd{\\H{o}}s',
  'García Márquez',
  'van der Aalst',
  'de la Cruz',
  'Jr',
  'Smith Jr.',
  'Привет',
  'مرحبا',
  '日本語',
  '深層学習',
  'ひらがな',
  'カタカナ',
  '😀',
  ' ',
  ' ',
  'K',
  'ſ',
  '2020',
  '3D',
  'x'.repeat(200),
];
const text = (max = 10) => {
  let s = '';
  for (let i = 1 + int(max); i > 0; i--) s += pick(FRAGMENTS) + (chance(0.5) ? ' ' : '');
  return s;
};
const title = () => {
  const words = Array.from({ length: 1 + int(9) }, () => pick(FRAGMENTS.slice(0, 8)));
  if (chance(0.4)) words.splice(1 + int(words.length), 0, pick([':', '?', ' -', ' —', '.']));
  return words.join(' ');
};
// A record title that is a variation of the bib title, so scores between 0 and 1 are common.
const vary = (t) => {
  const words = t.split(' ');
  switch (int(6)) {
    case 0:
      return t;
    case 1:
      return words.slice(0, 1 + int(words.length)).join(' ');
    case 2:
      return `${t}: ${title()}`;
    case 3:
      return words.filter(() => chance(0.7)).join(' ');
    case 4:
      return t.toUpperCase();
    default:
      return text(4);
  }
};

function makeCase() {
  switch (int(14)) {
    case 0:
      return { op: 'stripTags', a: text() };
    case 1:
      return {
        op: 'codePoint',
        n: pick([
          0,
          65,
          0xd7ff,
          0xd800,
          0xdfff,
          0xe000,
          0x10ffff,
          0x110000,
          2 ** 40,
          int(0x120000),
        ]),
      };
    case 2:
      return { op: 'stripCdata', a: text() };
    case 3:
      return { op: 'numericEntities', a: text() };
    case 4:
      return { op: 'stripMarkup', a: text() };
    case 5:
      return { op: 'foldText', a: text() };
    case 6:
      return { op: 'asciiTitle', a: text() };
    case 7:
      return { op: 'normalizeTitle', a: text(), tex: chance(0.6) };
    case 8:
    case 9: {
      const a = chance(0.7) ? title() : text();
      return { op: 'similarity', a, b: chance(0.7) ? vary(a) : text() };
    }
    case 10:
      return { op: 'foldName', a: text(4) };
    default: {
      const a = text(3);
      return {
        op: 'namesMatch',
        a: chance(0.5) ? N.foldName(a) : a,
        b: chance(0.5) ? N.foldName(text(3)) : text(3),
      };
    }
  }
}

function typescript(c) {
  switch (c.op) {
    case 'stripTags':
      return N.stripTags(c.a);
    case 'codePoint':
      return N.codePointText(c.n);
    case 'stripCdata':
      return N.stripCdata(c.a);
    case 'numericEntities':
      return N.decodeNumericEntities(c.a);
    case 'stripMarkup':
      return N.stripMarkup(c.a);
    case 'foldText':
      return N.foldText(c.a);
    case 'asciiTitle':
      return N.asciiNormalizeTitle(c.a);
    case 'normalizeTitle':
      return N.normalizeTitle(c.a, c.tex);
    case 'similarity':
      return N.titleSimilarity(c.a, c.b);
    case 'foldName':
      return N.foldName(c.a);
    default:
      return N.namesMatch(c.a, c.b);
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map(typescript);

if (capture) {
  const file = join(ROOT, 'tests/golden/refs/normalize.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 600).map((input, i) => ({ input, output: expected[i] })),
      null,
      1,
    )}\n`,
  );
  console.log(`normalize-fuzz: wrote 600 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`normalize-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(expected[i]);
  const b = JSON.stringify(got[i]);
  if (a !== b) {
    console.error(
      `normalize-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1000)}\nrust: ${b.slice(0, 1000)}`,
    );
    process.exit(1);
  }
}
console.log(`normalize-fuzz: ${cases.length} cases agree`);
