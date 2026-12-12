#!/usr/bin/env node
// Differential fuzzing of packages/core/src/refs/entry.ts (entries from index records and
// from publisher BibTeX, key generation, TeX sanitizing, the x-overfull provenance) and the
// provenance decisions of verify.ts (hasValidProvenance, isUnproven) against the Rust module
// `overfull-refs::entry` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example entry
//   node scripts/entry-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/entry-fuzz.mjs --capture   rewrite tests/golden/refs/entry.json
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
const ent = await import('../packages/core/src/refs/entry.ts');
const verify = await import('../packages/core/src/refs/verify.ts');
const { sha256Hex } = await import('../packages/core/src/refs/sha256.ts');
const { asciiNormalizeTitle } = await import('../packages/core/src/refs/normalize.ts');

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
const bin = join(ROOT, 'target/release/examples/entry');

const join2 = (list) => list.join('');
const TOKENS = {
  entity: [
    '&amp;',
    '&AMP;',
    '&lt;',
    '&gt;',
    '&quot;',
    '&apos;',
    '&nbsp;',
    '&ndash;',
    '&mdash;',
    '&#39;',
    '&#x2014;',
    '&#X41;',
    '&#65;',
    '&#0;',
    '&#x0;',
    '&#99999999999999999999;',
    '&#x110000;',
    '&#x10FFFF;',
    '&constructor;',
    '&toString;',
    '&__proto__;',
    '&hasOwnProperty;',
    '&unknown;',
    '&;',
    '&#;',
    '& amp;',
    '&amp',
    'plain ',
    'é',
    '😀',
    '&#x1F600;',
    '&Amp;',
    '&ſ;',
  ],
  emoji: [
    '😀',
    '👍🏽',
    '❤️',
    '©',
    '‍',
    '︎',
    '️',
    ' ',
    '  ',
    '\n',
    '.',
    ',',
    ';',
    '}',
    '!',
    'a',
    'Bé',
    '🇫🇷',
    '🧑‍💻',
    '✔',
    '⚠',
    '1️⃣',
    ' ',
    ' ',
  ],
  tex: [
    '\\',
    '\\\\',
    '$',
    '$$',
    '&',
    '%',
    '#',
    '_',
    '^',
    '^^',
    '~',
    '{',
    '}',
    'a',
    'b',
    ' ',
    '\n',
    '\t',
    '\\textbf',
    '\\alpha',
    '\\pdfextension',
    '\\input',
    '\\i',
    '\\"',
    "\\'",
    '\\&',
    '\\_',
    '\\^^5c',
    '\\@',
    '\\ ',
    '\\\n',
    'é',
    '\\TeX',
    '\\mathrm',
    '\\frac',
    '\\csname',
    '\\Gamma',
    '\\textit{x}',
    '\\c',
    '\\ss',
    '\\lbrace',
    'x_1',
    '$x^2$',
    '\\\\textbf',
    '😀',
    '\\😀',
  ],
};
const makeText = (kind) => join2(Array.from({ length: int(10) }, () => pick(TOKENS[kind])));

const NAMES = [
  'Vaswani, Ashish',
  'Ashish Vaswani',
  '{ATLAS Collaboration}',
  'van der Aalst, Wil',
  'Godel, Kurt',
  'Müller, Hans',
  'de la Cruz, Ana',
  'Ongaro, Diego',
  'Plato',
  'Dr. Smith Jr.',
  '{The Team}',
  'Łukasz Kaiser',
  'x',
];
const makeAuthors = () => {
  const n = int(4);
  const list = Array.from({ length: n }, () => pick(NAMES));
  if (chance(0.2)) list.push('others');
  return list.join(' and ');
};
const TITLES = [
  'Attention is all you need',
  'Attention Is All You Need!',
  'The search for a consensus algorithm',
  'On the Über-theory of {BERT}',
  'A study of {LSTM}s and $x_A$',
  'The',
  'On a',
  'A of the',
  'Über Größe',
  'Ünïcode — dash: and more',
  '$\\alpha$-divergences',
  'Gödel, Escher, Bach',
  '',
  ' ',
  '日本語のタイトル',
  'Test & test_1 100% #1',
  'ß and ø and æ',
  'x',
  'Deep learning',
];
const YEARS = ['2017', '1931', '14', 'c. 2020', '20201', ' 2020 ', '', 'in press 2019 and 2020'];
const DOIS = [
  '10.1000/ABC',
  '10.1145/3292500.3330701',
  ' 10.1000/x  y ',
  '',
  '10.48550/arXiv.1706.03762',
];
const URLS = [
  'https://doi.org/10.1000/abc',
  'HTTPS://DX.DOI.ORG/10.1/x',
  ' https://doi.org/x ',
  'https://x.org/doi.org',
  'https://arxiv.org/abs/1706.03762',
  'not a url',
  'https://doi.org.evil.com/',
  '',
  'doi.org',
  'https://user@doi.org/a',
  'https://doi.org:443/a',
];
const TYPES = [
  'article',
  'inproceedings',
  'ARTICLE',
  'Misc',
  'book',
  'constructor',
  'İnproceedings',
  'ΑΣ',
];
const KEYS = ['a', 'Smith2020', 'ключ', 'k:1', 'x y', 'ΑΣ', '', 'a\u001fb'];

