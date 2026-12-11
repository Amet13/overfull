#!/usr/bin/env node
// Differential fuzzing of the readers of the arXiv, Europe PMC, dblp and ACL Anthology
// clients: compares the TypeScript (packages/core/src/refs/sources/{arxiv,europepmc,dblp,acl}.ts)
// with the Rust module `overfull-refs::clients` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example clients
//   node scripts/clients-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/clients-fuzz.mjs --capture   rewrite tests/golden/refs/clients.json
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
const { parseArxivFeed } = await import('../packages/core/src/refs/sources/arxiv.ts');
const { fromEuropePmc } = await import('../packages/core/src/refs/sources/europepmc.ts');
const { fromDblp, sparqlWords } = await import('../packages/core/src/refs/sources/dblp.ts');
const { parseAclBib } = await import('../packages/core/src/refs/sources/acl.ts');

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
const bin = join(ROOT, 'target/release/examples/clients');

const WORDS = [
  'Attention',
  'is',
  'all',
  'you',
  'need',
  'Deep',
  'the',
  'learning',
  'Müller',
  'naïve',
  '日本語',
  'GAN',
  'Gödel',
  'Long',
  'Short-Term',
  "Amazon's",
  'key-value',
  'x2',
  'using',
  'İstanbul',
  '😀',
];
const NAMES = [
  'John Smith',
  'Ashish Vaswani',
  'Smith, John',
  'van der Aalst, Wil',
  'Jörg Müller',
  'Madonna',
  'Jane Doe 0002',
  'Jane Doe 12345',
  'A. B. Zhang',
  '{ATLAS Collaboration}',
  '',
  '  ',
  'Erdős, Paul',
  'Sholts SB',
];
const pad = (s) => (chance(0.1) ? `  ${s}\t` : s);
const title = () =>
  pad(Array.from({ length: int(8) }, () => pick(WORDS)).join(chance(0.1) ? '\n ' : ' '));
const maybe = (p, f) => (chance(p) ? f() : undefined);
const set = (o, k, v) => {
  if (v !== undefined) o[k] = v;
};
const DATES = [
  '2017-06-12T17:57:34Z',
  '1990-01-01',
  '1991',
  '2e3x',
  '2e3',
  ' 202',
  '',
  '0x7E5',
  '2023-08-02',
  '1e10',
  '20😀',
  '+2e3',
  'abcd',
  '2024',
];

function arxivEntry() {
  const parts = [];
  const add = (name, text, attrs = '') => parts.push(`<${name}${attrs}>${text}</${name}>`);
  if (chance(0.9))
    add(
      'id',
      pick([
        'http://arxiv.org/abs/1706.03762v7',
        'https://arxiv.org/abs/hep-th/9901001v2',
        'http://arxiv.org/abs/2401.12345',
        'http://arxiv.org/api/errors#incorrect_id_format',
        'http://example.org/x',
        '',
        'http://arxiv.org/abs/cs.LG/0101001v99999999999',
      ]),
    );
  if (chance(0.9)) {
    const t = title();
    add(
      'title',
      pick([
        t,
        `<![CDATA[${t}]]>`,
        `${t} &amp; &lt;b&gt; &#x41; &#65; &quot;q&quot; &apos;`,
        `${t} &amp;lt;`,
        '',
        `<![CDATA[${t}`,
      ]),
      chance(0.2) ? ' type="html"' : '',
    );
  }
  if (chance(0.8)) add('published', pick(DATES));
  if (chance(0.8)) add('updated', pick(DATES));
  for (let i = int(4); i > 0; i--) {
    add('author', `\n  <name>${pick(NAMES)}</name>\n`, chance(0.1) ? ' x="1"' : '');
  }
  if (chance(0.2)) parts.push('<author><affiliation>X</affiliation></author>');
  if (chance(0.3))
    add('arxiv:doi', pick(['10.1/ABC', '', '10.48550/arXiv.1706.03762']), ' xmlns:arxiv="u"');
  if (chance(0.3)) add('arxiv:journal_ref', pick(['NeurIPS 2017', ' ICML ', '']));
  if (chance(0.1)) parts.push('<idx>nope</idx><title-x>nope</title-x>');
  return `<entry>${parts.join(chance(0.5) ? '\n' : '')}</entry>`;
}

