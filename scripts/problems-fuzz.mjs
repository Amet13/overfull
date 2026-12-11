#!/usr/bin/env node
// Differential fuzzing of the Problem builders of packages/core/src/refs/extra.ts
// (retracted, retraction-unchecked, published-version, duplicate, uncited, truncated-authors,
// unprotected-acronym, inconsistent-venue, missing-venue-doi) against the Rust module
// `overfull-refs::problems` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example problems
//   node scripts/problems-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/problems-fuzz.mjs --capture   rewrite tests/golden/refs/problems.json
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
const extra = await import('../packages/core/src/refs/extra.ts');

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
const bin = join(ROOT, 'target/release/examples/problems');

const TITLES = [
  'Attention is all you need',
  'Attention Is All You Need!',
  'Deep residual learning for image recognition',
  'BERT: Pre-training of Deep Bidirectional Transformers',
  'Introduction',
  'GPT-4 and ImageNet',
  'A {BERT} study of {LSTM}s',
  'Müller & Gödel on iPhone',
  '$x_A B$ and NASA',
  '\\textbf{Big} ABC thing',
  'ALL CAPS TITLE HERE',
  '',
];
const AUTHORS = [
  'Vaswani, Ashish and Shazeer, Noam',
  'Vaswani, Ashish and others',
  'Smith, John and Doe, Jane et al.',
  'Smith, John and Doe, Jane et al',
  'Smith, John and Doe, Jane...',
  'Smith and {Open et al Team}',
  'Smith and  AND  Others ',
  '',
];
const DOIS = [
  '10.1000/abc',
  '10.1000/ABC',
  '10.1145/3292500.3330701',
  'https://doi.org/10.1145/3292500.3330701',
  '10.48550/arXiv.1706.03762',
  '',
];
const ARXIV = ['1706.03762', '1706.03762v2', 'arXiv:1706.03762', 'hep-th/9901001', ''];
const VENUES = [
  'NeurIPS',
  'NeurIPS 2023',
  'Advances in Neural Information Processing Systems',
  'Proceedings of the 37th International Conference on Machine Learning',
  'In Proceedings of ICML',
  '{ICML}',
  '\\textsc{ICLR} 2020',
  'International Conference on Learning Representations',
  'NIPS',
  'Findings of ACL',
  'Workshop on ACL',
  'Annual Meeting of the Association for Computational Linguistics',
  'ACL',
  'CVPR~2019',
  'Computer Vision and Pattern Recognition',
  'arXiv preprint arXiv:1706.03762',
  'CoRR',
  'Journal of Things',
  'OpenReview.net',
  'bioRxiv',
  'xarxiv',
  'éarxiv',
  '   ',
  '',
  'KKD',
  'Knowledge Discovery and Data Mining',
  'ſsrn',
];
const TYPES = [
  'article',
  'inproceedings',
  'conference',
  'incollection',
  'book',
  'misc',
  'constructor',
  '__proto__',
  'toString',
];
const FILES = [undefined, undefined, 'refs.bib', 'sub/more.bib', ''];
const KEYS = ['a', 'b', 'c', 'Smith2020', 'ключ', 'd1', 'd2', 'e'];

const makeEntry = (n) => {
  const fields = {};
  const set = (name, values, p = 0.5) => {
    if (chance(p)) fields[name] = pick(values);
  };
  set('title', TITLES, 0.8);
  set('author', AUTHORS, 0.6);
  set('year', ['2017', '2020', '1999', 'in press', '2020a', '1400', ''], 0.7);
  set('date', ['2017-06-12', '2020', 'n.d.'], 0.15);
  set('doi', DOIS, 0.35);
  set(
    'url',
    ['https://arxiv.org/abs/1706.03762', 'https://x.org', 'https://doi.org/10.1000/abc', ''],
    0.3,
  );
  set('eprint', ARXIV, 0.2);
  set('archiveprefix', ['arXiv', 'arxiv', ''], 0.1);
  set('eprinttype', ['arxiv', ''], 0.05);
  set('journal', VENUES, 0.35);
  set('booktitle', VENUES, 0.35);
  set('howpublished', VENUES, 0.1);
  const e = { key: pick(KEYS) + (chance(0.5) ? n : ''), type: pick(TYPES), fields };
  if (chance(0.9)) e.line = 1 + int(60);
  else if (chance(0.5)) e.line = 0;
  const file = pick(FILES);
  if (file !== undefined) e.file = file;
  e.raw = chance(0.8) ? `@${e.type}{${e.key},\n  title = {x}\n}` : '';
  return e;
};
const makeEntries = () => Array.from({ length: int(7) }, (_, n) => makeEntry(n));

