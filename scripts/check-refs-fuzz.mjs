#!/usr/bin/env node
// Differential fuzzing of the references check (packages/core/src/refs/check.ts and
// reviewer.ts: refsCheck, citeHint, missingKeys, bibIssueProblems, the rule table and the
// reviewer-flagged-reference rule) against the Rust modules `overfull-refs::check` and
// `overfull-refs::reviewer` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example check
//   node scripts/check-refs-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/check-refs-fuzz.mjs --capture   rewrite tests/golden/refs/check.json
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
const check = await import('../packages/core/src/refs/check.ts');
const reviewer = await import('../packages/core/src/refs/reviewer.ts');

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
const bin = join(ROOT, 'target/release/examples/check');

const TITLES = [
  'Attention is all you need',
  'A {BERT} study of "things"',
  'Müller & Gödel',
  'Deep residual learning',
  'x',
  '',
];
const DOIS = ['10.1000/abc', '10.1145/3292500.3330701', '10.48550/arXiv.1706.03762', ''];
const SOURCES = [
  'doi.org',
  'crossref',
  'dblp',
  'arxiv',
  'openalex',
  'semanticscholar',
  'acl',
  'europepmc',
];
const REASONS = [
  'offline',
  'skipped by author',
  'timeout',
  'no similar record',
  'lookup incomplete: api.crossref.org: network error; export.arxiv.org: timed out',
  'lookup incomplete: api.crossref.org returned a non-JSON page',
  'title differs (lookup incomplete: x)',
  'title differs ()',
  '',
  'résumé ünï',
  'api.crossref.org: network error',
  'export.arxiv.org: timed out; sparql.dblp.org returned a non-JSON page',
];
const FAIL_REASONS = [
  'api.crossref.org: timed out after 4000 ms',
  'api.crossref.org answered HTTP 429',
  'export.arxiv.org returned a non-JSON page',
  'www.ebi.ac.uk: network error',
  'plain text',
  'a.b: x',
  'x.org: ',
  'x.orgy returned',
  '',
];
const FILES = [undefined, undefined, 'refs.bib', 'sub/more.bib', ''];
const KEYS = ['a', 'b', 'c', 'Smith2020', 'ключ', 'd1', 'd2', 'e', 'undefined'];
const VENUES = [
  'NeurIPS',
  'NeurIPS 2023',
  'ICML',
  'Advances in Neural Information Processing Systems',
  'arXiv preprint arXiv:1706.03762',
  'CoRR',
  '',
];

const makeEntry = (n) => {
  const fields = {};
  const set = (name, values, p = 0.5) => {
    if (chance(p)) fields[name] = pick(values);
  };
  set('title', TITLES, 0.85);
  set(
    'author',
    ['Vaswani, Ashish and Shazeer, Noam', 'Vaswani, Ashish and others', 'Smith, John', ''],
    0.6,
  );
  set('year', ['2017', '2020', 'in press', ''], 0.7);
  set('doi', DOIS, 0.35);
  set('url', ['https://arxiv.org/abs/1706.03762', 'https://x.org', ''], 0.3);
  set('eprint', ['1706.03762', 'hep-th/9901001', ''], 0.2);
  set('archiveprefix', ['arXiv', ''], 0.1);
  set('journal', VENUES, 0.3);
  set('booktitle', VENUES, 0.3);
  set(
    'note',
    ['overfull: author-provided', 'overfull : AUTHOR-PROVIDED', 'overfull: skip', 'x'],
    0.12,
  );
  set('x-overfull', ['cite 2025-01-01 crossref abcdef012345', 'cite zz', ''], 0.1);
  const e = {
    key: pick(KEYS) + (chance(0.5) ? n : ''),
    type: pick(['article', 'inproceedings', 'misc', 'book']),
    fields,
  };
  if (chance(0.9)) e.line = 1 + int(60);
  const file = pick(FILES);
  if (file !== undefined) e.file = file;
  e.raw = chance(0.8) ? `@${e.type}{${e.key},\n  title = {x}\n}` : '';
  return e;
};
const makeEntries = () => Array.from({ length: int(7) }, (_, n) => makeEntry(n));

