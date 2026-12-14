#!/usr/bin/env node
// Differential fuzzing of the mechanical fixes (packages/core/src/fix/{index,scan}.ts) and the
// source locations of PDF findings (packages/core/src/locate.ts) against the Rust crate
// `overfull-fix` (docs/design/rust-rewrite.md, phase 2).
//
//   cargo build --release -p overfull-fix --example fix
//   node scripts/fix-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/fix-fuzz.mjs --capture   rewrite tests/golden/fix/cases.json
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
const { classify } = await import('../packages/core/src/fix/scan.ts');
const { applyEdits, proposeFixes, unifiedDiff } = await import('../packages/core/src/fix/index.ts');
const { locateProblems, locateQuery } = await import('../packages/core/src/locate.ts');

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
const bin = join(ROOT, 'target/release/examples/fix');

const PIECES = [
  'R&D and Q&A',
  'a_b',
  'output_file.csv',
  '\\texttt{a_b}',
  '$x_1 & y$',
  '$$a_b$$',
  '\\(x_1\\)',
  '\\[x_1\\]',
  '\\begin{equation} x_1 \\end{equation}',
  '\\begin{align} a &= b_1 \\\\ c &= d \\end{align}',
  '\\begin{tabular}{ll} a & b \\\\ \\end{tabular}',
  '\\begin{verbatim} a & b_c \\end{verbatim}',
  '\\begin{minted}{c} a & b_c \\end{minted}',
  '\\begin{pmatrix} a & b \\end{pmatrix}',
  '\\begin{tabular}{l} a & b',
  '\\verb|a & b|',
  '\\verb*+a_b+',
  '\\verb',
  '\\url{http://x.org/?a&b}',
  '\\href{http://x.org/a_b}{link_text}',
  '\\cite{smith_2020} \\label{sec_a} \\ref{sec_a} \\citep[p. 2]{a_b}',
  '\\includegraphics[width=1cm]{fig_1.pdf}',
  '\\newcommand{\\foo}{a_b}',
  '\\newcommand \\foo {a_b}',
  '\\let\\a=\\b \\def\\x{a&b}',
  '\\makeatletter a_b \\makeatother c_d',
  '\\makeatletter e_f',
  '% R&D a_b',
  '50\\% & 10 \\& \\_ \\\\ \\$',
  'a\\_b a\\&b',
  '\\begin{document}',
  '\\end{document}',
  '\\begin{',
  '\\end{x}',
  '\\begin{tabular*}{x} a & b \\end{tabular*}',
  '\\begin{equation*} a_b \\end{equation*}',
  '\\begin{cases} a & b \\end{cases}',
  '\\begin{verbatim',
  '$ a_b',
  '$$ a & b',
  '\\)',
  '\\]',
  '\\',
  '{',
  '}',
  '[',
  ']',
  'ünï_cödé & 日本語 😀 a_b',
  '😀&😀_😀',
  'x\u00a0&\u2003_ y',
  '\r\n',
  '\n',
  '\n\n',
  ' ',
  '\t',
  '=',
  '*',
  '\\usepackage[a_b]{c_d}',
  '\\textcolor{red}{a_b}',
  '\\foo_bar',
  '\\section{R&D}',
];
const source = () => {
  const parts = [];
  const n = 1 + int(14);
  for (let k = 0; k < n; k++) parts.push(pick(PIECES));
  const sep = pick(['\n', ' ', '\n', '', '\n\n']);
  let text = parts.join(sep);
  if (chance(0.5)) text = `\\documentclass{article}\n\\begin{document}\n${text}\n\\end{document}\n`;
  return text;
};

const RULES = ['misplaced-alignment-tab', 'missing-dollar', 'missing-dollar', 'overfull-hbox'];
const problem = (file, line, rule) => {
  const p = {
    rule: rule ?? pick(RULES),
    check: 'build',
    severity: pick(['error', 'warning', 'info']),
    message: 'x',
  };
  const roll = int(10);
  if (roll === 0) return p;
  const location = {};
  if (roll > 1) location.file = file;
  if (roll !== 2) location.line = line;
  if (chance(0.05)) location.page = 1 + int(5);
  p.location = location;
  return p;
};

