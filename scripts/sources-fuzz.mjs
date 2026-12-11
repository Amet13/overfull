#!/usr/bin/env node
// Differential fuzzing of the index record readers: compares the TypeScript
// (packages/core/src/refs/sources/{csl,openalex,semanticscholar}.ts) with the Rust module
// `overfull-refs::sources` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example sources
//   node scripts/sources-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/sources-fuzz.mjs --capture   rewrite tests/golden/refs/sources.json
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
const { fromCsl } = await import('../packages/core/src/refs/sources/csl.ts');
const { fromOpenAlex } = await import('../packages/core/src/refs/sources/openalex.ts');
const { fromSemanticScholar } = await import(
  '../packages/core/src/refs/sources/semanticscholar.ts'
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
const bin = join(ROOT, 'target/release/examples/sources');

const WORDS = [
  'Attention',
  'is',
  'all',
  'you',
  'need',
  'Deep',
  'residual',
  'learning',
  'Müller',
  'naïve',
  '日本語',
  'GAN',
  'ARXIV',
  'Bayesian',
  'graphs',
];
const NAMES = [
  'John Smith',
  'Ashish Vaswani',
  'Kaiming He',
  'Smith, John',
  'van der Aalst, Wil',
  'Jörg Müller',
  'Madonna',
  'ATLAS Collaboration',
  'A. B. Zhang',
  'Li',
  '',
  '  ',
  'Erdős, Paul',
  'Jean-Luc Picard Jr.',
  'others',
];
const pad = (s) => (chance(0.1) ? `  ${s}\t` : s);
const title = () => pad(Array.from({ length: 1 + int(8) }, () => pick(WORDS)).join(' '));
const maybe = (p, f) => (chance(p) ? f() : undefined);
const set = (o, k, v) => {
  if (v !== undefined) o[k] = v;
};

const part = () =>
  pick([2017, 2018, 2020, 1999, 0, -5, 2019.5, '2021', ' 2022 ', '', 'abc', null, '0x7e5', true]);
const date = () => {
  const r = random();
  if (r < 0.05) return {};
  if (r < 0.1) return { 'date-parts': [] };
  if (r < 0.15) return { 'date-parts': [[]] };
  return { 'date-parts': [[part(), int(12)]] };
};
const listOrString = (make) => {
  const v = make();
  return chance(0.4) ? [v, make()] : v;
};

function csl() {
  const o = {};
  set(
    o,
    'title',
    maybe(0.9, () => (chance(0.1) ? ['', title()] : listOrString(title))),
  );
  set(
    o,
    'subtitle',
    maybe(0.3, () => (chance(0.3) ? pick(WORDS) : listOrString(() => `a ${pick(WORDS)}`))),
  );
  set(
    o,
    'author',
    maybe(0.85, () =>
      Array.from({ length: int(5) }, () => {
        const a = {};
        set(
          a,
          'family',
          maybe(0.7, () => pick(['Smith', 'He', ' Müller ', '', 'Zhang'])),
        );
        set(
          a,
          'name',
          maybe(0.2, () => pick(['OpenAI', ' ', 'Group'])),
        );
        set(
          a,
          'literal',
          maybe(0.1, () => 'Lit'),
        );
        set(
          a,
          'given',
          maybe(0.7, () => pick(['John', ' A. ', '', 'Jörg'])),
        );
        if (chance(0.05)) a.family = null;
        return a;
      }),
    ),
  );
  for (const k of ['issued', 'published-print', 'published-online', 'published']) {
    set(
      o,
      k,
      maybe(0.5, () => date()),
    );
  }
  set(
    o,
    'container-title',
    maybe(0.5, () => listOrString(() => pick(['NeurIPS', ' ICML ', '', 'Nature']))),
  );
  set(
    o,
    'DOI',
    maybe(0.6, () => pick(['10.1/ABC', '10.1000/X.Y', ''])),
  );
  set(
    o,
    'URL',
    maybe(0.4, () => 'https://doi.org/10.1/x'),
  );
  set(
    o,
    'type',
    maybe(0.7, () => pick(['journal-article', 'proceedings-article', 'posted-content', ''])),
  );
  set(
    o,
    'is-referenced-by-count',
    maybe(0.5, () => pick([0, 5, 1200, '7'])),
  );
  return { op: 'csl', source: pick(['crossref', 'doi.org']), input: o };
}

function openalex() {
  const o = {};
  set(
    o,
    'display_name',
    maybe(0.8, () => (chance(0.1) ? '' : title())),
  );
  set(
    o,
    'title',
    maybe(0.5, () => title()),
  );
  if (chance(0.05)) o.display_name = null;
  set(
    o,
    'publication_year',
    maybe(0.8, () => pick([2017, 2020, 0, 1999, null])),
  );
  set(
    o,
    'doi',
    maybe(0.6, () =>
      pick([
        'https://doi.org/10.1/ABC',
        'HTTP://DOI.ORG/10.1/x',
        'http://doi.org/10.2/Y',
        '10.3/Z',
        'https://dx.doi.org/10.1/q',
        '',
      ]),
    ),
  );
  set(
    o,
    'type',
    maybe(0.8, () => pick(['article', 'preprint', 'book', 'dataset', ''])),
  );
  set(
    o,
    'cited_by_count',
    maybe(0.6, () => pick([0, 3, 4000])),
  );
  set(
    o,
    'authorships',
    maybe(0.85, () =>
      Array.from({ length: int(5) }, () =>
        chance(0.1) ? {} : { author: { display_name: pick(NAMES) } },
      ),
    ),
  );
  set(
    o,
    'primary_location',
    maybe(0.7, () => {
      const l = {};
      set(
        l,
        'source',
        maybe(0.8, () => (chance(0.1) ? null : { display_name: pick(['Nature', '', 'ICML']) })),
      );
      set(
        l,
        'landing_page_url',
        maybe(0.6, () => pick(['https://example.org/p', ''])),
      );
      return l;
    }),
  );
  return { op: 'openalex', input: o };
}

function s2() {
  const o = {};
  set(
    o,
    'title',
    maybe(0.9, () => (chance(0.1) ? '  ' : title())),
  );
  set(
    o,
    'paperId',
    maybe(0.8, () => 'abc123'),
  );
  set(
    o,
    'year',
    maybe(0.8, () => pick([2017, 2020, 0, null])),
  );
  set(
    o,
    'venue',
    maybe(0.7, () =>
      pick(['arXiv', 'ArXiv.org', 'CoRR', 'corrupt', 'arxiv_x', ' arXiv ', 'NeurIPS', '', '  ']),
    ),
  );
  set(
    o,
    'citationCount',
    maybe(0.6, () => pick([0, 12])),
  );
  set(
    o,
    'authors',
    maybe(0.85, () =>
      Array.from({ length: int(5) }, () => (chance(0.1) ? {} : { name: pick(NAMES) })),
    ),
  );
  set(
    o,
    'externalIds',
    maybe(0.7, () => {
      if (chance(0.1)) return null;
      const e = {};
      set(
        e,
        'DOI',
        maybe(0.5, () => pick(['10.1/ABC', ''])),
      );
      set(
        e,
        'ArXiv',
        maybe(0.6, () => pick(['1706.03762', '1706.03762v5', 'cs/0101001v12', 'v3', '1234v', ''])),
      );
      return e;
    }),
  );
  set(
    o,
    'publicationTypes',
    maybe(0.7, () =>
      chance(0.1)
        ? null
        : Array.from({ length: int(3) }, () =>
            pick(['JournalArticle', 'Conference', 'Book', 'BookSection', 'Review', 'constructor']),
          ),
    ),
  );
  set(
    o,
    'journal',
    maybe(0.4, () => (chance(0.1) ? null : { name: pick(['CoRR', 'Nature', '']) })),
  );
  return { op: 's2', input: o };
}

const makeCase = () => pick([csl, openalex, s2])();
const typescript = (c) =>
  c.op === 'csl'
    ? fromCsl(c.input, c.source)
    : c.op === 'openalex'
      ? fromOpenAlex(c.input)
      : fromSemanticScholar(c.input);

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
  const file = join(ROOT, 'tests/golden/refs/sources.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 600).map((input, i) => ({ input, output: expected[i] ?? null })),
      null,
      1,
    )}\n`,
  );
  console.log(`sources-fuzz: wrote 600 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`sources-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(canon(expected[i] ?? null));
  const b = JSON.stringify(canon(got[i]));
  if (a !== b) {
    console.error(
      `sources-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`sources-fuzz: ${cases.length} cases agree`);
