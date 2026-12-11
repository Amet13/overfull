#!/usr/bin/env node
// Differential fuzzing of the verdict decisions that need no network
// (packages/core/src/refs/verify.ts: fromAssessment, withBrokenIds, noMatch and their
// helpers) against the Rust module `overfull-refs::verdict` (docs/design/rust-rewrite.md,
// phase 4).
//
//   cargo build --release -p overfull-refs --example verdict
//   node scripts/verdict-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/verdict-fuzz.mjs --capture   rewrite tests/golden/refs/verdict.json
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
const verify = await import('../packages/core/src/refs/verify.ts');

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
const bin = join(ROOT, 'target/release/examples/verdict');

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
const TITLES = [
  'Attention is all you need',
  'A <i>Study</i> of <b>Things</b>',
  'Müller & Gödel',
  'Deep residual learning',
  'Generative Adversarial Nets',
  '',
  'x <mml:math>y</mml:math> z',
];
const NAMES = ['Smith', 'Müller', 'van der Berg', 'O’Neil', '李'];
const GIVEN = ['John', 'A.', '', undefined, 'Zoë'];
const DOIS = ['10.1000/abc', '10.1145/3292500.3330701', '10.48550/arXiv.1706.03762'];
const TEXTS = [
  'timeout',
  'HTTP 429',
  'bot wall (403)',
  'unexpected error: TypeError',
  'dblp: rate limited',
  '',
  'résumé; ünï',
];
const YEARS = [2017, 2020, 1999, 0, 2021, 1e21, 1e-7, 2020.5, -3];
const WS = ['', ' ', '\t', ' ', ' ', '﻿', '​', '\n'];

const makeRecord = () => {
  const r = {
    source: pick(SOURCES),
    title: pick(TITLES),
    authors: Array.from({ length: int(4) }, () => {
      const given = pick(GIVEN);
      return given === undefined ? { family: pick(NAMES) } : { given, family: pick(NAMES) };
    }),
    years: Array.from({ length: int(4) }, () => pick(YEARS)),
  };
  if (chance(0.5)) r.venue = pick(['NeurIPS', '', 'J. Mach. Learn. Res.']);
  if (chance(0.5)) r.doi = pick(DOIS.concat(['']));
  if (chance(0.3)) r.url = pick(['https://x.org/a', '']);
  if (chance(0.5)) r.type = pick(['journal-article', 'arxiv', '']);
  if (chance(0.3)) r.arxivId = '1706.03762';
  if (chance(0.5)) r.arxivVersion = pick([1, 2, 12, 0, 1e21]);
  return r;
};
const makeSearched = () => {
  const list = [...new Set(Array.from({ length: int(6) }, () => pick(SOURCES)))];
  if (chance(0.4) && !list.includes('crossref')) list.push('crossref');
  return list;
};
const makeFailures = () =>
  Array.from({ length: int(5) }, () => ({ source: pick(SOURCES), reason: pick(TEXTS) }));
const makeDiff = () => ({
  field: pick(['title', 'author', 'year', 'doi', 'eprint']),
  bib: pick(['x', '10.1000/abc', '1706.03762', 'Smith']),
  record: pick(['y', 'does not resolve', '2020']),
});
const makeAssessment = (record) => ({
  record,
  verdict: pick(['verified', 'mismatch', 'none']),
  titleScore: pick([0, 0.5, 0.89, 0.9, 0.95, 1]),
  authorOverlap: chance(0.5) ? null : pick([0, 0.5, 1]),
  yearDiff: pick([null, 0, 1, 2, 1]),
  differences: Array.from({ length: int(3) }, makeDiff),
  differentWork: chance(0.4),
  score: 1,
});
const makeIds = (forDoi) => {
  const ids = {};
  if (chance(0.6) || forDoi) ids.doi = pick(DOIS.concat(forDoi ? [] : ['']));
  if (chance(0.5)) ids.arxivId = pick(['1706.03762', '', 'hep-th/9901001']);
  if (chance(0.3)) ids.openreviewId = pick(['abc12345', '']);
  return ids;
};
const makeEvidence = (extra = {}) => {
  const ev = {
    assessments: Array.from({ length: int(3) }, () => makeAssessment(makeRecord())),
    searched: makeSearched(),
    failures: makeFailures(),
    doiMissing: chance(0.25),
    arxivMissing: chance(0.25),
    doiUnchecked: false,
    queries: Array.from({ length: int(3) }, () =>
      pick(['title:foo|2020', 'doi:10.1/x', 'arxiv:1']),
    ),
  };
  return Object.assign(ev, extra);
};
const makeBase = () => {
  const base = { key: pick(['k', 'Smith2020', 'ключ']), status: 'unverifiable' };
  if (chance(0.4)) base.location = { line: int(100) + 1, file: 'refs.bib' };
  if (chance(0.2)) base.differences = [makeDiff()];
  if (chance(0.2)) base.reason = 'old reason';
  if (chance(0.2)) base.query = 'doi:10.1/x';
  return base;
};