const makeCase = () => {
  const roll = int(10);
  if (roll <= 1) return { op: 'classify', input: { src: source() } };
  if (roll === 2) {
    const lines = Array.from(
      { length: 1 + int(40) },
      (_, k) => `l${k}${chance(0.2) ? ' ünï' : ''}`,
    );
    const to = [...lines];
    const edits = chance(0.1) ? 0 : 1 + int(4);
    for (let k = 0; k < edits; k++) to[int(to.length)] = `X${int(9)}`;
    const end = chance(0.5) ? '\n' : '';
    return {
      op: 'diff',
      input: {
        file: pick(['main.tex', 'a/b ü.tex']),
        from: lines.join('\n') + end,
        to: to.join('\n') + end,
      },
    };
  }
  if (roll === 3) {
    const src = source().replace(/[\ud800-\udfff]/g, 'x');
    const edits = [];
    const k = int(4);
    for (let n = 0; n < k; n++) {
      const start = int(src.length + 2);
      const end = chance(0.8) ? start + int(3) : int(src.length + 2);
      const old = chance(0.85) ? src.slice(start, end) : 'zz';
      edits.push({ file: 'a.tex', start, end, old, new: pick(['', 'X', '\\&', 'ü😀']) });
    }
    return { op: 'apply', input: { src, edits } };
  }
  if (roll <= 6) {
    const files = {};
    const names = ['main.tex', 'sec/a.TEX', 'refs.bib', 'gone.tex', 'x.tex.bak'];
    for (const f of names.slice(0, 3)) files[f] = source();
    const problems = [];
    const n = 1 + int(5);
    for (let k = 0; k < n; k++) {
      const file = pick(names);
      const lines = (files[file] ?? '').split('\n').length;
      const same = problems.length && chance(0.3) ? pick(problems) : undefined;
      if (same) problems.push(structuredClone(same));
      else problems.push(problem(file, chance(0.1) ? lines + 3 : 1 + int(lines)));
    }
    return { op: 'propose', input: { problems, files } };
  }
  const text = () =>
    pick([
      '…the quick  brown\tfox…',
      '…',
      '……',
      '…ab',
      'ab',
      '  a b  ',
      '\u00a0\ufeffabc\u2003def\u200b ',
      'ünï cödé 日本語 😀 x',
      '',
      '   ',
      'x'.repeat(250),
      'word '.repeat(60),
      '…' + 'ü '.repeat(150) + '…',
      'abc…def',
    ]);
  const located = () => {
    const p = {
      rule: 'overfull-hbox',
      check: 'output',
      severity: 'warning',
      message: 'm',
      location: { page: pick([1, 2, 7, 0]) },
    };
    if (chance(0.15)) p.location.file = pick(['', 'a.tex']);
    if (chance(0.7)) p.evidence = text();
    const data = {};
    if (chance(0.4))
      data.rect = pick([
        [0, 0, 10, 10],
        [1.5, 2, 3, 4.25],
        [1, 2, 3],
        [1, 'a', 3, 4],
        'r',
        [1, null, 3, 4],
      ]);
    if (chance(0.3)) data.locate = pick([text(), 5, null, '']);
    if (Object.keys(data).length) p.data = data;
    if (chance(0.05)) delete p.location;
    return p;
  };
  if (roll === 7) return { op: 'query', input: { problem: located() } };
  const problems = Array.from({ length: 1 + int(5) }, located);
  const report = {
    tool: 'overfull',
    version: '0',
    status: 'warn',
    checks: [
      { check: 'output', status: 'warn', problems: problems.slice(0, 3) },
      { check: 'venue', status: 'warn', problems: problems.slice(3) },
    ],
  };
  const results = Array.from({ length: int(7) }, () => {
    const r = { confidence: pick(['exact', 'line', 'region', 'page']), reason: 'r' };
    if (chance(0.85)) r.file = pick(['main.tex', 'sec/a.tex', '']);
    if (chance(0.85)) r.line = pick([0, 3, 10]);
    if (chance(0.6)) r.column = pick([0, 2, 5]);
    if (chance(0.6)) r.end_line = pick([0, 4, 11]);
    if (chance(0.6)) r.end_column = pick([0, 6, 9]);
    return r;
  });
  return { op: 'locate', input: { report, results } };
};

const typescript = async (c) => {
  const i = c.input;
  switch (c.op) {
    case 'classify':
      return Array.from(classify(i.src));
    case 'diff':
      return unifiedDiff(i.file, i.from, i.to);
    case 'apply':
      return applyEdits(i.src, i.edits) ?? null;
    case 'propose': {
      const r = proposeFixes(i.problems, (f) =>
        Object.hasOwn(i.files, f) ? i.files[f] : undefined,
      );
      return {
        patches: r.patches,
        skipped: r.skipped,
        fixed: r.fixed.map((p) => i.problems.indexOf(p)),
      };
    }
    case 'query':
      return locateQuery(i.problem) ?? null;
    case 'locate': {
      const report = structuredClone(i.report);
      const placed = await locateProblems(report, { locate: () => i.results });
      return { placed, report };
    }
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
const expected = [];
for (const c of cases) expected.push(await typescript(structuredClone(c)));

if (capture) {
  const file = join(ROOT, 'tests/golden/fix/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  const chosen = cases.map((input, i) => ({ input, output: expected[i] ?? null })).slice(0, 700);
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`fix-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`fix-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = canon(expected[i]);
  const b = canon(got[i]);
  if (a !== b) {
    console.error(
      `fix-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`fix-fuzz: ${cases.length} cases agree`);
