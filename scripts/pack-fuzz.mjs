#!/usr/bin/env node
// Differential fuzzing of `overfull pack` (packages/core/src/pack/index.ts) and the supplement
// rules (packages/core/src/supplement/index.ts) against the Rust crate `overfull-pack`
// (docs/design/rust-rewrite.md, phase 5).
//
//   cargo build --release -p overfull-pack --example pack
//   node scripts/pack-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/pack-fuzz.mjs --capture   rewrite tests/golden/pack/cases.json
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
const { packWarnings, parseFls, planPack, stripComments } = await import(
  '../packages/core/src/pack/index.ts'
);
const { supplementProblems, supplementRules } = await import(
  '../packages/core/src/supplement/index.ts'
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
const bin = join(ROOT, 'target/release/examples/pack');
const MB = 1048576;

const PATHS = [
  'main.tex',
  'Main.tex',
  'sections/intro.tex',
  'sections/Intro.tex',
  'sections/INTRO.TEX',
  'refs.bib',
  'REFS.BIB',
  'fig/plot.pdf',
  'fig/Plot.pdf',
  'fig/big.png',
  'main.aux',
  'main.bbl',
  'out/main.bbl',
  'main.log',
  'main.synctex.gz',
  'main-luamml-mathml.html',
  'main.run.xml',
  '.git/config',
  'sub/.git/HEAD',
  '.DS_Store',
  'a/.DS_Store',
  'node_modules/x/y.js',
  '.overfull/cache.json',
  'ünï/cödé.tex',
  '日本語.tex',
  '😀/a.tex',
  'z.tex',
  'ｚ.tex',
  '../shared/macros.sty',
  'İ.tex',
  'i̇.tex',
  'ΑΣ.tex',
  'ας.tex',
];
const SIZES = [
  0,
  1,
  100,
  2000,
  5 * MB,
  10 * MB,
  10.25 * MB,
  10.75 * MB,
  11 * MB,
  25 * MB,
  0.5 * MB,
  1234567,
];
const LIMITS = [
  undefined,
  undefined,
  0,
  1,
  MB,
  0.5 * MB,
  2.5 * MB,
  2.25 * MB,
  3.5 * MB,
  100,
  1234567,
];

const flsText = () => {
  const pwd = pick(['/work/paper', 'C:\\work\\p', '/work/ünï', '', ' ', '/w']);
  const lines = [];
  if (chance(0.9)) lines.push(`PWD ${pwd}`);
  const n = int(14);
  for (let k = 0; k < n; k++) {
    const roll = int(12);
    let p;
    if (roll === 0) p = `${pwd}/${pick(PATHS)}`;
    else if (roll === 1) p = `${pwd.replace(/\\/g, '/')}/${pick(PATHS)}`;
    else if (roll === 2) p = `./${pick(PATHS)}`;
    else if (roll === 3) p = `././${pick(PATHS)}`;
    else if (roll === 4)
      p = pick(['/usr/share/texlive/article.cls', 'C:\\texlive\\x.sty', '/work/paper2/x.tex']);
    else if (roll === 5) p = `..\\shared\\${pick(['a.sty', 'b.sty'])}`;
    else if (roll === 6) p = `  ${pick(PATHS)}  `;
    else if (roll === 7) p = pick(['', ' ', '.', './']);
    else p = pick(PATHS);
    lines.push(`${pick(['INPUT', 'INPUT', 'INPUT', 'OUTPUT', 'INPUT ', 'input'])} ${p}`);
  }
  if (chance(0.3)) lines.push(`PWD ${pick(['/other', '/work/paper'])}`);
  const eol = pick(['\n', '\n', '\r\n', '\r', '\u2028', '\n\n']);
  return lines.join(eol) + (chance(0.5) ? eol : '');
};

const candidates = () => {
  const out = [];
  const n = int(10);
  for (let k = 0; k < n; k++) out.push({ path: pick(PATHS), size: pick(SIZES) });
  return out;
};

const planOptions = () => {
  const files = candidates();
  const o = {
    main: pick(['main.tex', 'Main.tex', 'main.TEX', 'ünï/cödé.tex', 'a.b']),
    read: [],
    files,
  };
  const reads = int(10);
  for (let k = 0; k < reads; k++)
    o.read.push(chance(0.8) && files.length ? pick(files).path : pick(PATHS));
  if (chance(0.5)) o.bbl = pick(['out/main.bbl', 'main.bbl', '', 'missing.bbl']);
  const limit = pick(LIMITS);
  if (limit !== undefined) o.maxFileBytes = limit;
  return o;
};

const LATEX = [
  '\\documentclass{article}',
  '%&latex',
  '% a whole-line comment',
  '   % indented comment',
  'text % trailing comment',
  'text   \t% trailing after spaces',
  '50\\% of it % secret',
  '\\\\% double backslash then comment',
  '\\% only escaped',
  '\\begin{verbatim}',
  'x % kept',
  '\\end{verbatim}',
  '\\begin{verbatim*}',
  '\\end{verbatim*}',
  '\\begin{lstlisting} a % b \\end{lstlisting}',
  '\\begin{minted}{c}',
  '\\end{minted}',
  '\\begin{comment}',
  'hidden % x',
  '\\end{comment}',
  '  \\begin{comment}',
  '\\end{comment}  ',
  '\\pdfoutput=1',
  '\\pdfoutput = 1 % x',
  '% \\pdfoutput=1',
  'Ünï % ünï comment 😀',
  'x\u00a0% nbsp',
  '\ufeff% bom',
  '',
  '% John Smith wrote this',
  '% john   SMITH',
  '% Johnsmith',
  '% Jöhn Smïth ünï',
  'text % Jane Q. Doe',
  '% (John Smith)',
  '% SMITH John',
  '\\author{John Smith}',
  '% ΑΣ Ωmega',
  '% ΑΣ ωMEGA',
  'x\r',
  '% x\r',
];
const latex = () =>
  Array.from({ length: int(18) }, () => pick(LATEX)).join(chance(0.8) ? '\n' : '\r\n');

const NAMES = [
  'John Smith',
  'john  smith',
  ' Jane Q. Doe ',
  'Smith',
  '',
  'A B',
  'Jöhn Smïth',
  'Α Σ',
  'a.b c*d',
  '(x) [y]',
  'ΑΣ Ωmega',
  'John\u00a0Smith',
  'Jo\tSm',
];

const warningInput = () => {
  const files = candidates();
  const lines = Array.from({ length: int(9) }, () => pick(LATEX));
  const o = {
    main: 'main.tex',
    mainText: lines.join(pick(['\n', '\r\n'])),
    read: Array.from({ length: int(8) }, () =>
      chance(0.5) && files.length ? pick(files).path : pick(PATHS),
    ),
    files,
  };
  if (chance(0.7)) o.names = Array.from({ length: int(4) }, () => pick(NAMES));
  if (chance(0.7))
    o.sources = Array.from({ length: int(5) }, () => ({ path: pick(PATHS), content: latex() }));
  if (chance(0.15)) {
    o.names = NAMES;
    o.sources = Array.from({ length: 6 }, (_, k) => ({
      path: `f${k}.tex`,
      content: NAMES.map((n) => `% ${n}`).join('\n'),
    }));
  }
  return o;
};

const SUPPLEMENT_PATHS = [
  'README.md',
  'readme',
  'ReadMe.TXT',
  'docs/README.md',
  'a/b/README',
  'README.d/x',
  'src/main.py',
  'src/__pycache__/x.pyc',
  '.git/config',
  'a/.git/HEAD',
  '.git',
  'data/.DS_Store',
  '.env',
  'x/.env',
  'Thumbs.db',
  'a.pyc',
  'b.swp',
  'node_modules/x/index.js',
  '.venv/lib/x.py',
  'notes_John_Smith.txt',
  'JOHN SMITH.txt',
  'johnsmith.txt',
  'ünï/cödé.py',
  'run.sh',
];
const TEXTS = [
  'print("hello")',
  'path = /home/jsmith/project/data',
  'path = /Users/jsmith/x',
  '/home/runner/work/x',
  '/home/runnerx/work/x',
  '/home/root/x',
  '/home/rootless/x',
  '/home/Shared/x',
  '/home/ab/',
  '/home/a/',
  'C:\\Users\\jsmith\\Desktop\\x',
  'C:/Users/Public/x',
  'C:\\Users\\Default User\\x',
  'D:\\\\Users\\\\bob smith\\\\',
  'mail me: john.smith@uni.edu please',
  'noreply@github.com',
  'x@example.com',
  'x@users.noreply.github.com',
  'ID+x@users.noreply.github.com',
  'a@b',
  '@handle',
  'x@@y.org',
  'a@b.c',
  'a@b.co.',
  'a@b..com',
  'ünï@test.org',
  'foo@bar.baz.qux, other@site.io',
  'Author: John Smith',
  'author: john\u00a0smith',
  'JOHN SMITH',
  'Smithsonian',
  'Dr. Jane Doe',
  'Jane Doe-Smith',
  'Ünï Cödé',
  'Ana María',
  'x'.repeat(4001),
  `${'y'.repeat(3990)} a@b.org`,
  '',
  'plain text',
];
const AUTHORS = [
  'John Smith',
  'Jane Doe',
  'Jo',
  'Ünï Cödé',
  'a.b',
  '  Ana María  ',
  'x+y',
  'Smith',
  '(x)',
  'JOHN',
];

const supplementInput = () => {
  const entries = [];
  const n = int(10);
  for (let k = 0; k < n; k++) {
    const e = {
      path: pick(SUPPLEMENT_PATHS),
      size: pick([0, 10, 1000, 999999, 1_500_000, 2_450_000, 12_345_678]),
    };
    if (chance(0.6)) {
      const lines = Array.from({ length: 1 + int(9) }, () => pick(TEXTS));
      e.text = lines.join(pick(['\n', '\r\n', '\n', '\r']));
    }
    entries.push(e);
  }
  const opts = {};
  if (chance(0.5))
    opts.maxBytes = pick([0, 1000, 1_000_000, 2_450_000, 5_000_000, 15_000_000, 1_250_000]);
  if (chance(0.7)) opts.authors = Array.from({ length: int(4) }, () => pick(AUTHORS));
  return { entries, opts };
};

const makeCase = () => {
  const roll = int(12);
  if (roll <= 1) return { op: 'fls', input: { text: flsText() } };
  if (roll <= 3) return { op: 'plan', input: planOptions() };
  if (roll === 4) return { op: 'strip', input: { src: latex() } };
  if (roll <= 6) return { op: 'warnings', input: warningInput() };
  if (roll === 7 && chance(0.05)) return { op: 'rules', input: {} };
  return { op: 'supplement', input: supplementInput() };
};

const typescript = (c) => {
  const i = c.input;
  switch (c.op) {
    case 'fls':
      return parseFls(i.text);
    case 'plan':
      return planPack(i);
    case 'strip':
      return stripComments(i.src);
    case 'warnings':
      return packWarnings(i);
    case 'supplement':
      return supplementProblems(i.entries, i.opts);
    case 'rules':
      return supplementRules;
    default:
      throw new Error(c.op);
  }
};

const canon = (v) => {
  if (Array.isArray(v)) return `[${v.map(canon).join(',')}]`;
  if (v && typeof v === 'object') {
    return `{${Object.keys(v)
      .filter((k) => v[k] !== undefined)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canon(v[k])}`)
      .join(',')}}`;
  }
  return JSON.stringify(v ?? null);
};

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => typescript(structuredClone(c)));

if (capture) {
  const file = join(ROOT, 'tests/golden/pack/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  const chosen = cases
    .map((input, i) => ({ input, output: expected[i] ?? null }))
    .filter((c) => JSON.stringify(c).length < 6000)
    .slice(0, 700);
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`pack-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`pack-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = canon(expected[i]);
  const b = canon(got[i]);
  if (a !== b) {
    console.error(
      `pack-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`pack-fuzz: ${cases.length} cases agree`);
