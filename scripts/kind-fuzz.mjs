#!/usr/bin/env node
// Differential fuzzing of the reference identifiers and entry kinds: compares the TypeScript
// (packages/core/src/refs/kind.ts and the id parsers in refs/sources) with the Rust module
// `overfull-refs::{ids, kind}` (docs/design/rust-rewrite.md, phase 4).
//
//   cargo build --release -p overfull-refs --example kind
//   node scripts/kind-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/kind-fuzz.mjs --capture   rewrite tests/golden/refs/kind.json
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
const K = await import('../packages/core/src/refs/kind.ts');
const { parseDoi } = await import('../packages/core/src/refs/sources/doi.ts');
const { parseArxivId } = await import('../packages/core/src/refs/sources/arxiv.ts');
const { parseAclId } = await import('../packages/core/src/refs/sources/acl.ts');
const { parsePmid, parsePmcid } = await import('../packages/core/src/refs/sources/europepmc.ts');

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
const bin = join(ROOT, 'target/release/examples/kind');

const DOIS = [
  '10.1000/abc',
  '10.1007/978-3-030-58452-8\\_13',
  '10.1145/3292500.3330701',
  '10.18653/v1/2020.acl-main.1',
  '10.18653/V1/P19-1001',
  '10.48550/arXiv.2401.12345',
  '10.1/short',
  '10.12345678901/long',
  '10.1234/a%20b',
  '10.1234/%E2%82%AC',
  '10.1234/%ZZ',
  '10.1234/%C3',
  '10.1234/x.,;',
  '10.1234/UPPER.Case',
  '10.1234/{x}',
  '10.1234/a b',
  '10.1234/İ',
];
const ARXIV = [
  '2401.12345',
  '2401.12345v2',
  '2401.1234',
  'hep-th/9901001',
  'hep-th/9901001v3',
  'math.GT/0309136',
  'cs.LG/0309136',
  'arXiv:2401.12345',
  'arXiv: 2401.12345v1',
  'ARXIV:2401.12345',
  'https://arxiv.org/abs/2401.12345v2',
  'http://export.arxiv.org/pdf/2401.12345.pdf',
  'www.arxiv.org/abs/hep-th/9901001',
  'https://doi.org/10.48550/arXiv.2401.12345',
  '10.48550/arxiv.2401.12345',
  'abs/2401.12345',
  '2401.123456',
  '24011.12345',
  ' 2401.12345 ',
  'arXiv preprint arXiv:2401.12345',
  'CoRR abs/2401.12345',
  'arxiv.org/abs/ 2401.12345v00',
  'arXiv:2401.12345v99999999999999999999',
];
const ACL = [
  '2020.acl-main.1',
  '2021.findings-emnlp.100',
  '2020.iwclul-1.4',
  'P19-1001',
  'p19-1001',
  'W12-3903',
  'https://aclanthology.org/2020.acl-main.1/',
  'https://aclanthology.org/2020.acl-main.1.pdf',
  'https://www.aclanthology.org/P19-1001.bib',
  'https://aclweb.org/anthology/P19-1001',
  'https://aclanthology.org/2020.acl-main.1?x=1#y',
  'ACL: 2020.acl-main.1',
  '10.18653/v1/2020.acl-main.1',
  'https://doi.org/10.18653/v1/P19-1001',
  'doi: 10.18653/v1/2020.acl-main.1',
  '2020.acl-main',
  'aclanthology.org/2020.acl-main.1.PDF',
  'X'.repeat(600),
];
const PUBMED = [
  'PMID:19872477',
  'pmid 19872477',
  'PMID: 1234567890',
  '19872477',
  'https://pubmed.ncbi.nlm.nih.gov/19872477/',
  'pubmed.ncbi.nlm.nih.gov/19872477',
  'https://www.ncbi.nlm.nih.gov/pubmed/19872477',
  'PMC2323736',
  'pmc2323736/',
  'https://www.ncbi.nlm.nih.gov/pmc/articles/PMC2323736/',
  'https://pmc.ncbi.nlm.nih.gov/articles/PMC2323736',
  'https://europepmc.org/article/PMC/PMC2323736',
  'https://europepmc.org/articles/PMC2323736',
  'PMC',
];
const OPENREVIEW = [
  'https://openreview.net/forum?id=abc123XYZ',
  'https://openreview.net/pdf?id=abc123XYZ',
  'https://www.openreview.net/forum?id=abc_-123',
  '\\url{https://openreview.net/forum?id=abc123XYZ}',
  '\\url{ https://openreview.net/forum?id=abc123XYZ }',
  'https://openreview.net/forum?id=ab',
  'https://openreview.net/forum?x=1&id=abc123XYZ&id=other12345',
  'https://openreview.net/attachment?id=abc123XYZ',
  'https://example.com/forum?id=abc123XYZ',
  'openreview.net/forum?id=abc123XYZ',
  'https://openreview.net/forum?id=%61bc123',
  'https://openreview.net/forum?id=a+b123',
  '\\url{}',
  '\\url{',
];
const JUNK = ['', ' ', 'x', 'Smith', 'https://example.com', '{', '}', '\\&', 'é', '😀', '\n'];
const ALL_IDS = [...DOIS, ...ARXIV, ...ACL, ...PUBMED, ...OPENREVIEW, ...JUNK];

