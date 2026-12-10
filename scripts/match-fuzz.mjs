#!/usr/bin/env node
// Differential fuzzing of the entry/record matcher: compares the TypeScript
// (packages/core/src/refs/match.ts) with the Rust module `overfull-refs::matching`
// (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example matching
//   node scripts/match-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/match-fuzz.mjs --capture   rewrite tests/golden/refs/match.json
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
const M = await import('../packages/core/src/refs/match.ts');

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
const bin = join(ROOT, 'target/release/examples/matching');

const WORDS = [
  'attention',
  'is',
  'all',
  'you',
  'need',
  'deep',
  'residual',
  'learning',
  'for',
  'image',
  'recognition',
  'generative',
  'adversarial',
  'nets',
  'BERT',
  'pre-training',
  'of',
  'transformers',
  'language',
  'understanding',
  'on',
  'the',
  'Müller',
  'naïve',
  'Erd{\\H{o}}s',
  '$\\alpha$',
  '{GAN}s',
  '日本語',
  'a',
  'x',
  'Bayesian',
  'optimization',
  'with',
  'graphs',
  'neural',
];
const SUBTITLES = [': a survey', '? Yes', ' - revisited', ' — and more', '. Part I'];
const FAMILIES = [
  'Smith',
  'Vaswani',
  'He',
  'Müller',
  'Mueller',
  'Muller',
  'van der Aalst',
  'Aalst',
  'García Márquez',
  'Garcia',
  'Zhang',
  'Li',
  'Erd{\\H{o}}s',
  'Erdős',
  "O'Brien",
  'Ng',
  '???',
  'Kim',
  'Wang',
];
const GIVENS = ['John', 'Ashish', 'Kaiming', 'Zhang', 'Li', 'Jörg', 'A.', 'Hans-Peter', ''];
const TYPES = [
  'journal-article',
  'proceedings-article',
  'posted-content',
  'preprint',
  'other',
  'component',
  'dataset',
  'arxiv',
  undefined,
];
const SOURCES = ['crossref', 'dblp', 'arxiv', 'openalex', 'doi.org'];

const title = () => {
  const n = 1 + int(10);
  let t = Array.from({ length: n }, () => pick(WORDS)).join(' ');
  if (chance(0.2)) t += pick(SUBTITLES) + ' ' + pick(WORDS) + ' ' + pick(WORDS);
  if (chance(0.1)) t = `{${t}}`;
  if (chance(0.05)) return pick(['', '???', '{}', ' ', '--']);
  return t;
};
const personBib = () => {
  if (chance(0.08)) return `{${pick(['ATLAS Collaboration', 'OpenAI', 'Google Research'])}}`;
  const f = pick(FAMILIES);
  const g = pick(GIVENS);
  return chance(0.6) ? `${f}, ${g}` : `${g} ${f}`;
};
const authors = () =>
  Array.from({ length: 1 + int(5) }, personBib).join(chance(0.9) ? ' and ' : ' AND ');

function makeEntry() {
  const fields = {};
  if (chance(0.9)) fields.title = title();
  if (chance(0.85)) fields.author = authors();
  else if (chance(0.3)) fields.editor = authors();
  if (chance(0.9))
    fields.year = pick(['2017', '2018', '2020', '1999', '2025', 'in press', '{2019}', '']);
  else if (chance(0.5)) fields.date = pick(['2020-05-01', '1987', 'x2020y', '2020a']);
  return { fields };
}

const perturbTitle = (t) => {
  const r = random();
  if (r < 0.4) return t.replace(/[{}$\\]/g, '');
  if (r < 0.55)
    return `${t.replace(/[{}$\\]/g, '')}${pick(SUBTITLES)} ${pick(WORDS)} ${pick(WORDS)}`;
  if (r < 0.7)
    return t
      .replace(/[{}$\\]/g, '')
      .split(' ')
      .slice(0, -1)
      .join(' ');
  if (r < 0.8) return `<i>${t.replace(/[{}$\\]/g, '')}</i> &amp; ${pick(WORDS)}`;
  return title();
};
const recordAuthor = () => {
  const a = { family: pick(FAMILIES).replace(/[{}\\]/g, '') };
  if (chance(0.8)) a.given = pick(GIVENS);
  return a;
};
function makeRecord(facts) {
  const rec = {
    source: pick(SOURCES),
    title: facts.title && chance(0.7) ? perturbTitle(facts.title) : title(),
    authors: [],
    years: [],
  };
  const n = chance(0.05) ? 0 : 1 + int(5);
  for (let i = 0; i < n; i++) {
    const fromBib = facts.surnames.length && chance(0.65);
    if (fromBib) rec.authors.push({ family: pick(facts.surnames), given: pick(GIVENS) });
    else rec.authors.push(recordAuthor());
  }
  if (chance(0.15)) rec.authors.reverse();
  if (chance(0.5) && facts.surnames.length > 1) rec.authors.splice(int(2), 0, recordAuthor());
  const base = facts.year ?? 2019;
  for (let i = int(4); i > 0; i--) rec.years.push(base + pick([0, 0, 0, 1, -1, 2, 5, -7, 10, 30]));
  if (chance(0.05)) rec.years = [];
  if (chance(0.5)) rec.doi = pick(['10.1/x', '10.1000/abc', '']);
  const t = pick(TYPES);
  if (t) rec.type = t;
  if (chance(0.2)) rec.venue = 'Some venue';
  if (chance(0.1)) rec.citations = int(1000);
  return rec;
}

function makeCase() {
  const entry = makeEntry();
  const r = int(12);
  if (r === 0) return { op: 'year', entry };
  if (r === 1) return { op: 'facts', entry };
  if (r === 2) return { op: 'distinctive', a: title() };
  const facts = M.bibFacts({ key: 'k', type: 'misc', fields: entry.fields, line: 1, raw: '' });
  const record = makeRecord(facts);
  if (r === 3) return { op: 'shares', facts, record };
  const assessment = M.assess(facts, record, chance(0.3));
  if (r === 4) return { op: 'asMismatch', facts, assessment };
  if (r === 5)
    return {
      op: 'best',
      list: Array.from({ length: int(5) }, () => M.assess(facts, makeRecord(facts), chance(0.2))),
    };
  return { op: 'assess', facts, record, identified: chance(0.3) };
}

function typescript(c) {
  const entry = c.entry && {
    key: 'k',
    type: 'misc',
    fields: { ...c.entry.fields },
    line: 1,
    raw: '',
  };
  switch (c.op) {
    case 'year':
      return M.bibYear(entry);
    case 'facts':
      return M.bibFacts(entry);
    case 'assess':
      return M.assess(c.facts, c.record, c.identified);
    case 'distinctive':
      return M.distinctiveTitle(c.a);
    case 'shares':
      return M.sharesAnAuthor(c.facts, c.record);
    case 'asMismatch':
      return M.asMismatch(c.facts, c.assessment);
    default:
      return M.bestAssessment(c.list);
  }
}

// Key order is not part of the contract: compare with sorted keys.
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

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map(typescript);

if (capture) {
  const file = join(ROOT, 'tests/golden/refs/match.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 600).map((input, i) => ({ input, output: expected[i] ?? null })),
      null,
      1,
    )}\n`,
  );
  console.log(`match-fuzz: wrote 600 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`match-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(canon(expected[i] ?? null));
  const b = JSON.stringify(canon(got[i]));
  if (a !== b) {
    console.error(
      `match-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`match-fuzz: ${cases.length} cases agree`);