const makeResult = (keys) => {
  const r = {
    key: pick(keys.length ? keys : KEYS),
    status: pick(['verified', 'mismatch', 'unverifiable', 'not-found', 'error', 'error', 'error']),
  };
  if (chance(0.7)) r.source = pick(SOURCES.concat(['']));
  if (chance(0.6)) r.reason = pick(REASONS);
  if (chance(0.3)) r.query = pick(['title:foo|2020', 'doi:10.1/x', '']);
  if (chance(0.5)) {
    r.matched = { title: pick(TITLES), authors: ['A B'] };
    if (chance(0.7)) r.matched.doi = pick(DOIS);
    if (chance(0.3)) r.matched.year = pick([2017, 2020]);
  }
  if (chance(0.5))
    r.differences = Array.from({ length: int(4) }, () => ({
      field: pick(['title', 'author', 'year', 'doi', 'eprint']),
      bib: pick(['x', '10.1000/abc', 'Smith']),
      record: pick(['y', 'does not resolve', '2020']),
    }));
  if (chance(0.25))
    r.wrongWork = {
      field: pick(['doi', 'eprint']),
      id: pick(['10.1000/abc', '1706.03762']),
      title: pick(TITLES),
    };
  if (chance(0.2)) {
    r.ambiguous = { title: pick(TITLES) };
    if (chance(0.6)) r.ambiguous.year = pick([2017, 2020, 1e21]);
  }
  if (chance(0.15)) r.retitled = { eprint: '1706.03762', title: pick(TITLES) };
  if (chance(0.4)) r.failed = Array.from({ length: int(4) }, () => pick(SOURCES));
  if (chance(0.5))
    r.failures = Array.from({ length: int(4) }, () => ({
      source: pick(SOURCES),
      reason: pick(FAIL_REASONS),
    }));
  if (chance(0.5)) r.searched = Array.from({ length: int(5) }, () => pick(SOURCES));
  if (chance(0.15)) r.unproven = true;
  if (chance(0.3)) r.location = { line: 1 + int(50), ...(chance(0.5) ? { file: 'refs.bib' } : {}) };
  if (chance(0.15))
    r.retraction = {
      kind: pick(['retraction', 'withdrawal']),
      doi: pick(DOIS.slice(0, 3)),
      assertedBy: pick(['publisher', '']),
    };
  if (chance(0.1)) r.retractionUnchecked = pick(['CrossRef timed out', '']);
  return r;
};
// Many entries in one network state, so the folding of failures is reached.
const makeResults = (keys) => {
  if (chance(0.25)) {
    const reason = pick(REASONS.slice(4, 6).concat(REASONS.slice(10)));
    const n = 2 + int(5);
    return Array.from({ length: n }, (_, i) => ({
      key: keys[i % Math.max(keys.length, 1)] ?? KEYS[i % KEYS.length],
      status: chance(0.9) ? 'error' : 'unverifiable',
      reason,
      ...(chance(0.5) ? { location: { line: 1 + int(40) } } : {}),
    }));
  }
  if (chance(0.15)) {
    return Array.from({ length: 1 + int(4) }, () => ({
      key: pick(keys.length ? keys : KEYS),
      status: pick(['unverifiable', 'error', 'not-found']),
      reason: pick(['offline', 'offline', 'skipped by author']),
    }));
  }
  return Array.from({ length: int(6) }, () => makeResult(keys));
};

const makeTex = () =>
  Array.from({ length: 1 + int(2) }, (_, i) => ({
    path: pick(['main.tex', 'sec/a.tex', 'b.tex']) + (i ? '' : ''),
    content: Array.from({ length: 1 + int(12) }, () =>
      pick([
        'Some text \\cite{a} and \\citep{Smith2020,b}.',
        '% \\cite{c}',
        'plain line',
        'x \\cite{a}',
        'x \\cite{b}',
        '\\autocite{ключ}',
        '\\citet[p.~3]{d1}',
        '',
        '\\cite{missing1, missing2}',
      ]),
    ).join('\n'),
  }));
const makeRound = () => {
  const items = Array.from({ length: int(6) }, () => {
    const it = {};
    if (chance(0.85)) it.status = pick(['open', 'discuss', 'done', 'open', 7, null]);
    const t = {};
    if (chance(0.9)) t.file = pick(['main.tex', 'sec/a.tex', 'refs.bib', 'x.BIB', 5, 'b.tex']);
    if (chance(0.9)) t.line = pick([1, 2, 3, 3, 4, 5, 6, 10, 0, -1, 2.5, '3', 1e6]);
    if (chance(0.5)) t.end_line = pick([1, 3, 7, 100, 2.5, 0, 'x']);
    it.target = chance(0.95) ? t : pick([null, 'x', 5, [], undefined]);
    return it;
  });
  const doc = chance(0.9) ? { items } : pick([[], null, { items: 'x' }, 5, 'x']);
  const text = JSON.stringify(doc);
  return {
    path: pick(['.proofback/rounds/1.json', 'r2.json']),
    text: chance(0.05) ? 'not json' : text,
  };
};

