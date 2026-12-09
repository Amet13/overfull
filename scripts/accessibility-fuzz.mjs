#!/usr/bin/env node
// Differential fuzzing of the accessibility check: generates PDF facts, veraPDF results and
// options and compares the TypeScript (packages/core/src/pdf/accessibility.ts) with the Rust
// crate `overfull-pdf` (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-pdf --example accessibility
//   node scripts/accessibility-fuzz.mjs [--rounds 300] [--seed 1]
//   node scripts/accessibility-fuzz.mjs --capture   rewrite tests/golden/accessibility/cases.json
//
// The Rust side takes the LaTeX source scan (`figureAltSourceProblems`) precomputed, because
// the LaTeX scanning layer is not ported yet. Exits 1 on the first divergence.

import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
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
const { accessibilityCheck, figureAltSourceProblems } = await import(
  '../packages/core/src/pdf/index.ts'
);

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 300);
const capture = process.argv.includes('--capture');
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const chance = (p) => random() < p;
const bin = join(ROOT, 'target/release/examples/accessibility');

const NAMES = ['Helvetica', 'CMR10', '', 'Ünï', 'A+B', 'Times-Roman', 'F1', 'F2', 'F3', 'F4'];
const ALTS = [
  undefined,
  undefined,
  '',
  ' ',
  'fig.pdf',
  'figs/a b.png',
  'dir\\x-1.JPG',
  'x.jpeg',
  'a.svg',
  'ſ.svg',
  'plot.tiff',
  'image.PNG ',
  '.png',
  'a..eps',
  'A bar chart of latency',
  'chart.pdf extra',
  'é.png',
  'x.tif',
  'a.webp',
  'b.bmp',
  'c.gif',
];
const CLAUSES = [
  '8.2.5.26',
  '8.2.5.2',
  '7.1',
  '7.18.1',
  '7.1.1',
  '5',
  '8.4.4.1',
  '1.2.3',
  '7.1 ',
  'KLM 1',
  '',
  '..',
  'x_y.z',
  'İ.9',
];
const SPECS = ['ISO 14289-1:2014', 'ISO 14289-2:2024', 'WCAG', ''];
const DESCS = [
  'Content is neither marked as Artifact nor tagged as real content',
  'Figure\n  tag   without\talternate text',
  'x',
  ' padded  ',
  'Ünï  codé',
];
const CONTEXTS = [
  'root/document[0]/pages[0](1 0 obj PDPage)/contentStream[0]',
  'root/document[0]/pages[3](9 0 obj PDPage)',
  'root/document[0]',
  '',
  'ctx',
];

function facts() {
  const pages = 1 + int(3);
  const f = {
    pageCount: pages,
    pages: Array.from({ length: pages }, (_, i) => ({
      number: i + 1,
      text: '',
      widthMm: 210,
      heightMm: 297,
    })),
    info: {},
    xmp: {},
    tagged: chance(0.6),
    hasStructTree: chance(0.6),
    figures: Array.from({ length: int(5) }, () => {
      const fig = { page: 1 + int(3) };
      const alt = pick(ALTS);
      if (alt !== undefined) fig.alt = alt;
      return fig;
    }),
  };
  if (chance(0.7)) f.language = pick(['en-US', 'de', '']);
  if (chance(0.7)) f.title = pick(['Title', 'Ünï', '']);
  if (chance(0.4)) f.displayDocTitle = chance(0.5);
  if (chance(0.4)) f.pdfua = pick([1, 2, 0]);
  if (chance(0.7)) {
    f.fonts = Array.from({ length: int(9) }, () => ({
      name: pick(NAMES),
      type: 'Type 1',
      embedded: chance(0.5),
      subset: false,
      unicode: false,
    }));
  }
  return f;
}

function failure() {
  const f = {
    specification: pick(SPECS),
    clause: pick(CLAUSES),
    description: pick(DESCS),
    failedChecks: pick([1, 1, 2, 5, 13, 1.5, 0]),
    contexts: Array.from({ length: int(3) }, () => pick(CONTEXTS)),
  };
  if (chance(0.7)) f.testNumber = pick([1, 2, 3, 7]);
  if (chance(0.7)) f.pages = [...new Set(Array.from({ length: int(12) }, () => 1 + int(14)))];
  return f;
}