const makeFields = () => {
  const fields = {};
  const set = (name, make, p) => {
    if (chance(p)) fields[name] = make();
  };
  set('title', () => pick(TITLES), 0.85);
  set('author', makeAuthors, 0.7);
  set('editor', makeAuthors, 0.2);
  set('year', () => pick(YEARS), 0.6);
  set('date', () => pick(YEARS), 0.2);
  set('doi', () => pick(DOIS), 0.4);
  set('eprint', () => pick(['1706.03762', 'arXiv:1706.03762v2', '', 'hep-th/9901001']), 0.2);
  set('url', () => pick(URLS), 0.3);
  set(
    'note',
    () =>
      pick([
        'overfull: author-provided',
        'OVERFULL :  Author-Provided',
        'x',
        'overfull:author-providedx',
        '',
      ]),
    0.15,
  );
  set('annote', () => pick(['overfull: author-provided', 'nothing']), 0.05);
  set('journal', () => pick(['Nature', 'J. Mach. Learn. Res.']), 0.2);
  return fields;
};

const WORDS = [
  'Attention',
  'Deep',
  'Learning',
  'for',
  'ß',
  'Über',
  'Neural',
  'Nets',
  '<i>x</i>',
  '&amp;',
  '😀',
  'TeX_1',
  '{Braces}',
  '$x$',
];
const makeRecord = () => {
  const r = {
    source: pick(['arxiv', 'crossref', 'dblp', 'openalex', 'semanticscholar', 'acl']),
    title: Array.from({ length: 1 + int(5) }, () => pick(WORDS)).join(' '),
    authors: Array.from({ length: int(4) }, () => {
      const a = {
        family: pick(['Vaswani', 'Müller', 'van der Aalst', 'O&Neil', 'Łuk_asz', '😀', '{x}', '']),
      };
      if (chance(0.7)) a.given = pick(['Ashish', 'Hans & Co', '', 'J.', '100%']);
      return a;
    }),
    years: Array.from({ length: int(4) }, () => pick([2017, 2020, 1999, 0, 14, 2023.5])),
  };
  if (chance(0.7)) {
    r.venue = pick([
      'NeurIPS',
      'NIPS',
      'ECCV (1)',
      'ECCV (12)',
      'ECCV ()',
      'ECCV (x)',
      'ECCV ( 1)',
      'ICML ',
      ' (3)',
      'J. Mach. Learn. Res.',
      'Proc. VLDB Endow.',
      'constructor',
      'toString',
      '__proto__',
      'Some Journal & Co',
      'ICLR (3) ',
      'NAACL-HLT',
      'USENIX ATC',
      '',
    ]);
  }
  if (chance(0.5)) r.doi = pick(['10.1000/abc', '10.48550/arXiv.1706.03762', '']);
  if (chance(0.3)) r.url = pick(['https://x.org/a', '']);
  if (chance(0.7)) {
    r.type = pick([
      'journal-article',
      'proceedings-article',
      'book-chapter',
      'Journal Articles',
      'article',
      'report',
      'constructor',
      'toString',
      '__proto__',
      'hasOwnProperty',
      'other',
      '',
    ]);
  }
  if (chance(0.3)) r.arxivId = pick(['1706.03762', '', 'hep-th/9901001']);
  return r;
};

const MACROS = [
  '\\textbf{Bold}',
  '\\"{o}',
  '{\\ss}',
  '\\pdfextension obj file{x}',
  '\\input{x}',
  'a\\i',
  '\\TeX',
  '$\\alpha$',
  '$\\csname x$',
  '^^5c',
  'A &amp; B',
  '😀',
  '100%',
  'x_1',
  '\\\\',
  '\\\n',
];
const makePublisher = () => {
  const fieldNames = [
    'title',
    'booktitle',
    'journal',
    'publisher',
    'series',
    'collection',
    'pages',
    'author',
    'year',
    'doi',
    'url',
    'issn',
    'abstract',
    'keywords',
    'month',
    'volume',
    'language',
    'copyright',
    'note',
  ];
  const lines = [];
  const used = new Set();
  const n = int(10);
  for (let k = 0; k < n; k++) {
    const name = pick(fieldNames);
    if (used.has(name)) continue;
    used.add(name);
    let value;
    if (name === 'pages') value = pick(['1–10', '1 -- 10', '12—20', '3-4', '5 – 6', '7']);
    else if (name === 'author') value = makeAuthors();
    else if (name === 'url') value = pick(URLS);
    else if (name === 'doi') value = pick(['10.1/x', '']);
    else if (name === 'year') value = pick(YEARS);
    else value = Array.from({ length: 1 + int(3) }, () => pick(MACROS.concat(TITLES))).join(' ');
    lines.push(`  ${name} = {${value}}`);
  }
  if (!used.has('title') && chance(0.8)) lines.push(`  title = {${pick(TITLES)}}`);
  const body = lines.join(',\n');
  const text = `@${pick(['article', 'inproceedings', 'book', 'misc'])}{${pick(['k1', 'a:b'])},\n${body}\n}`;
  return chance(0.05) ? pick(['', 'no entry', '@article{k,}']) : text;
};

