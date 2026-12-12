#!/usr/bin/env node
// Differential fuzzing of the measured PDF checks (`pdfimages -list` parser, low-resolution-image,
// figure-text-too-small, type3-font, figure settings) between the TypeScript (packages/core/src/pdf)
// and the Rust crate `overfull-pdf` (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-pdf --example measured
//   node scripts/measured-fuzz.mjs [--rounds 200] [--seed 1]
//   node scripts/measured-fuzz.mjs --capture   rewrite tests/golden/pdf/measured.json
//
// Exits 1 on the first divergence and writes the case to a new temporary directory.

import { spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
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
const {
  imageRules,
  smallTextRules,
  type3Rules,
  parsePdfimages,
  lowResolutionImageProblems,
  smallTextProblems,
  type3FontProblems,
  measuredPdfProblems,
} = await import('../packages/core/src/pdf/index.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const capture = process.argv.includes('--capture');
const rounds = capture ? Math.max(arg('--rounds', 700), 600) : arg('--rounds', 200);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const bin = join(ROOT, 'target/release/examples/measured');

const HEADER =
  'page   num  type   width height color comp bpc  enc interp  object ID x-ppi y-ppi size ratio\n' +
  '--------------------------------------------------------------------------------------------\n';
const ODD_NUMBERS = [
  '0x10',
  '0X1f',
  '1e2',
  '1E3',
  '12.5',
  '.5',
  '5.',
  '+7',
  '-3',
  'abc',
  'Infinity',
  '-Infinity',
  'NaN',
  '1,5',
  '0b101',
  '0o17',
  '0x',
  '1e',
  '１２',
  '1_0',
  '00012',
  '-0',
  '9999999999999999999',
];
const KINDS = ['image', 'image', 'image', 'image', 'mask', 'smask', 'stencil', 'Image', ''];
const PPI = [72, 96, 100, 110, 149, 149.5, 150, 151, 200, 300, 600, 72.4, 71.5];
const SIZES = [32, 100, 101, 99, 400, 640, 800, 1200, 1600, 10000];

// A page that is not a whole number cannot be held by `Location::page` (u32) in Rust; pdfimages never prints one.
const ODD_PAGES = ['0x10', '0X1f', '1e2', '+7', '00012', '0b101', '0o17', 'abc', 'Infinity', '1,5'];
function row() {
  const num = (n) => (random() < 0.04 ? pick(ODD_NUMBERS) : String(n));
  const kind = pick(KINDS);
  const f = [
    random() < 0.04 ? pick(ODD_PAGES) : String(1 + int(12)),
    String(int(30)),
    kind || 'image',
    num(pick(SIZES)),
    num(pick(SIZES)),
    pick(['rgb', 'gray', 'cmyk', 'icc']),
    '3',
    '8',
    pick(['jpeg', 'image', 'ccitt']),
    'no',
    String(int(40)),
    '0',
    num(pick(PPI)),
    num(pick(PPI)),
    `${int(900)}K`,
    `${int(100)}%`,
  ];
  if (random() < 0.05) f.splice(int(f.length), 1);
  if (random() < 0.03) f.push('extra');
  const sp = random() < 0.1 ? pick(['\t', ' ', '  ', ' ']) : '  ';
  return f.join(sp);
}

function imagesText() {
  const lines = [];
  for (let i = int(14); i > 0; i--) lines.push(row());
  let head = HEADER;
  const m = random();
  if (m < 0.05) head = '';
  else if (m < 0.1) head = head.replace('----', '---');
  else if (m < 0.15) head = `Syntax Error: x\n${head}`;
  else if (m < 0.2) head = head.replace(/-+\n$/, '---- ---- --\n');
  else if (m < 0.23) head = head.replace(/\n$/, '  \n');
  if (random() < 0.05) lines.splice(int(lines.length + 1), 0, pick(['', '   ', 'x y z']));
  return head + lines.join(pick(['\n', '\n', '\n', '\r\n'])) + (random() < 0.7 ? '\n' : '');
}

const NAMES = ['', 'ABC+Foo', 'Bar', 'DejaVuSans', 'Ünï', '😀', 'F1', 'F2', 'F3', 'F4', 'F5', 'F6'];
const FONT_KINDS = [
  'Type 3',
  'Type 3',
  'type 3',
  'TYPE3',
  'Type  3',
  'Type 1C',
  'CID Type 0C',
  'Type 30',
  ' Type 3',
  'Type 3 ',
  'Type 3',
  'Type\n3',
  'TrueType',
  '',
];
function fonts() {
  if (random() < 0.3) return undefined;
  return Array.from({ length: int(9) }, () => ({
    name: pick(NAMES),
    type: pick(FONT_KINDS),
    embedded: random() < 0.5,
    subset: random() < 0.5,
    unicode: random() < 0.5,
  }));
}

const SIZES_PT = [0, 3.8, 4, 4.1, 4.5, 4.9, 4.999, 5, 5.5, 5.9, 6, 6.5, 6.9, 7, -1, 1e-7, 2.5];
const TEXTS = ['x', 'label', '0.5', 'α', '😀', 'a"b', 'a\\b', '', '<b>'];
function pages() {
  return Array.from({ length: 1 + int(5) }, (_, i) => {
    const page = {
      number: random() < 0.8 ? i + 1 : 1 + int(30),
      text: '',
      widthMm: 210,
      heightMm: 297,
    };
    if (random() < 0.7)
      page.smallText = Array.from({ length: int(6) }, () => ({
        sizePt: pick(SIZES_PT),
        text: pick(TEXTS),
      }));
    return page;
  });
}

function opts() {
  const o = {};
  if (random() < 0.3) o.minDpi = pick([0, 72, 72.5, 100, 149.5, 150, 200, 300, 1e3, 1e-3]);
  if (random() < 0.3) o.minTextPt = pick([0, 3, 4.5, 5, 5.5, 6, 7, 100]);
  if (random() < 0.4) o.severity = pick(['warn', 'error', 'off']);
  return o;
}

const wellFormed = (v) =>
  JSON.parse(JSON.stringify(v), (_k, x) => (typeof x === 'string' ? x.toWellFormed() : x));

function oracle(c) {
  const images = parsePdfimages(c.images);
  const pageList = c.facts.pages;
  const facts = { ...c.facts, pages: pageList, images };
  const cleanOpts = c.opts;
  return wellFormed({
    images,
    type3: type3FontProblems(facts),
    low: lowResolutionImageProblems(facts, cleanOpts),
    small: smallTextProblems(facts, cleanOpts.minTextPt),
    measured: measuredPdfProblems(facts, cleanOpts),
  });
}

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

const cases = [];
let bad = 0;
let withLow = 0;
let withSmall = 0;
let withType3 = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  const list = pages();
  const c = wellFormed({
    images: imagesText(),
    facts: {
      pageCount: list.length,
      pages: list,
      info: {},
      xmp: {},
      tagged: false,
      hasStructTree: false,
      figures: [],
      ...(() => {
        const f = fonts();
        return f ? { fonts: f } : {};
      })(),
    },
    opts: opts(),
  });
  const want = oracle(c);
  if (want.low.length) withLow++;
  if (want.small.length) withSmall++;
  if (want.type3.length) withType3++;
  if (capture) {
    cases.push({ input: c, expected: want });
    continue;
  }
  const run = spawnSync(bin, [], { input: JSON.stringify(c), maxBuffer: 1 << 28 });
  if (run.status !== 0) {
    console.error(`rust failed: ${run.stderr}`);
    bad++;
    break;
  }
  const got = JSON.parse(run.stdout.toString());
  if (JSON.stringify(canon(got)) !== JSON.stringify(canon(want))) {
    const file = join(mkdtempSync(join(tmpdir(), 'measured-fuzz-')), 'case.json');
    writeFileSync(file, JSON.stringify(c, null, 1));
    console.error(`DIVERGENCE in round ${round}; case written to ${file}`);
    console.error(
      `  rust: ${JSON.stringify(got).slice(0, 1500)}\n  ts:   ${JSON.stringify(want).slice(0, 1500)}`,
    );
    bad++;
  }
}
if (bad) process.exit(1);
if (capture) {
  const out = join(ROOT, 'tests/golden/pdf/measured.json');
  const rules = wellFormed([...type3Rules, ...imageRules, ...smallTextRules]);
  writeFileSync(out, `${JSON.stringify({ rules, cases: cases.slice(0, 250) }, null, 1)}\n`);
  console.log(`measured-fuzz: wrote ${Math.min(cases.length, 250)} cases to ${out}`);
} else {
  console.log(
    `measured-fuzz: ${rounds} rounds agree (${withLow} low-res, ${withSmall} small text, ${withType3} type 3)`,
  );
}