function arxiv() {
  const entries = Array.from({ length: int(4) }, arxivEntry).join('\n');
  const feed = chance(0.9) ? `<?xml version="1.0"?><feed xmlns="x">${entries}</feed>` : entries;
  return { op: 'arxiv', input: feed };
}

function epmc() {
  const o = {};
  set(
    o,
    'title',
    maybe(0.9, () => pick([title(), `${title()}.`, ' T. ', '.', '', '  '])),
  );
  set(
    o,
    'id',
    maybe(0.8, () => pick(['123', 'PMC1', ''])),
  );
  set(
    o,
    'source',
    maybe(0.8, () => pick(['MED', 'PPR', 'PMC', ''])),
  );
  set(
    o,
    'doi',
    maybe(0.5, () => pick(['10.1/ABC', ''])),
  );
  set(
    o,
    'pubYear',
    maybe(0.7, () => pick(['2020', '1999', '0', '', 'abc', ' 2001 ', '2020.5', 2018, null])),
  );
  set(
    o,
    'firstPublicationDate',
    maybe(0.6, () => pick(DATES)),
  );
  set(
    o,
    'authorString',
    maybe(0.6, () =>
      pick([
        'Hitchcock DI.',
        'Sholts SB, Esteban J.',
        'Smith A, Jones B,  ,',
        'WHO Group',
        '',
        'Solo',
        ' ABCDE',
        'Müller XY',
      ]),
    ),
  );
  set(
    o,
    'authorList',
    maybe(0.6, () => ({
      author: Array.from({ length: int(4) }, () => {
        const a = {};
        set(
          a,
          'lastName',
          maybe(0.7, () => pick(['Smith', ' Müller ', ''])),
        );
        set(
          a,
          'firstName',
          maybe(0.6, () => pick(['John', '', ' A '])),
        );
        set(
          a,
          'collectiveName',
          maybe(0.3, () => pick(['WHO', '', null, ' Grp '])),
        );
        set(
          a,
          'fullName',
          maybe(0.3, () => pick(['Full Name', ' ', ''])),
        );
        return a;
      }),
    })),
  );
  set(
    o,
    'journalInfo',
    maybe(0.6, () => {
      if (chance(0.1)) return null;
      const j = {};
      set(
        j,
        'yearOfPublication',
        maybe(0.7, () => pick([2019, 0, 2019.5, '2019', null])),
      );
      set(
        j,
        'journal',
        maybe(0.7, () =>
          chance(0.1)
            ? null
            : {
                ...(chance(0.7) ? { title: pick(['Nature', '', null]) } : {}),
                ...(chance(0.5) ? { medlineAbbreviation: pick(['Nat', '']) } : {}),
              },
        ),
      );
      return j;
    }),
  );
  set(
    o,
    'bookOrReportDetails',
    maybe(0.3, () => (chance(0.1) ? null : { yearOfPublication: pick([2001, 0, 2002]) })),
  );
  return { op: 'epmc', input: o };
}

