#!/usr/bin/env node
// Differential fuzzing of the bibliography attribution: builds random .bbl, .bib and .tex
// sources and compares the TypeScript with the Rust (docs/design/rust-rewrite.md, phase 1).
//
//   cargo build --release -p overfull-log --example attribute
//   node scripts/bibliography-fuzz.mjs [--rounds 200] [--seed 1]
//
// Exits 1 on the first divergence it cannot attribute and prints a reduced case.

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
const originalEmit = process.emit;
process.emit = function quiet(event, warning, ...rest) {
  if (event === 'warning' && warning?.name === 'ExperimentalWarning') return false;
  return originalEmit.call(this, event, warning, ...rest);
};
const { attributeBibliography } = await import('../packages/core/src/log/index.ts');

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
const bin = join(ROOT, 'target/release/examples/attribute');

const KEYS = ['smith2020', 'knuth1984', 'a', 'ключ', 'k😀', 'x-y_z:1', ' pad ', 'with space'];
const TITLES = [
  'Speedups in R&D pipelines',
  'Short',
  'The TeXbook, 2nd ed.',
  'Café Ünïcode 😀 title__',
];
const key = () => pick(KEYS);

function bblText() {
  const biblatex = random() < 0.5;
  const parts = [];
  for (let i = 1 + int(8); i > 0; i--) {
    if (random() < 0.15) parts.push(pick(['', '   ', '% c', 'junk é', '\\bibitem', '\\entry{']));
    if (biblatex)
      parts.push(`  \\entry{${key()}}{book}{}\n    \\field{title}{${pick(TITLES)}}\n  \\endentry`);
    else {
      const label = random() < 0.4 ? `[${pick(['Smith(2020)', '', 'é😀', 'a]b'])}]` : '';
      const sp = pick(['', ' ', '\n', '\u00a0', '\ufeff']);
      parts.push(`\\bibitem${sp}${label}${sp}{${key()}}\nA.~Author.\n\\newblock ${pick(TITLES)}.`);
    }
  }
  return parts.join(random() < 0.2 ? '\r\n' : '\n');
}

function bibText() {
  const out = [];
  for (let i = int(5); i > 0; i--) {
    out.push(
      '\n'.repeat(int(3)) +
        `@${pick(['article', 'book', 'misc'])}{${key()}, title = {${pick(TITLES)}}}`,
    );
  }
  return out.join('\n');
}

function texText() {
  const lines = Array.from({ length: 5 + int(40) }, () =>
    pick(['text', '% \\printbibliography', 'é😀']),
  );
  const at = int(lines.length);
  lines[at] = pick([
    '\\printbibliography',
    '\\printbibliography[title=x]',
    '\\printbibliographyx',
    '\\bibliography{refs}',
    '\\bibliography{ ',
    '\\bibliography {\n',
    '\\begin{thebibliography}{9}',
    '\\printbibheading',
    '\\printbibheading@',
    'a \\% \\printbibliography',
  ]);
  return lines.join('\n');
}

function problems(bbl, tex) {
  const out = [];
  const bblLines = bbl.split('\n').length;
  for (let i = 1 + int(6); i > 0; i--) {
    const m = random();
    const base = {
      rule: 'misplaced-alignment-tab',
      check: 'build',
      severity: 'error',
      message: 'Misplaced alignment tab character &',
    };
    const evidence =
      random() < 0.6
        ? `! Err.\n<argument> ${pick([...TITLES, 'Speedups in R&', 'Speedups in R&__ \t', 'x'])}\n`
        : pick([
            undefined,
            '<argument> ',
            '<argument>',
            'a\r<argument> The TeXbook, 2nd ed.\u2028',
          ]);
    if (m < 0.35)
      out.push({
        ...base,
        location: {
          file: pick(['main.bbl', './main.bbl', 'out/main.bbl']),
          line: int(bblLines + 3),
        },
        evidence,
      });
    else if (m < 0.8)
      out.push({
        ...base,
        location: {
          file: pick(['main.tex', './main.tex', 'sub/main.tex', 'intro.tex']),
          line: int(tex.split('\n').length + 3),
        },
        evidence,
      });
    else if (m < 0.9) out.push({ ...base, location: { file: 'main.bbl' }, evidence });
    else
      out.push({
        ...base,
        data: random() < 0.5 ? { bibKey: pick(['x', '', 0]) } : { other: 1 },
        location: { file: 'main.bbl', line: 3 },
      });
  }
  return out;
}

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((k) => [k, canonical(value[k])]),
    );
  }
  return value;
}

let bad = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  const bbl = bblText();
  const tex = texText();
  const c = {
    problems: problems(bbl, tex),
    bbl: random() < 0.9 ? { path: 'main.bbl', text: bbl } : undefined,
    bibs: [
      { file: 'refs/a.bib', text: bibText() },
      { file: 'refs/b.bib', text: bibText() },
    ],
    texFiles: random() < 0.8 ? [{ path: 'main.tex', content: tex }] : undefined,
  };
  const want = canonical(JSON.parse(JSON.stringify(attributeBibliography(c.problems, c))));
  const run = spawnSync(bin, [], { input: JSON.stringify(c), maxBuffer: 1 << 28 });
  if (run.status !== 0) {
    console.error(`rust failed: ${run.stderr}`);
    bad++;
    break;
  }
  const got = canonical(JSON.parse(run.stdout.toString()));
  if (JSON.stringify(got) !== JSON.stringify(want)) {
    const file = join(mkdtempSync(join(tmpdir(), 'bibliography-fuzz-')), 'case.json');
    writeFileSync(file, JSON.stringify(c, null, 1));
    console.error(`DIVERGENCE in round ${round}; case written to ${file}`);
    console.error(`  rust: ${JSON.stringify(got)}\n  ts:   ${JSON.stringify(want)}`);
    bad++;
  }
}
if (bad) process.exit(1);
console.log(`${rounds} generated cases: Rust and TypeScript agree`);
