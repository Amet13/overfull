#!/usr/bin/env node
// Differential fuzzing of the PDF text checks: generates page texts and `pdffonts` tables and
// compares the TypeScript (packages/core/src/pdf) with the Rust crate `overfull-pdf`
// (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-pdf --example output
//   node scripts/pdf-fuzz.mjs [--rounds 200] [--seed 1]
//
// Exits 1 on the first divergence and writes the case to a new temporary directory.

import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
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
const { pdfOutputProblems, parsePdffonts } = await import('../packages/core/src/pdf/index.ts');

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
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const bin = join(ROOT, 'target/release/examples/output');

const WORDS = [
  'Figure',
  'figure',
  'FIGURE',
  'Fig.',
  'Figs.',
  'Table',
  'Tab.',
  'Section',
  'Sec.',
  'Chapter',
  'Appendix',
  'Eq.',
  'Eqs.',
  'Algorithm',
  'Theorem',
  'Lemma',
  'p.',
  'pp.',
  'Page',
  'Step',
  '§',
  'Footnote',
  'xFigure',
  'éFigure',
  'ſ',
  'K',
];
const PROSE = [
  'see',
  'See',
  'in',
  'of',
  'and',
  'or',
  'to',
  'cf.',
  'with',
  'as',
  'per',
  'also',
  'shows',
  'is',
  'the',
  'a',
  'x',
  'const',
  'results',
  'summarizes',
  'summarises',
  'gives',
  'weather',
];
const SPACES = [' ', ' ', ' ', '\n', '\t', ' ', '~', ' ', '﻿', ' ', '\r', '  '];
const QQ = [
  '??',
  '??',
  '(??)',
  '?',
  '???',
  '[?]',
  '[?, ?]',
  '[?;?]',
  '[ ? ]',
  '[?,]',
  '(?)',
  '?? ??',
];
const PUNCT = ['', '', '.', ',', ';', ':', ')', ']', '(', '[', '-', '!'];
const FILLER = ['text', 'é', 'ß', 'こんにちは', '😀', 'x', '12', 'a_b', 'Ω'];

function pageText() {
  const parts = [];
  for (let i = 1 + int(14); i > 0; i--) {
    const m = random();
    if (m < 0.3) parts.push(pick(WORDS), pick(SPACES), pick(QQ), pick(PUNCT));
    else if (m < 0.55) parts.push(pick(PROSE), pick(SPACES), pick(QQ), pick(PUNCT));
    else if (m < 0.7) parts.push(pick(QQ), pick(SPACES), pick(PROSE));
    else if (m < 0.8) parts.push(pick(FILLER).repeat(int(12)), pick(QQ));
    else parts.push(pick(FILLER));
    parts.push(pick(SPACES));
  }
  if (random() < 0.3) parts.push('a'.repeat(int(80)), ' ', pick(QQ));
  return parts.join('');
}

const fixture = readFileSync(
  join(ROOT, 'packages/core/test/fixtures/pdf/tagged.pdffonts.txt'),
  'utf8',
);
function fontsText() {
  let text = fixture;
  const lines = text.split('\n');
  const sep = lines.findIndex((l) => /^-{4,}/.test(l));
  for (let i = int(5); i > 0; i--) {
    const at = sep + 1 + int(Math.max(1, lines.length - sep - 1));
    const m = random();
    if (m < 0.2) lines[at] = `${'N'.repeat(20 + int(40))}${lines[at] ?? ''}`;
    else if (m < 0.35) lines[at] = `${pick(['é', '😀', 'ü', '字'])}${lines[at] ?? ''}`;
    else if (m < 0.5) lines[at] = (lines[at] ?? '').replace(/yes|no/, pick(['yes', 'no', 'YES']));
    else if (m < 0.65) lines.splice(at, 0, pick(['', '   ', 'x y', 'a b c d e f']));
    else if (m < 0.8) lines[at] = (lines[at] ?? '').slice(int(30));
    else if (m < 0.9 && sep >= 0)
      lines[sep] = pick(['----', '---- ----', '---- ---- ----', lines[sep]]);
    else lines.splice(at, 1);
  }
  text = lines.join(pick(['\n', '\n', '\r\n']));
  return random() < 0.1 ? pick(['', 'Syntax Error: x', 'a\n----- ----\nb']) : text;
}

function facts(pages) {
  return {
    pageCount: pages.length,
    pages: pages.map((text, i) => ({
      number: i + 1 + int(3) * 10,
      text,
      widthMm: 210,
      heightMm: 297,
    })),
    info: {},
    xmp: {},
    tagged: false,
    hasStructTree: false,
    figures: [],
  };
}

const wellFormed = (v) =>
  JSON.parse(JSON.stringify(v), (_k, x) => (typeof x === 'string' ? x.toWellFormed() : x));

let bad = 0;
let withProblems = 0;
let withFonts = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  const pages = Array.from({ length: 1 + int(3) }, pageText);
  const fonts = Array.from({ length: 1 + int(3) }, fontsText);
  // Real input is process output decoded as UTF-8, so it never holds a lone surrogate;
  // slicing in the mutator can make one, and JSON cannot carry it to Rust.
  const c = wellFormed({ facts: facts(pages), fonts });
  const want = wellFormed({
    problems: pdfOutputProblems(c.facts),
    fonts: c.fonts.map((f) => parsePdffonts(f)),
  });
  const run = spawnSync(bin, [], { input: JSON.stringify(c), maxBuffer: 1 << 28 });
  if (run.status !== 0) {
    console.error(`rust failed: ${run.stderr}`);
    bad++;
    break;
  }
  const got = JSON.parse(run.stdout.toString());
  if (want.problems.length > 0) withProblems++;
  if (want.fonts.some((f) => f.length > 0)) withFonts++;
  // Key order inside a problem is not part of the contract: compare as sorted JSON.
  const canon = (v) =>
    Array.isArray(v)
      ? v.map(canon)
      : v && typeof v === 'object'
        ? Object.fromEntries(
            Object.keys(v)
              .sort()
              .map((k) => [k, canon(v[k])]),
          )
        : v;
  if (JSON.stringify(canon(got)) !== JSON.stringify(canon(want))) {
    const file = join(mkdtempSync(join(tmpdir(), 'pdf-fuzz-')), 'case.json');
    writeFileSync(file, JSON.stringify(c, null, 1));
    console.error(`DIVERGENCE in round ${round}; case written to ${file}`);
    console.error(
      `  rust: ${JSON.stringify(got).slice(0, 1500)}\n  ts:   ${JSON.stringify(want).slice(0, 1500)}`,
    );
    bad++;
  }
}
if (bad) process.exit(1);
console.log(
  `pdf-fuzz: ${rounds} rounds agree (${withProblems} with problems, ${withFonts} with fonts)`,
);