const idText = () => mutate(pick(ALL_IDS));
const mutate = (id) => {
  let s = id;
  if (chance(0.08)) s = `${pick(JUNK)}${s}`;
  if (chance(0.08)) s = `${s}${pick(JUNK)}`;
  if (chance(0.06)) s = s.toUpperCase();
  if (chance(0.06)) s = `{${s}}`;
  if (chance(0.06)) s = s.replaceAll('_', '\\_');
  return s;
};

const TYPES = [
  'article',
  'inproceedings',
  'conference',
  'incollection',
  'book',
  'misc',
  'techreport',
  'report',
  'standard',
  'manual',
  'online',
  'software',
  'dataset',
  'phdthesis',
  'patent',
  'unpublished',
];
const BODIES = [
  'IETF',
  'The ISO',
  'W3C',
  'National Institute of Standards and Technology',
  'ISO/IEC',
  'Acme University',
  '{IEEE} Standards Association',
  'ITU-T',
  'ITUX',
  'Unicode Consortium',
  'the  OASIS',
  '',
];
const STD_IDS = [
  'RFC 2616',
  'rfc-8446',
  'RFC8446',
  'ISO/IEC 27001',
  'ISO 9001',
  'IEEE Std 802.11',
  'IEEE 754-2019',
  'NIST SP 800-53',
  'FIPS PUB 197',
  'ITU-T H.264',
  'ETSI TS 123 501',
  'ECMA-262',
  '3GPP TS 38.211',
  'W3C Recommendation',
  'Attention is all you need',
  'ISO 90',
  'ANSI X9.62',
];
const STD_URLS = [
  'https://www.rfc-editor.org/rfc/rfc2616',
  'https://datatracker.ietf.org/doc/html/rfc8446',
  'https://www.w3.org/TR/html5/',
  'https://nvlpubs.nist.gov/nistpubs/x.pdf',
  'https://www.iso.org/standard/1.html',
  'https://example.com/page',
  '\\url{https://www.rfc-editor.org/rfc/rfc2616}',
];