function vera() {
  const failures = Array.from({ length: int(chance(0.2) ? 14 : 5) }, failure);
  const v = { compliant: failures.length === 0 && chance(0.7), failures };
  if (chance(0.1)) v.error = pick(['PDF parse error', '', 'boom']);
  return v;
}

const TEX = [
  '\\includegraphics[width=3cm]{figs/a.pdf}',
  '\\includegraphics[alt={A chart}]{figs/b.pdf}',
  '\\includegraphics[artifact]{x}',
  '% \\includegraphics{c}',
  '\\begin{tikzpicture}',
  '\\begin{tikzpicture}[alt={Nodes}]',
  '\\begin{tikzpicture} [scale=2]',
  'text é 😀 \\begin{tikzpicture}[x]',
  '\\includegraphics{ünï/d.png}',
  'plain line',
];

function options(level) {
  const o = { level };
  const r = random();
  if (r < 0.15) o.verapdf = null;
  else if (r < 0.8) o.verapdf = vera();
  if (chance(0.3)) o.buildFailed = true;
  if (o.verapdf === null && chance(0.5)) {
    o.verapdfNotRun = {};
    if (chance(0.6)) o.verapdfNotRun.couldRun = chance(0.7);
    if (chance(0.4)) o.verapdfNotRun.message = pick(['no docker', '']);
    if (chance(0.4)) o.verapdfNotRun.fix = pick(['install it', '']);
  }
  if (chance(0.4)) {
    o.texFiles = Array.from({ length: 1 + int(2) }, (_, i) => ({
      path: `s${i}.tex`,
      content: Array.from({ length: 1 + int(8) }, () => pick(TEX)).join('\n'),
    }));
  }
  return o;
}

const wellFormed = (v) =>
  JSON.parse(JSON.stringify(v), (_k, x) => (typeof x === 'string' ? x.toWellFormed() : x));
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

function build(c) {
  const sev = c.level === 'required' ? 'error' : 'warning';
  const opts = { ...c };
  delete opts.facts;
  delete opts.sourceFigureProblems;
  const input = { ...c };
  input.sourceFigureProblems = c.texFiles?.length ? figureAltSourceProblems(c.texFiles, sev) : [];
  delete input.texFiles;
  return {
    input: wellFormed(input),
    want: wellFormed(accessibilityCheck(c.facts, opts)),
  };
}

if (capture) {
  // A handful of named cases for the Rust unit test, written from the TypeScript.
  const cases = [];
  for (let i = 0; i < 40; i++) {
    const level = pick(['required', 'recommended', 'required']);
    const c = { facts: facts(), ...options(level) };
    const { input, want } = build(c);
    cases.push({ input, want });
  }
  const out = join(ROOT, 'tests/golden/accessibility/cases.json');
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, `${JSON.stringify(cases, null, 1)}\n`);
  console.log(`accessibility-fuzz: wrote ${cases.length} cases to ${out}`);
  process.exit(0);
}

let bad = 0;
let withVera = 0;
let grouped = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  const level = pick(['required', 'recommended', 'required', 'off']);
  const c = { facts: facts(), ...options(level) };
  const { input, want } = build(c);
  const run = spawnSync(bin, [], { input: JSON.stringify(input), maxBuffer: 1 << 28 });
  if (run.status !== 0) {
    console.error(`rust failed: ${run.stderr}`);
    bad++;
    break;
  }
  const got = JSON.parse(run.stdout.toString());
  if (c.verapdf) withVera++;
  if (want.problems.some((p) => p.related)) grouped++;
  if (JSON.stringify(canon(got)) !== JSON.stringify(canon(want))) {
    const file = join(mkdtempSync(join(tmpdir(), 'accessibility-fuzz-')), 'case.json');
    writeFileSync(file, JSON.stringify(input, null, 1));
    console.error(`DIVERGENCE in round ${round}; case written to ${file}`);
    console.error(
      `  rust: ${JSON.stringify(got).slice(0, 2500)}\n  ts:   ${JSON.stringify(want).slice(0, 2500)}`,
    );
    bad++;
  }
}
if (bad) process.exit(1);
console.log(
  `accessibility-fuzz: ${rounds} rounds agree (${withVera} with veraPDF, ${grouped} grouped under pdf-not-tagged)`,
);