const makeIssues = () =>
  Array.from({ length: int(4) }, () => ({
    line: 1 + int(40),
    message: pick([
      'duplicate field "year"',
      'undefined macro \\foo',
      'unbalanced braces',
      'Duplicate field',
      'x',
    ]),
    ...(chance(0.5) ? { key: pick(KEYS) } : {}),
  }));

const makeCase = () => {
  const roll = int(12);
  const entries = makeEntries();
  const keys = entries.map((e) => e.key);
  switch (roll) {
    case 0:
      return { op: 'rules', input: {} };
    case 1: {
      const input = { result: makeResult(keys) };
      if (chance(0.7)) input.entry = pick(entries.length ? entries : [makeEntry(0)]);
      return { op: 'hint', input };
    }
    case 2:
      return {
        op: 'issues',
        input: { issues: makeIssues(), ...(chance(0.6) ? { file: pick(['refs.bib', '']) } : {}) },
      };
    case 3: {
      const input = {
        cited: Array.from({ length: int(6) }, () => pick(KEYS.concat(['missing1', 'missing2']))),
        entries,
      };
      if (chance(0.7)) input.texFiles = makeTex();
      return { op: 'missing', input };
    }
    case 4:
      return { op: 'places', input: { text: makeRound().text } };
    case 5: {
      const known = ['a', 'b', 'Smith2020', 'd1', 'ключ', ...keys];
      const doubtful = Array.from({ length: 1 + int(6) }, () => ({
        key: pick(known),
        status: pick(['mismatch', 'not-found', 'unverifiable', 'verified', 'error']),
        ...(chance(0.2) ? { reason: 'offline' } : {}),
      }));
      return {
        op: 'reviewer',
        input: {
          rounds: Array.from({ length: 1 + int(3) }, makeRound),
          texFiles: makeTex(),
          entries,
          results: doubtful,
        },
      };
    }
    default: {
      const input = { results: makeResults(keys) };
      if (chance(0.85)) input.entries = entries;
      if (chance(0.4)) input.issues = makeIssues();
      if (chance(0.3)) input.bibFile = pick(['refs.bib', '']);
      if (chance(0.3)) input.extra = check.missingKeys(['zzz'], []);
      if (chance(0.5)) input.requireProvenance = true;
      if (chance(0.4)) {
        input.reportUncited = true;
        if (chance(0.8)) input.citedKeys = Array.from({ length: int(4) }, () => pick(KEYS));
      }
      if (chance(0.3)) {
        input.reviewRounds = Array.from({ length: int(3) }, makeRound);
        input.texFiles = makeTex();
      }
      return { op: 'check', input };
    }
  }
};

const typescript = (c) => {
  const i = c.input;
  switch (c.op) {
    case 'rules':
      return check.refsRules;
    case 'hint':
      return check.citeHint(i.result, i.entry);
    case 'issues':
      return check.bibIssueProblems(i.issues, i.file);
    case 'missing':
      return check.missingKeys(i.cited, i.entries, i.texFiles);
    case 'places':
      return reviewer.openItemPlaces(i.text);
    case 'reviewer':
      return reviewer.reviewerFlaggedProblems(i.rounds, i.texFiles, i.entries, i.results);
    case 'check':
      return check.refsCheck(i.results, i);
    default:
      throw new Error(c.op);
  }
};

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
  const file = join(ROOT, 'tests/golden/refs/check.json');
  mkdirSync(dirname(file), { recursive: true });
  const seen = new Map();
  const chosen = [];
  cases.forEach((input, i) => {
    const output = expected[i] ?? null;
    const hit = Array.isArray(output) ? output.length > 0 : true;
    const kind = `${input.op}:${input.op === 'check' ? output?.status : ''}:${hit}`;
    const count = seen.get(kind) ?? 0;
    if (count >= (input.op === 'rules' ? 1 : 25)) return;
    seen.set(kind, count + 1);
    chosen.push({ input, output });
  });
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`check-refs-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`check-refs-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = normal(expected[i]);
  const b = normal(got[i]);
  if (a !== b) {
    console.error(
      `check-refs-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2500)}\nts:   ${a.slice(0, 1800)}\nrust: ${b.slice(0, 1800)}`,
    );
    process.exit(1);
  }
}
console.log(`check-refs-fuzz: ${cases.length} cases agree`);