const field = {
  doi: () => (chance(0.7) ? idText() : pick(DOIS)),
  eprint: () => (chance(0.7) ? idText() : pick(ARXIV)),
  eprinttype: () => pick(['arXiv', 'arxiv', 'pubmed', 'PMID', 'pmc', 'pmcid', 'x', '']),
  archiveprefix: () => pick(['arXiv', 'ARXIV', 'arxiv', 'x', '']),
  pmid: () => pick(['19872477', 'PMID:1', '12345678901', ' 42 ', 'x']),
  pmcid: () => pick(['PMC2323736', 'pmc1', 'PMC', '']),
  url: () => {
    const r = random();
    if (r < 0.2) return `https://doi.org/${pick(DOIS)}`;
    if (r < 0.3) return `\\url{https://dx.doi.org/${pick(DOIS)}}`;
    if (r < 0.4) return pick(STD_URLS);
    return idText();
  },
  howpublished: () => (chance(0.3) ? pick(STD_URLS) : `\\url{${idText()}}`),
  journal: () =>
    pick(['arXiv preprint arXiv:2401.12345v3', 'CoRR', 'Nature', 'arXiv:hep-th/9901001', idText()]),
  journaltitle: () => pick(['arXiv', 'arxiv.org/abs/2401.12345', 'J. Foo']),
  note: () => pick([idText(), 'arXiv:2401.12345v2', 'See arxiv 2401.12345', 'In press']),
  booktitle: () => pick(['Proc. X', 'NeurIPS']),
  publisher: () => pick(BODIES),
  institution: () => pick(BODIES),
  organization: () => pick(BODIES),
  school: () => 'MIT',
  author: () => 'Smith, John',
  number: () => pick(STD_IDS),
  title: () => pick(STD_IDS),
  series: () => pick(STD_IDS),
};
const FIELD_NAMES = Object.keys(field);

function makeEntry() {
  const fields = {};
  for (let n = int(6); n >= 0; n--) {
    const name = pick(FIELD_NAMES);
    fields[name] = field[name]();
  }
  return { type: pick(TYPES), fields };
}

const OPS = ['doi', 'arxiv', 'acl', 'pmid', 'pmcid', 'openreview', 'unescape'];
function makeCase() {
  const r = int(10);
  if (r < 4) {
    const op = pick(OPS);
    const own = {
      doi: DOIS,
      arxiv: ARXIV,
      acl: ACL,
      pmid: PUBMED,
      pmcid: PUBMED,
      openreview: OPENREVIEW,
    };
    return { op, a: own[op] && chance(0.7) ? mutate(pick(own[op])) : idText() };
  }
  return {
    op: pick(['identifiers', 'identifiers', 'kind', 'kind', 'standard', 'reason']),
    entry: makeEntry(),
  };
}

function typescript(c) {
  switch (c.op) {
    case 'doi':
      return parseDoi(c.a);
    case 'arxiv':
      return parseArxivId(c.a);
    case 'acl':
      return parseAclId(c.a);
    case 'pmid':
      return parsePmid(c.a);
    case 'pmcid':
      return parsePmcid(c.a);
    case 'openreview':
      return K.parseOpenReviewId(c.a);
    case 'unescape':
      return K.unescapeTexId(c.a);
    default: {
      const entry = {
        key: 'k',
        type: c.entry.type,
        fields: { ...c.entry.fields },
        line: 1,
        raw: '',
      };
      if (c.op === 'identifiers') return K.identifiersOf(entry);
      if (c.op === 'standard') return K.isStandard(entry);
      if (c.op === 'reason') return K.notIndexedReason(entry);
      return K.entryKind(entry, K.identifiersOf(entry));
    }
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map(typescript);

if (capture) {
  const file = join(ROOT, 'tests/golden/refs/kind.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 700).map((input, i) => ({ input, output: expected[i] ?? null })),
      null,
      1,
    )}\n`,
  );
  console.log(`kind-fuzz: wrote 700 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`kind-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(expected[i] ?? null);
  const b = JSON.stringify(got[i]);
  if (a !== b) {
    console.error(
      `kind-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1000)}\nrust: ${b.slice(0, 1000)}`,
    );
    process.exit(1);
  }
}
console.log(`kind-fuzz: ${cases.length} cases agree`);