function dblp() {
  const o = {};
  set(
    o,
    'title',
    maybe(0.9, () => pick([title(), `${title()}.`, '.', ''])),
  );
  set(
    o,
    'authors',
    maybe(0.8, () => {
      if (chance(0.1)) return {};
      const one = () => (chance(0.1) ? {} : { text: pick(NAMES) });
      return { author: chance(0.5) ? one() : Array.from({ length: int(4) }, one) };
    }),
  );
  set(
    o,
    'venue',
    maybe(0.6, () => pick(['NeurIPS', ['ICML', 'x'], [], '', ['']])),
  );
  set(
    o,
    'year',
    maybe(0.8, () => pick(['2020', '1999', '', 'abc', ' 2001 ', '2020.5', '0x10', null, 2018])),
  );
  set(
    o,
    'type',
    maybe(0.5, () => pick(['Conference and Workshop Papers', ''])),
  );
  set(
    o,
    'doi',
    maybe(0.5, () =>
      pick([
        '10.1/ABC',
        '10.48550/arXiv.1706.03762',
        '10.48550/ARXIV.hep-th/9901001',
        '10.48550/arxiv.1\n2',
        '10.48550/arxiv.',
        '',
      ]),
    ),
  );
  set(
    o,
    'ee',
    maybe(0.6, () =>
      pick([
        'https://doi.org/10.1/x',
        ['https://arxiv.org/abs/1706.03762v5', 'https://x.org'],
        'HTTP://ARXIV.ORG/abs/1234.5678V2',
        'https://arxiv.org/abs/1706.03762',
        ['https://x.org', 'https://arxiv.org/abs/hep-th/9901001v2'],
        [],
        '',
        null,
      ]),
    ),
  );
  set(
    o,
    'url',
    maybe(0.4, () => pick(['https://dblp.org/rec/x', ''])),
  );
  return { op: 'dblp', input: o };
}

function words() {
  return { op: 'words', input: title() };
}

const TYPES = [
  'inproceedings',
  'article',
  'book',
  'incollection',
  'phdthesis',
  'misc',
  'Proceedings',
  'constructor',
  '__proto__',
  'toString',
];
function acl() {
  const f = [];
  const add = (k, v) => v !== undefined && f.push(`  ${k} = ${v},`);
  add(
    'title',
    maybe(0.9, () => pick([`"${title()}"`, `{${title()} {BERT}}`, '"{M}\\"uller"', '""', '{\\&}'])),
  );
  add(
    'author',
    maybe(
      0.8,
      () =>
        `"${Array.from({ length: int(4) }, () => pick(['Smith, John', 'Vaswani, Ashish', 'Jörg Müller', '{ATLAS Collaboration}', 'others'])).join(' and ')}"`,
    ),
  );
  add(
    'year',
    maybe(0.8, () =>
      pick(['"2020"', '2019', '"Nov 2018"', '"x20201"', '"1234 5678"', '""', '"12345"']),
    ),
  );
  add(
    'booktitle',
    maybe(0.5, () => pick(['"Proceedings of {ACL}"', '""', '"A  B\n C"'])),
  );
  add(
    'journal',
    maybe(0.3, () => pick(['"TACL"', '""'])),
  );
  add(
    'doi',
    maybe(0.5, () => pick(['"10.18653/V1/2020.ACL-MAIN.1"', '""'])),
  );
  add(
    'url',
    maybe(0.5, () => pick(['"https://aclanthology.org/x"', '""'])),
  );
  const bib = `@${pick(TYPES)}{key,\n${f.join('\n')}\n}\n`;
  return { op: 'acl', input: chance(0.05) ? `% nothing\n${chance(0.5) ? '' : bib}` : bib };
}

const makeCase = () => pick([arxiv, arxiv, epmc, epmc, dblp, dblp, words, acl, acl])();
const typescript = (c) =>
  c.op === 'arxiv'
    ? parseArxivFeed(c.input)
    : c.op === 'epmc'
      ? fromEuropePmc(c.input)
      : c.op === 'dblp'
        ? fromDblp(c.input)
        : c.op === 'words'
          ? sparqlWords(c.input)
          : parseAclBib(c.input);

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
  const file = join(ROOT, 'tests/golden/refs/clients.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 600).map((input, i) => ({ input, output: expected[i] ?? null })),
      null,
      1,
    )}\n`,
  );
  console.log(`clients-fuzz: wrote 600 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`clients-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(canon(expected[i] ?? null));
  const b = JSON.stringify(canon(got[i]));
  if (a !== b) {
    console.error(
      `clients-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1500)}\nrust: ${b.slice(0, 1500)}`,
    );
    process.exit(1);
  }
}
console.log(`clients-fuzz: ${cases.length} cases agree`);