const WHEN = ['2020-01-02', '2021-12-31', 'x'];
const SOURCES = ['crossref', 'dblp', 'arxiv', 'a b'];
const makeProvenance = () => {
  const fields = makeFields();
  let e = { type: pick(TYPES), key: pick(KEYS), fields };
  const roll = random();
  if (roll < 0.35) e = ent.markCited(e, pick(SOURCES), pick(WHEN));
  else if (roll < 0.5) {
    // A marker written before titles kept non-ASCII letters.
    const canonical = ent.provenanceCanonical(e).split('\u001f');
    canonical[2] = asciiNormalizeTitle(e.fields.title ?? '');
    const hash = sha256Hex(canonical.join('\u001f')).slice(0, 12);
    e.fields['x-overfull'] = `cite ${pick(SOURCES)} 2020-01-02 ${hash}`;
  } else if (roll < 0.6) {
    e = ent.markCited(e, 'crossref', '2020-01-02');
    e.fields.title = `${e.fields.title ?? ''} changed`;
  } else if (roll < 0.7) {
    e.fields['x-overfull'] = pick([
      'cite crossref 2020-01-02 0123456789ab',
      'cite  crossref\n2020-01-02   0123456789AB',
      'cite x 2020-1-2 0123456789ab',
      'oops',
      '',
    ]);
  }
  const status = pick(['verified', 'mismatch', 'unverifiable', 'not-found']);
  const reason = pick([undefined, 'skipped by author', 'x', '']);
  return { entry: e, source: pick(SOURCES), day: pick(WHEN), status, reason };
};

const makeCase = () => {
  const roll = int(12);
  switch (roll) {
    case 0:
      return { op: 'key', input: { entry: { fields: makeFields() } } };
    case 1:
      return { op: 'unescape', input: { text: makeText('entity') } };
    case 2:
      return { op: 'pictographs', input: { text: makeText('emoji') } };
    case 3:
      return { op: 'loose', input: { text: makeText('tex') } };
    case 4:
      return { op: 'escape', input: { text: makeText('tex') } };
    case 5:
    case 6:
      return { op: 'sanitize', input: { text: makeText('tex') } };
    case 7:
    case 8:
      return { op: 'record', input: { record: makeRecord() } };
    case 9:
      return {
        op: 'publisher',
        input: { bibtex: makePublisher(), doi: pick(['10.1000/abc', '10.1/Z']) },
      };
    default:
      return { op: 'provenance', input: makeProvenance() };
  }
};

const full = (e) => ({
  key: e.key ?? '',
  type: e.type ?? '',
  fields: e.fields ?? {},
  line: 0,
  raw: '',
});
const typescript = (c) => {
  const i = c.input;
  switch (c.op) {
    case 'key':
      return ent.generateKey(full(i.entry));
    case 'unescape':
      return ent.htmlUnescape(i.text);
    case 'pictographs':
      return ent.stripPictographs(i.text);
    case 'loose':
      return ent.escapeLooseTex(i.text);
    case 'escape':
      return ent.escapeTex(i.text);
    case 'sanitize':
      return ent.sanitizeTexValue(i.text);
    case 'record':
      return ent.entryFromRecord(i.record);
    case 'publisher':
      return ent.entryFromPublisherBibtex(i.bibtex, i.doi) ?? null;
    case 'provenance': {
      const e = full(i.entry);
      const marked = ent.markCited(e, i.source, i.day);
      return {
        canonical: ent.provenanceCanonical(e),
        hash: ent.provenanceHash(e),
        marked: marked.fields['x-overfull'],
        of: ent.provenanceOf(e) ?? null,
        ofMarked: ent.provenanceOf(marked) ?? null,
        authorProvided: ent.isAuthorProvided(e),
        valid: verify.hasValidProvenance(e),
        validMarked: verify.hasValidProvenance(marked),
        unproven: verify.isUnproven(e, { key: e.key, status: i.status, reason: i.reason }),
      };
    }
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
  const file = join(ROOT, 'tests/golden/refs/entry.json');
  mkdirSync(dirname(file), { recursive: true });
  // Keep a few cases of each kind and outcome.
  const seen = new Map();
  const chosen = [];
  cases.forEach((input, i) => {
    const output = expected[i] ?? null;
    const hit = output !== null && output !== '' && output !== false;
    const kind = `${input.op}:${hit}`;
    const count = seen.get(kind) ?? 0;
    if (count >= 22) return;
    seen.set(kind, count + 1);
    chosen.push({ input, output });
  });
  writeFileSync(file, `${JSON.stringify(chosen, null, 1)}\n`);
  console.log(`entry-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`entry-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = normal(expected[i]);
  const b = normal(got[i]);
  if (a !== b) {
    console.error(
      `entry-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2500)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`entry-fuzz: ${cases.length} cases agree`);