const makeResult = (keys) => {
  const r = {
    key: pick(keys.length ? keys : KEYS),
    status: pick(['verified', 'mismatch', 'unverifiable', 'not-found']),
  };
  if (chance(0.7)) r.source = pick(['arxiv', 'crossref', 'dblp', 'openalex']);
  if (chance(0.7)) {
    const matched = { title: pick(TITLES), authors: [] };
    if (chance(0.8)) matched.doi = pick(DOIS);
    r.matched = matched;
  }
  if (chance(0.4)) r.location = { line: 1 + int(50), ...(chance(0.5) ? { file: 'refs.bib' } : {}) };
  if (chance(0.4)) {
    const n = {
      kind: pick(['retraction', 'withdrawal', 'retraction']),
      doi: pick(['10.1000/abc', '10.1145/3292500.3330701']),
    };
    if (chance(0.6)) n.noticeDoi = pick(['10.1000/notice', '']);
    if (chance(0.6)) n.date = pick(['2020-01-02', '2021-05', '']);
    if (chance(0.7))
      n.assertedBy = pick([
        'retraction-watch',
        'publisher',
        'Crossref',
        'constructor',
        '__proto__',
        'toString',
        '',
      ]);
    r.retraction = n;
  }
  if (chance(0.3)) r.retractionUnchecked = pick(['CrossRef timed out', 'HTTP 429', '']);
  return r;
};

const makeCase = () => {
  const roll = int(10);
  const entries = makeEntries();
  const keys = entries.map((e) => e.key);
  const results = Array.from({ length: int(5) }, () => makeResult(keys));
  switch (roll) {
    case 0:
      return { op: 'retracted', input: { entries, results } };
    case 1:
      return { op: 'unchecked', input: { entries, results } };
    case 2:
      return { op: 'published', input: { entries, results } };
    case 3:
      return { op: 'duplicate', input: { entries } };
    case 4:
      return {
        op: 'uncited',
        input: { entries, cited: Array.from({ length: int(4) }, () => pick(KEYS)) },
      };
    case 5:
      return { op: 'truncated', input: { entries } };
    case 6:
      return { op: 'acronym', input: { entries } };
    case 7:
      return { op: 'venue', input: { entries } };
    case 8:
      return { op: 'missing', input: { entries } };
    default: {
      let name = pick(VENUES);
      if (chance(0.4)) name += pick([' 2020', ' {x} \\cite*', '~12th', '\\', '', ' Workshop']);
      return { op: 'spelling', input: { name } };
    }
  }
};

const typescript = (c) => {
  const i = c.input;
  const byKey = new Map((i.entries ?? []).map((e) => [e.key, e]));
  switch (c.op) {
    case 'retracted':
      return extra.retractedProblems(i.results, byKey);
    case 'unchecked':
      return extra.retractionUncheckedProblems(i.results);
    case 'published':
      return extra.publishedVersionProblems(i.results, byKey);
    case 'duplicate':
      return extra.duplicateProblems(i.entries);
    case 'uncited':
      return extra.uncitedProblems(i.entries, i.cited);
    case 'truncated':
      return extra.truncatedAuthorsProblems(i.entries);
    case 'acronym':
      return extra.unprotectedAcronymProblems(i.entries);
    case 'venue':
      return extra.inconsistentVenueProblems(i.entries);
    case 'missing':
      return extra.missingVenueDoiProblems(i.entries);
    case 'spelling':
      return extra.venueSpelling(i.name);
    default:
      throw new Error(c.op);
  }
};

// Key order and 3 versus 3.0 do not matter: compare canonical JSON.
const canon = (value) => {
  if (Array.isArray(value)) return value.map(canon);
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((k) => [k, canon(value[k])]),
    );
  }
  return value;
};
const normal = (value) => JSON.stringify(canon(JSON.parse(JSON.stringify(value ?? null))));

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map(typescript);
if (capture) {
  const file = join(ROOT, 'tests/golden/refs/problems.json');
  mkdirSync(dirname(file), { recursive: true });
  // Keep a few cases of each kind and outcome (a hit and a miss of every builder).
  const seen = new Map();
  const chosen = [];
  cases.forEach((input, i) => {
    const output = expected[i] ?? null;
    const hit = Array.isArray(output) ? output.length > 0 : output !== null;
    const kind = `${input.op}:${hit}`;
    const count = seen.get(kind) ?? 0;
    if (count >= 14) return;
    seen.set(kind, count + 1);
    chosen.push({ input, output });
  });
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`problems-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`problems-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = normal(expected[i]);
  const b = normal(got[i]);
  if (a !== b) {
    console.error(
      `problems-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2500)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`problems-fuzz: ${cases.length} cases agree`);