const makeCase = () => {
  const roll = int(10);
  if (roll === 0) return { op: 'quorum', input: { searched: makeSearched() } };
  if (roll === 1) return { op: 'name', input: { source: pick(SOURCES) } };
  if (roll === 2) return { op: 'matched', input: { record: makeRecord() } };
  if (roll === 3) {
    const input = { key: pick(['a', 'b', 'c']), ignore: [pick(['a', 'z'])].slice(int(2)) };
    const note = () =>
      pick([
        '',
        'overfull: skip',
        'Overfull : SKIP',
        `overfull${pick(WS)}:${pick(WS)}skip`,
        'overfulI:skip',
        'overfull;skip',
        'x overfull:skipper',
      ]);
    if (chance(0.6)) input.note = note();
    if (chance(0.6)) input.annote = note();
    return { op: 'skipped', input };
  }
  if (roll === 4) {
    const list = Array.from({ length: int(5) }, () => pick(SOURCES));
    return chance(0.5)
      ? { op: 'sources-text', input: { sources: list } }
      : { op: 'last-failures', input: { failures: makeFailures() } };
  }
  if (roll === 5) return { op: 'failures-text', input: { failures: makeFailures() } };
  if (roll === 6 || roll === 7) {
    const a = makeAssessment(makeRecord());
    const input = { base: makeBase(), a, ev: makeEvidence() };
    if (chance(0.5)) {
      const newest = makeRecord();
      const same = chance(0.6);
      input.ev.retitled = {
        record: same ? a.record : { ...a.record, title: `${a.record.title}x` },
        newest,
      };
      input.same = same;
    }
    return { op: 'from', input };
  }
  if (roll === 8) {
    return {
      op: 'broken',
      input: {
        result: { ...makeBase(), status: 'verified' },
        ids: makeIds(false),
        ev: makeEvidence(),
      },
    };
  }
  const kind = pick(['scholarly', 'scholarly', 'maybe-indexed', 'not-indexed']);
  const ev = makeEvidence();
  const input = {
    base: makeBase(),
    entryType: pick([
      'article',
      'book',
      'inbook',
      'phdthesis',
      'mastersthesis',
      'misc',
      'techreport',
    ]),
    kind,
    ev,
    ids: makeIds(ev.doiMissing),
  };
  if (chance(0.5)) {
    input.sources = Array.from({ length: int(5) }, () => pick(SOURCES));
  }
  if (chance(0.3)) input.ev.searched = ['crossref', pick(['dblp', 'openalex', 'semanticscholar'])];
  if (chance(0.4)) {
    for (const a of input.ev.assessments) a.titleScore = pick([0, 0.95]);
  }
  return { op: 'no-match', input };
};

const typescript = (c) => {
  const i = c.input;
  switch (c.op) {
    case 'quorum':
      return verify.notFoundQuorum(i.searched);
    case 'name':
      return verify.sourceName(i.source);
    case 'matched':
      return verify.toMatched(i.record);
    case 'skipped': {
      const fields = {};
      if (i.note !== undefined) fields.note = i.note;
      if (i.annote !== undefined) fields.annote = i.annote;
      return verify.isSkipped({ key: i.key, fields }, new Set(i.ignore));
    }
    case 'sources-text':
      return verify.sourcesText(i.sources);
    case 'last-failures':
      return verify.lastFailures(i.failures);
    case 'failures-text':
      return verify.failuresText(i.failures);
    case 'from':
      return verify.fromAssessment(i.base, i.a, evidence(i.ev));
    case 'broken':
      return verify.withBrokenIds(i.result, i.ids, evidence(i.ev));
    case 'no-match': {
      const entry = { key: 'k', type: i.entryType, fields: {} };
      const ctx = { opts: i.sources ? { sources: i.sources } : {} };
      return verify.noMatch(ctx, i.base, entry, i.kind, i.ids, evidence(i.ev));
    }
    default:
      throw new Error(c.op);
  }
};
const evidence = (ev) => ({ ...ev, searched: new Set(ev.searched) });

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

// The `retitled` identity flag is only for the TypeScript side: a case whose retitled
// record merely equals the assessed one (without being it) never occurs here.
const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => {
  if (c.op === 'from' && c.input.ev.retitled && c.input.same) {
    c.input.ev.retitled.record = c.input.a.record; // same object, as in verifyEntry
  }
  return typescript(c);
});

if (capture) {
  const file = join(ROOT, 'tests/golden/refs/verdict.json');
  mkdirSync(dirname(file), { recursive: true });
  const chosen = cases.map((input, i) => ({ input, output: expected[i] ?? null })).slice(0, 700);
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`verdict-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`verdict-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = normal(expected[i]);
  const b = normal(got[i]);
  if (a !== b) {
    console.error(
      `verdict-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2500)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`verdict-fuzz: ${cases.length} cases agree`);
