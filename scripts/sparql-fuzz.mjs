#!/usr/bin/env node
// Differential fuzzing of dblp's SPARQL requests and rows (packages/core/src/refs/sources/dblp.ts)
// and of the CrossRef retraction reader (packages/core/src/refs/retraction.ts) against the Rust
// modules `overfull-refs::sparql` and `overfull-refs::retraction`
// (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example sparql
//   node scripts/sparql-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/sparql-fuzz.mjs --capture   rewrite tests/golden/refs/{sparql,retraction}.json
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
const { sparqlUrl, sparqlRows, wordSearchQuery, wordHits, detailsQuery, detailsFromRows } =
  await import('../packages/core/src/refs/sources/dblp.ts');
const { retractionOf, noticesIn, crossrefUpdatesUrl } = await import(
  '../packages/core/src/refs/retraction.ts'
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
const bin = join(ROOT, 'target/release/examples/sparql');
const maybe = (p, f) => (chance(p) ? f() : undefined);
const set = (o, k, v) => {
  if (v !== undefined) o[k] = v;
};

const TEXTS = [
  'Attention is all you need',
  'a b',
  'q"uo\\te\'s',
  'Müller & <Gödel>',
  '日本語 😀',
  ' x﻿y z',
  'plus+and%20space *-._~!',
  '',
  'x'.repeat(30),
  '퟿￿',
  '😀',
];
const text = () => pick(TEXTS);
const IRIS = [
  'https://dblp.org/rec/conf/a/A17',
  'https://dblp.org/rec/journals/b/B20',
  'https://dblp.org/rec/x/<C>"1 2',
  'https://dblp.org/rec/ d ',
  'https://dblp.org/rec/corr/abs-1706-03762',
];
const iri = () => pick(IRIS);
const binding = (value) => ({ type: 'literal', value });

// ---- SPARQL ops -------------------------------------------------------------------------

function urlCase() {
  return { op: 'url', input: text() + (chance(0.5) ? text() : '') };
}

function rowsCase() {
  const row = () =>
    pick([
      () => ({ p: binding(iri()), t: binding(text()) }),
      () => ({}),
      () => null,
      () => [],
      () => 'row',
      () => ({ p: null }),
    ])();
  const bindings = Array.from({ length: int(4) }, row);
  return {
    op: 'rows',
    input: pick([
      { results: { bindings } },
      { results: { bindings } },
      { results: { bindings: {} } },
      { results: [] },
      { results: null },
      {},
      { results: { bindings: bindings.filter((r) => r && typeof r === 'object') } },
    ]),
  };
}

function wordQueryCase() {
  const WORDS = ['attention', 'need', 'x2', 'a"b', 'c\\d', 'long', ''];
  return {
    op: 'word-query',
    input: {
      words: Array.from({ length: 1 + int(4) }, () => pick(WORDS)),
      length: int(200),
    },
  };
}

function hitsCase() {
  const row = () => {
    const r = {};
    set(
      r,
      'p',
      maybe(0.85, () => binding(chance(0.1) ? '' : iri())),
    );
    set(
      r,
      't',
      maybe(0.85, () => binding(chance(0.1) ? '' : text())),
    );
    return r;
  };
  return { op: 'hits', input: Array.from({ length: int(5) }, row) };
}

function detailsQueryCase() {
  return { op: 'details-query', input: Array.from({ length: int(4) }, iri) };
}

const YEARS = [
  '2017',
  '2020',
  '',
  '0x7E5',
  '1e21',
  '1e3',
  'abc',
  '2e3',
  '12',
  '9',
  ' 10 ',
  '-0',
  '1.5',
  '-5',
  '123456789012345678901234',
  '100',
  '1e22',
];
const VENUES = ['NeurIPS', 'ICML', 'ACL', '', '', '😀', 'Z', 'a'];
const DOIS = [
  '10.1/abc',
  'https://doi.org/10.1/xyz',
  'HTTP://DX.DOI.ORG/10.1/Q',
  'https://doi.org/',
  '10.48550/arXiv.1706.03762',
  'https://dx.doi.org/10.2/z',
  'ftp://doi.org/10.3/z',
  '',
];
const EES = [
  'https://doi.org/10.1/abc',
  'https://arxiv.org/abs/1706.03762v2',
  'https://example.org/p',
  'http://dx.doi.org/10.5/x',
  '',
  'https://aclanthology.org/x',
  'HTTPS://DOI.ORG/10.9/y',
];
const CLASSES = [
  'https://dblp.org/rdf/schema#Inproceedings',
  'https://dblp.org/rdf/schema#Article',
  'https://dblp.org/rdf/schema#Informal',
  'https://dblp.org/rdf/schema#Withdrawn',
  'https://dblp.org/rdf/schema#Publication',
  'https://dblp.org/rdf/schema#Data',
  'http://example.org/Article',
  'https://dblp.org/rdf/schema#',
];
const ORDINALS = ['1', '2', '3', '0', '', 'x', '1.5', '2', '10', '0x2', '-1'];
const AUTHORS = [
  'Ashish Vaswani',
  'Noam Shazeer 0002',
  'Jörg Müller',
  'Madonna',
  '',
  'Smith, John',
];

function detailsCase() {
  const iris = Array.from({ length: 1 + int(3) }, iri);
  const rows = [];
  for (let i = 0; i < 1 + int(6); i++) {
    const r = {};
    set(
      r,
      'p',
      maybe(0.97, () => binding(chance(0.7) ? iris[0] : pick(iris.concat(IRIS)))),
    );
    set(
      r,
      'title',
      maybe(0.8, () => binding(chance(0.1) ? '' : text())),
    );
    set(
      r,
      'year',
      maybe(0.6, () => binding(pick(YEARS))),
    );
    set(
      r,
      'venue',
      maybe(0.5, () => binding(pick(VENUES))),
    );
    set(
      r,
      'doi',
      maybe(0.5, () => binding(pick(DOIS))),
    );
    set(
      r,
      'ee',
      maybe(0.5, () => binding(pick(EES))),
    );
    set(
      r,
      'class',
      maybe(0.5, () => binding(pick(CLASSES))),
    );
    set(
      r,
      'o',
      maybe(0.6, () => binding(pick(ORDINALS))),
    );
    set(
      r,
      'n',
      maybe(0.6, () => binding(pick(AUTHORS))),
    );
    rows.push(chance(0.03) ? null : r);
  }
  return {
    op: 'details',
    input: { rows: rows.filter((r) => r !== null), iris: chance(0.1) ? iris.concat(iris) : iris },
  };
}

// ---- CrossRef retraction ops --------------------------------------------------------------

const ANY = () =>
  pick([null, 0, 1, 2020, 'text', '', true, false, [], {}, [1], { a: 1 }, 2020.5, -3]);
const SOURCES = ['retraction-watch', 'publisher', '', 'x', 1, true, { a: 1 }, null, 0];
const NOTICE_DOIS = ['10.1/NOTICE', '10.1/n', '', null, 5, true, ['x'], 'İX'];
const WORK_DOIS = ['10.1/ABC', '10.1/abc', '10.2/z', 'İSTANBUL', '', null, 7, true, { a: 1 }];

function dateParts() {
  return pick(chance(0.6) ? VALID_DATES : ALL_DATES);
}
const VALID_DATES = [[[2020, 5, 17]], [[2020, 5]], [[2020]], [[2020, null, 17]], [[1999, 12, 1]]];
const ALL_DATES = [
  [[2020, 5, 17]],
  [[2020, 5]],
  [[2020]],
  [[2020, null, 17]],
  [[5, 5, 5]],
  [[2020.5, 3]],
  [[1e21, 1e-7, 123456789.123]],
  [[0, 1, 2]],
  [[null]],
  [[]],
  [],
  [['2020', 5]],
  [[true, 5, 6]],
  [[-3, -4, 12345]],
  ['2020'],
  [''],
  [5],
  [true],
  [{}],
  [null],
  'abc',
  '',
  5,
  {},
  { 0: [2020, 1] },
  [[{ x: 1 }, 5, 6]],
];

function updateEntry() {
  const u = {};
  set(
    u,
    'type',
    maybe(0.97, () =>
      pick(['retraction', 'retraction', 'withdrawal', 'withdrawal', 'correction', 'x', 5]),
    ),
  );
  set(
    u,
    'DOI',
    maybe(0.7, () => pick(chance(0.7) ? NOTICE_DOIS.slice(0, 3) : NOTICE_DOIS)),
  );
  set(
    u,
    'source',
    maybe(0.6, () => pick(chance(0.7) ? SOURCES.slice(0, 3) : SOURCES)),
  );
  set(
    u,
    'updated',
    maybe(0.8, () => {
      const dp = dateParts();
      return chance(0.1) ? pick(['x', 5, null, [], true]) : { 'date-parts': dp };
    }),
  );
  return u;
}

function work() {
  if (chance(0.01)) return pick([null, 5, 'x', [], true]);
  const w = {};
  set(
    w,
    'DOI',
    maybe(0.95, () => (chance(0.7) ? pick(WORK_DOIS.slice(0, 4)) : pick(WORK_DOIS))),
  );
  set(
    w,
    'updated-by',
    maybe(0.9, () => {
      if (chance(0.03)) return ANY();
      return Array.from({ length: int(4) }, () => (chance(0.02) ? ANY() : updateEntry()));
    }),
  );
  return w;
}

function retractionCase() {
  return { op: 'retraction', input: work() };
}

function noticesCase() {
  const items = Array.from({ length: int(5) }, () =>
    chance(0.5)
      ? work()
      : { DOI: pick(['10.1/a', '10.1/A', '10.2/b']), 'updated-by': [updateEntry()] },
  );
  return {
    op: 'notices',
    input: pick([
      { message: { items } },
      { message: { items } },
      { message: { items } },
      { message: { items: {} } },
      { message: {} },
      { message: [] },
      { message: null },
      {},
      [],
    ]),
  };
}

function updatesUrlCase() {
  const DOIS2 = [
    '10.1/a',
    '10.1/B c',
    '10.1/ü',
    '10.1/a,b',
    '10.1/😀',
    '10.1/*-._~',
    '10.1/a+b%20',
  ];
  const c = {
    dois: Array.from({ length: 1 + int(4) }, () => pick(DOIS2)),
  };
  set(
    c,
    'mailto',
    maybe(0.6, () => pick(['me@example.org', '', 'a b@x.y', 'ü@x.y'])),
  );
  return { op: 'updates-url', input: c };
}

const makeCase = () =>
  pick([
    urlCase,
    rowsCase,
    wordQueryCase,
    hitsCase,
    detailsQueryCase,
    detailsCase,
    detailsCase,
    detailsCase,
    retractionCase,
    retractionCase,
    retractionCase,
    noticesCase,
    noticesCase,
    updatesUrlCase,
  ])();

const guard = (f) => {
  try {
    return { ok: f() ?? null };
  } catch (err) {
    return { error: err instanceof TypeError ? 'TypeError' : err.message };
  }
};
const typescript = (c) => {
  const i = c.input;
  switch (c.op) {
    case 'url':
      return sparqlUrl(i);
    case 'rows':
      return guard(() => sparqlRows(i));
    case 'word-query':
      return wordSearchQuery(i.words, i.length);
    case 'hits':
      return wordHits(i);
    case 'details-query':
      return detailsQuery(i);
    case 'details':
      return detailsFromRows(i.rows, i.iris);
    case 'retraction':
      return guard(() => retractionOf(i));
    case 'notices':
      return guard(() => [...noticesIn(i)]);
    case 'updates-url':
      return crossrefUpdatesUrl(i.dois, i.mailto);
    default:
      throw new Error(c.op);
  }
};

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
  const groups = {
    sparql: new Set(['url', 'rows', 'word-query', 'hits', 'details-query', 'details']),
    retraction: new Set(['retraction', 'notices', 'updates-url']),
  };
  for (const [name, ops] of Object.entries(groups)) {
    const file = join(ROOT, `tests/golden/refs/${name}.json`);
    mkdirSync(dirname(file), { recursive: true });
    const chosen = cases
      .map((input, i) => ({ input, output: expected[i] ?? null }))
      .filter((c) => ops.has(c.input.op))
      .slice(0, 400);
    writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
    console.log(`sparql-fuzz: wrote ${chosen.length} cases to ${file}`);
  }
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`sparql-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(canon(expected[i] ?? null));
  const b = JSON.stringify(canon(got[i]));
  if (a !== b) {
    console.error(
      `sparql-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`sparql-fuzz: ${cases.length} cases agree`);
