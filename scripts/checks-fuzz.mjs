#!/usr/bin/env node
// Differential fuzzing of the small venue checks: `leftover-color`, `placeholder-text`,
// the `.aux` label parser and the main-text-end finder (packages/core/src/venue) against
// the Rust crate `overfull-venue` (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-venue --example checks
//   node scripts/checks-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/checks-fuzz.mjs --capture   rewrite tests/golden/venue-checks/cases.json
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
const { leftoverColorProblems } = await import('../packages/core/src/venue/leftover-color.ts');
const { placeholderTextProblems } = await import('../packages/core/src/venue/placeholder-text.ts');
const { parseAuxLabels } = await import('../packages/core/src/venue/aux-file.ts');
const { inferMainTextEnd } = await import('../packages/core/src/venue/main-end.ts');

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
const bin = join(ROOT, 'target/release/examples/checks');

const TEX = [
  '\\textcolor{red}{x}',
  '\\textcolor[rgb]{1,0,0}{x}',
  '\\color{blue}',
  '\\color [x] {green}',
  '\\textcolor{darkred}{x}',
  '\\hl{x}',
  '\\st{x}',
  '\\sout{x}',
  '\\hlx',
  '\\stuff',
  '\\added{a}',
  '\\deleted[id=1]{a}',
  '\\replaced {a}{b}',
  '\\highlight{a}',
  '\\comment{a}',
  '\\commentary',
  'Lorem ipsum',
  'lorem\u00a0IPSUM',
  'LOREM\u2003ipsum dolor',
  'Lorem\u0085ipsum',
  'loremipsum',
  'Lorem ipsumx',
  'sLorem ipsum',
  'Lorem ips\u017fm',
  '\\lipsum',
  '\\lipsum[1-3]',
  '\\lipsumx',
  '\\todo{x}',
  '\\todo[inline]{x}',
  '\\missingfigure{x}',
  'TODO',
  'FIXME',
  'XXX',
  'TODOs',
  'aTODO',
  '\\TODO',
  '\\FIXME',
  '\\XXX',
  '@TODO',
  '\\\\TODO',
  'todo',
  '% TODO comment',
  '%',
  '\\%',
  '{',
  '}',
  ' ',
  '\n',
  '\r\n',
  'text',
  '\u00e9',
  '\u65e5\u672c',
  '\ud83d\ude00',
];
const tex = () => {
  let s = '';
  for (let i = int(10); i > 0; i--) s += pick(TEX) + pick(['', ' ', '\n', ' x ', '']);
  return s;
};
const files = () =>
  Array.from({ length: 1 + int(3) }, (_, i) => ({ path: `f${i}.tex`, content: tex() }));
const ALLOW = [
  [],
  [],
  ['\\todo'],
  ['XXX'],
  ['red', 'lipsum'],
  ['TODO', '\\hl'],
  ['textcolor'],
  ['ipsum'],
];

const HEADS = [
  'References',
  'REFERENCES',
  'Bibliography',
  'Literature Cited',
  'Appendix',
  'Appendix A',
  'Appendix A: Proofs',
  'Appendix A. Extra',
  'Appendices',
  'APPENDIX B',
  '7 References',
  '12 7 References 31 32',
  'A. Appendix',
  '3.1 Bibliography',
  'references',
  'Referencesx',
  'Introduction',
  'Method',
  'Results',
  'Related Work',
  'Running Head',
  '12',
  'iv',
  'Appendix A\rx',
  'Appendix A: x\u2028y',
];
const pageText = () => {
  const lines = [];
  for (let i = int(8); i > 0; i--)
    lines.push(
      pick([
        pick(HEADS),
        pick(HEADS),
        'Running Head',
        'Some body text.',
        String(1 + int(30)),
        ' \u00a0 ',
        '',
        'Lorem ipsum',
        'TODO write',
        'Appendix',
      ]),
    );
  return lines.join(pick(['\n', '\n', '\n\n', '\r\n']));
};
const pages = () => Array.from({ length: int(7) }, (_, i) => ({ number: i + 1, text: pageText() }));

const TITLES = [
  'References',
  'Bibliography',
  'Appendix',
  'Appendices',
  'Introduction',
  '\\numberline {A}Proofs',
  '\\numberline {1}Introduction',
  '\\numberline {2}References',
  'Related \\emph{Work}',
  '\\numberline {B}{\\relax Extra}',
  'appendix A',
  'Literature Cited',
];
const tocLine = () =>
  `${pick(['', ' ', '  '])}\\@writefile{toc}{\\contentsline ${pick(['{section}', '{chapter}', '{part}', '{subsection}', '{figure}', ' {section}'])}{${pick(TITLES)}}{${pick(['1', '2', '3', '4', '9', '12', '0', 'x', '', ' 5 ', '99999'])}}{${pick(['section.1', 'x'])}}${pick(['', '%'])}}`;
const LABELS = [
  '\\newlabel{a}{{1}{2}}',
  '\\newlabel{a}{{1}{2}{Section}{section.1}{}}',
  '\\newlabel{b}{{\\relax 3.2}{\\protect ix}{x}{y}{}}',
  '\\newlabel {c} {{ 4 }{ 5 }}',
  '\\newlabel{d}{{1}}',
  '\\newlabel{e}{}',
  '\\newlabel{f}',
  '\\newlabel{g}{{{x}y}{z}}',
  '\\newlabel{a}{{9}{9}}',
  '\\newlabel{h}{x{1}{2}}',
  '\\newlabel{\u00fcn\u00ef}{{1}{\ud83d\ude00}}',
  '\\newlabel{i}{{1}{2}',
  '\\newlabel{j}{{1\\}}{2}}',
  '\\relax',
  '\\citation{a}',
  '\\bibcite{a}{1}',
];
const aux = () => {
  const lines = [];
  for (let i = int(8); i > 0; i--)
    lines.push(chance(0.5) ? pick(LABELS) : chance(0.7) ? tocLine() : pick(['', '\\relax ', '%']));
  return lines.join(pick(['\n', '\n', '\r\n', ' ']));
};

function makeCase() {
  switch (int(5)) {
    case 0:
      return { op: 'color', files: files(), allow: pick(ALLOW) };
    case 1:
      return { op: 'placeholder', files: files(), pages: pages(), allow: pick(ALLOW) };
    case 2:
      return { op: 'aux', aux: aux() };
    default:
      return { op: 'mainend', pages: chance(0.8) ? pages() : [], aux: chance(0.6) ? aux() : '' };
  }
}

function typescript(c) {
  switch (c.op) {
    case 'color':
      return leftoverColorProblems({ texFiles: c.files }, c.allow);
    case 'placeholder':
      return placeholderTextProblems({ texFiles: c.files, facts: { pages: c.pages } }, c.allow);
    case 'aux':
      return [...parseAuxLabels(c.aux)].map(([name, label]) => ({ name, label }));
    default:
      return inferMainTextEnd({ facts: { pages: c.pages }, aux: c.aux });
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => JSON.parse(JSON.stringify(typescript(c) ?? null)));

if (capture) {
  const file = join(ROOT, 'tests/golden/venue-checks/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 300).map((input, i) => ({ input, output: expected[i] })),
      null,
      1,
    )}\n`,
  );
  console.log(`checks-fuzz: wrote 300 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`checks-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(sortKeys(expected[i]));
  const b = JSON.stringify(sortKeys(got[i]));
  if (a !== b) {
    console.error(
      `checks-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1000)}\nrust: ${b.slice(0, 1000)}`,
    );
    process.exit(1);
  }
}
console.log(`checks-fuzz: ${cases.length} cases agree`);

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
