#!/usr/bin/env node
// Differential test of the network side of the reference checks (packages/core/src/refs:
// http.ts, search.ts, lookup.ts, sources/*, retraction.ts, verify.ts) against the Rust
// modules of `overfull-refs` (docs/design/rust-rewrite.md, phase 4).
//
// The network is replaced by the recordings in packages/core/test/fixtures/refs (http.json,
// http-sources.json): `verifyEntries` and `lookup` run on them in TypeScript (one entry at a
// time, as bench/refs/run.mjs does) and in Rust, and the lists of RefResults, the requests
// made and the cache keys written must agree. The HTTP client (retries, Retry-After,
// circuit breaker, spacing) runs on scripted answers, and the pure helpers (retryAfterMs,
// queryKind, pickTitleMatch, the dblp tie-break order) on random input.
//
//   cargo build --release -p overfull-refs --example verify
//   node scripts/verify-fuzz.mjs [--rounds 300] [--seed 1]
//   node scripts/verify-fuzz.mjs --capture   rewrite tests/golden/refs/verify.json
//
// Exits 1 on the first divergence.

import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

process.env.TZ = 'UTC';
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
const src = (path) => join(ROOT, 'packages/core/src', path);
const { parseBib } = await import(src('bib/index.ts'));
const { verifyEntries, lookup, queryKind, AmbiguousLookupError } = await import(
  src('refs/index.ts')
);
const { pickTitleMatch } = await import(src('refs/lookup.ts'));
const { HttpClient, getJson, retryAfterMs, SourceUnavailableError } = await import(
  src('refs/http.ts')
);
const { recordedFetch, readFixture } = await import(
  join(ROOT, 'packages/core/test/fixtures/refs/fake-fetch.ts')
);
const { CASES: SOURCE_CASES, LOOKUPS } = await import(
  join(ROOT, 'packages/core/test/fixtures/refs/sources-cases.mjs')
);
const { LOOKUP_QUERIES } = await import(join(ROOT, 'packages/core/test/fixtures/refs/queries.mjs'));

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 300);
const capture = process.argv.includes('--capture');
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const chance = (p) => random() < p;
const bin = join(ROOT, 'target/release/examples/verify');

// ---- cases ----

const replayOptions = {
  arxivIntervalMs: 0,
  crossrefIntervalMs: 0,
  retryDelayMs: 0,
  dblpSparqlIntervalMs: 0,
};

const fixedCases = () => {
  const cases = [];
  const verify = (file, opts = {}, extra = {}) =>
    cases.push({ op: 'verify', input: { file, opts, ...extra } });
  verify('real.bib');
  verify('fabricated.bib');
  verify('errors.bib');
  verify('real.bib', { openalexKey: 'key' }, { limit: 20 });
  verify('real.bib', { semanticScholarKey: 'key', mailto: 'a@b.example' }, { limit: 12 });
  verify('real.bib', { checkRetractions: true }, { limit: 25 });
  verify('real.bib', { requireProvenance: true }, { limit: 25 });
  verify('real.bib', { sources: ['crossref', 'doi.org'] }, { limit: 25 });
  verify('real.bib', { sources: ['dblp'] }, { limit: 12 });
  verify('real.bib', { offline: true, requireProvenance: true }, { limit: 12 });
  verify('real.bib', { ignore: ['lamport2001paxos', 'ongaro2014search'] }, { limit: 12 });
  verify('fabricated.bib', { requireProvenance: true, checkRetractions: true }, { limit: 12 });
  verify('real.bib', { cache: true }, { limit: 14, runs: 2 });
  verify('real.bib', { cache: true, refresh: true }, { limit: 8, runs: 2 });
  verify('errors.bib', { cache: true }, { runs: 2 });
  for (const c of SOURCE_CASES) {
    verify(c.file, c.opts);
    verify(c.file, { ...c.opts, cache: true }, { runs: 2 });
  }
  for (const query of [...LOOKUP_QUERIES, ...LOOKUPS]) {
    cases.push({ op: 'lookup', input: { query, opts: {} } });
  }
  for (const query of [
    'Attention Is All You Need',
    'Deep Residual Learning for Image Recognition',
    'In Search of an Understandable Consensus Algorithm',
    'Literate Programming',
    'arXiv:1706.03762',
  ]) {
    cases.push({
      op: 'lookup',
      input: { query, opts: { hint: { author: 'Vaswani', year: 2017 } } },
    });
    cases.push({ op: 'lookup', input: { query, opts: { sources: ['crossref', 'arxiv'] } } });
    cases.push({
      op: 'lookup',
      input: { query, opts: { openalexKey: 'k', titleBudgetMs: -1000 } },
    });
  }
  return cases;
};

const BASE_TITLES = [
  'Literate Programming',
  'Attention Is All You Need',
  'In Search of an Understandable Consensus Algorithm',
  'Deep Residual Learning for Image Recognition',
  'On the Origin of Species',
  'A Mathematical Theory of Communication',
];
const SURNAMES = ['Knuth', 'Vaswani', 'Ongaro', 'He', 'Darwin', 'Shannon', 'Müller', 'O’Brien'];
const SOURCES = ['arxiv', 'crossref', 'dblp', 'openalex', 'semanticscholar', 'europepmc'];
const TYPES = [
  'journal-article',
  'proceedings-article',
  'posted-content',
  'preprint',
  'book',
  'Conference and Workshop Papers',
  'Informal and Other Publications',
  'Journal Articles',
  'other',
  undefined,
];

const titleVariant = (t) => {
  const roll = int(6);
  if (roll === 0) return t.toLowerCase();
  if (roll === 1) return `${t}.`;
  if (roll === 2) return t.replace(/ /, '  ');
  if (roll === 3) return t.slice(0, 3) + t.slice(4);
  if (roll === 4) return `${pick(BASE_TITLES)}`;
  return t;
};

const makeRecord = (title) => {
  const r = {
    source: pick(SOURCES),
    title: titleVariant(title),
    authors: Array.from({ length: int(3) + 1 }, () => {
      const family = pick(SURNAMES);
      return chance(0.6) ? { given: 'A.', family } : { family };
    }),
    years: Array.from({ length: int(3) }, () => 1975 + int(50)),
  };
  const type = pick(TYPES);
  if (type) r.type = type;
  if (chance(0.5)) r.doi = pick(['10.1/x', '10.48550/arxiv.1706.03762', '10.2/Y']);
  if (chance(0.4)) r.arxivId = pick(['1706.03762', '2401.00001']);
  if (chance(0.4)) r.citations = int(5000);
  if (chance(0.3)) r.venue = 'Venue';
  return r;
};

const makePick = () => {
  const base = pick(BASE_TITLES);
  const input = {
    query: chance(0.85) ? base : titleVariant(base),
    records: Array.from({ length: int(7) }, () =>
      makeRecord(chance(0.8) ? base : pick(BASE_TITLES)),
    ),
  };
  const roll = int(6);
  if (roll === 1) input.hint = { author: pick(SURNAMES) };
  if (roll === 2) input.hint = { year: 1975 + int(50) };
  if (roll === 3) input.hint = { author: `x ${pick(SURNAMES)} `, year: 1975 + int(50) };
  if (roll === 4) input.hint = { author: '' };
  return { op: 'pick', input };
};

const HEADERS = [
  '0',
  '1',
  '1.5',
  '  7 ',
  '1e2',
  '-3',
  '0x10',
  '',
  ' ',
  'soon',
  'later today',
  'Infinity',
  '99999',
  '29',
  '30',
  '31',
  '0.001',
];
const NOW = 1_800_000_000_000;
const pad = (n) => String(n).padStart(2, '0');
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const dateHeader = () => {
  const when = new Date(NOW + (int(120) - 40) * 1000 + (chance(0.2) ? int(3) * 86_400_000 : 0));
  const roll = int(5);
  if (roll === 0) return when.toUTCString();
  if (roll === 1) return when.toISOString();
  if (roll === 2) return `${when.toISOString().slice(0, 19)}`;
  if (roll === 3) {
    const yy = pad(when.getUTCFullYear() % 100);
    const time = `${pad(when.getUTCHours())}:${pad(when.getUTCMinutes())}:${pad(when.getUTCSeconds())}`;
    return `${DAYS[when.getUTCDay()]}, ${pad(when.getUTCDate())}-${MONTHS[when.getUTCMonth()]}-${yy} ${time} GMT`;
  }
  const time = `${pad(when.getUTCHours())}:${pad(when.getUTCMinutes())}:${pad(when.getUTCSeconds())}`;
  return `${DAYS[when.getUTCDay()].slice(0, 3)} ${MONTHS[when.getUTCMonth()]} ${String(when.getUTCDate()).padStart(2)} ${time} ${when.getUTCFullYear()}`;
};

const makeRetryAfter = () => ({
  op: 'retry-after',
  input: {
    header: chance(0.1) ? null : chance(0.5) ? pick(HEADERS) : dateHeader(),
    fallback: pick([0, 1, 1000, 250.5]),
    now: NOW,
  },
});

const QUERIES = [
  'arXiv:1706.03762',
  '2302.13971v2',
  'hep-th/9901001',
  'https://arxiv.org/abs/1706.03762v5',
  '10.1145/359545.359563',
  'https://doi.org/10.1038/171737a0',
  'doi:10.1000/x.',
  '2020.acl-main.1',
  'https://aclanthology.org/D19-1001/',
  'W12-3903',
  'PMID:19872477',
  'PMC5598109',
  'https://pubmed.ncbi.nlm.nih.gov/22745249/',
  'Attention Is All You Need',
  '  padded title  ',
  '',
  '10.48550/arXiv.1706.03762',
];
const makeQueryKind = () => ({
  op: 'query-kind',
  input: { query: pick(QUERIES) + (chance(0.2) ? pick(['x', ' ', '.', '/']) : '') },
});

const IRI_PARTS = ['conf', 'journals', 'corr', 'books', 'nips', 'NIPS', 'iclr', 'ICLR', 'jmlr'];
const makeIri = () =>
  `https://dblp.org/rec/${pick(IRI_PARTS)}/${pick(IRI_PARTS)}/${pick(['Knuth', 'knuth', 'Vaswani'])}${pick(['', '14', '21', '2021', '_a', '-b'])}`;
const makeLocaleCompare = () => ({
  op: 'locale-compare',
  input: { a: makeIri(), b: chance(0.3) ? makeIri().toLowerCase() : makeIri() },
});

// ---- HTTP scenarios ----

const HOSTS = [
  'api.crossref.org',
  'export.arxiv.org',
  'doi.org',
  'api.openalex.org',
  'sparql.dblp.org',
  'www.ebi.ac.uk',
  'api.semanticscholar.org',
];
const ANSWERS = [
  { status: 200, body: '{"a":1}', contentType: 'application/json' },
  { status: 200, body: '{"results":[]}', contentType: 'application/json' },
  { status: 200, body: '[]', contentType: 'application/json' },
  { status: 200, body: '<html>wall</html>', contentType: 'text/html' },
  { status: 202, body: 'wait', contentType: 'text/html' },
  { status: 404, body: '', contentType: '' },
  { status: 410, body: 'gone', contentType: 'text/plain' },
  { status: 204, body: '', contentType: '' },
  { status: 406, body: '', contentType: '' },
  { status: 429, body: 'slow down', contentType: 'text/plain' },
  { status: 429, body: 'Daily quota used up', contentType: 'text/plain' },
  { status: 429, body: 'slow', contentType: '', retryAfter: '0' },
  { status: 500, body: 'oops', contentType: 'text/plain' },
  { status: 503, body: '', contentType: '', retryAfter: '0.002' },
  { status: 503, body: '', contentType: '', retryAfter: 'abc' },
  { status: 502, body: '', contentType: '', retryAfter: 'Wed, 21 Oct 2015 07:28:00 GMT' },
  { timeout: true },
  { error: 'ECONNRESET' },
];
const makeHttp = () => {
  const hosts = Array.from({ length: 1 + int(2) }, () => pick(HOSTS));
  const script = {};
  for (const h of hosts) {
    script[h] = Array.from({ length: 1 + int(4) }, () => ({ ...pick(ANSWERS) }));
  }
  const opts = { timeoutMs: 15, retryDelayMs: pick([0, 1, 2]) };
  if (chance(0.3)) opts.mailto = 'a@b.example';
  if (chance(0.3)) opts.semanticScholarKey = true;
  for (const key of ['arxivIntervalMs', 'crossrefIntervalMs', 'dblpSparqlIntervalMs']) {
    opts[key] = pick([0, 0, 4]);
  }
  const used = Object.keys(script);
  const steps = Array.from({ length: 2 + int(6) }, () => {
    const step = { url: `https://${pick(used)}/x?q=${int(3)}` };
    if (chance(0.4)) step.json = true;
    if (chance(0.2)) step.bestEffort = true;
    if (chance(0.15)) step.timeoutMs = 25;
    if (chance(0.2)) step.headers = { 'x-api-key': 'k' };
    if (chance(0.3)) step.accept = 'application/atom+xml';
    return step;
  });
  return { op: 'http', input: { opts, script, steps } };
};

const makeCase = () => {
  const roll = int(10);
  if (roll < 2) return makeRetryAfter();
  if (roll < 4) return makeQueryKind();
  if (roll < 7) return makePick();
  if (roll < 8) return makeLocaleCompare();
  return makeHttp();
};

// ---- the TypeScript side ----

const json = (value) => JSON.parse(JSON.stringify(value ?? null));

const withClock = (now, run) => {
  const real = Date.now;
  Date.now = () => now;
  try {
    return run();
  } finally {
    Date.now = real;
  }
};

const sourceOptions = (opts) => {
  const { cache: _cache, ...rest } = opts;
  return rest;
};

const tsVerify = async (input) => {
  let entries = parseBib(readFixture(input.file));
  if (input.limit) entries = entries.slice(0, input.limit);
  const store = input.opts.cache ? new Map() : undefined;
  const cache = store && {
    get: (key) => store.get(key),
    set: (key, value) => {
      store.set(key, structuredClone(value));
    },
  };
  const runs = [];
  for (let i = 0; i < (input.runs ?? 1); i++) {
    const f = recordedFetch();
    const results = await verifyEntries(entries, {
      fetch: f.fetch,
      ...replayOptions,
      concurrency: 1,
      ...sourceOptions(input.opts),
      ...(cache ? { cache } : {}),
    });
    runs.push({ results: json(results), calls: f.calls, misses: f.misses });
  }
  return { runs, ...(store ? { cacheKeys: [...store.keys()].sort() } : {}) };
};

const entryJson = (entry) => ({
  key: entry.key,
  type: entry.type,
  fields: entry.fields,
  fieldOrder: Object.keys(entry.fields),
});

const tsLookup = async (input) => {
  const f = recordedFetch();
  let onSearch = null;
  let outcome;
  try {
    const r = await lookup(input.query, {
      fetch: f.fetch,
      ...replayOptions,
      ...input.opts,
      onSearch: (o) => {
        onSearch = json(o);
      },
    });
    outcome = r
      ? {
          kind: 'found',
          entry: entryJson(r.entry),
          source: r.source,
          confidence: r.confidence,
        }
      : { kind: 'none' };
  } catch (err) {
    if (err instanceof AmbiguousLookupError) {
      outcome = { kind: 'ambiguous', message: err.message, candidates: json(err.candidates) };
    } else if (err instanceof SourceUnavailableError) {
      outcome = { kind: 'unavailable', message: err.message };
    } else {
      outcome = { kind: 'error', message: err.message };
    }
  }
  return { outcome, onSearch, calls: f.calls, misses: f.misses };
};

const tsHttp = async (input) => {
  const used = {};
  const calls = [];
  const unavailable = [];
  const fetch = async (url, init) => {
    calls.push(String(url));
    const host = new URL(url).host;
    const queue = input.script[host];
    const i = used[host] ?? 0;
    used[host] = i + 1;
    const step = queue[Math.min(i, queue.length - 1)];
    if (step.timeout) {
      return new Promise((_resolve, reject) => {
        init.signal.addEventListener('abort', () => reject(init.signal.reason), { once: true });
      });
    }
    if (step.error) throw new TypeError(step.error);
    const headers = { 'content-type': step.contentType ?? '' };
    if (step.retryAfter !== undefined) headers['retry-after'] = step.retryAfter;
    return new Response(step.status === 204 ? null : (step.body ?? ''), {
      status: step.status ?? 200,
      headers,
    });
  };
  const o = input.opts;
  const client = new HttpClient({
    fetch,
    ...o,
    ...(o.semanticScholarKey ? { semanticScholarKey: 'k' } : {}),
    onUnavailable: (host, reason) => unavailable.push([host, reason]),
  });
  const steps = [];
  for (const step of input.steps) {
    const accept = step.accept ?? 'application/json';
    try {
      if (step.json) {
        const r = await getJson(client, step.url, accept, step.headers);
        steps.push({ ok: { status: r.status, data: r.data } });
      } else {
        const r = await client.get(step.url, accept, step.headers, {
          ...(step.timeoutMs ? { timeoutMs: step.timeoutMs } : {}),
          ...(step.bestEffort ? { bestEffort: true } : {}),
        });
        steps.push({ ok: { status: r.status, body: r.body, contentType: r.contentType } });
      }
    } catch (err) {
      if (!(err instanceof SourceUnavailableError)) throw err;
      steps.push({ err: { host: err.host, message: err.message } });
    }
  }
  const down = {};
  for (const h of Object.keys(input.script).sort()) {
    const reason = client.downReason(h);
    if (reason !== undefined) down[h] = reason;
  }
  return { steps: json(steps), calls, unavailable, down };
};

const typescript = async (c) => {
  const i = c.input;
  switch (c.op) {
    case 'verify':
      return tsVerify(i);
    case 'lookup':
      return tsLookup(i);
    case 'http':
      return tsHttp(i);
    case 'retry-after':
      return withClock(i.now, () => retryAfterMs(i.header, i.fallback));
    case 'query-kind':
      return json(queryKind(i.query));
    case 'pick':
      return json(pickTitleMatch(i.query, i.records, i.hint));
    case 'locale-compare':
      return Math.sign(i.a.localeCompare(i.b));
    default:
      throw new Error(c.op);
  }
};

// ---- compare ----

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
const text = (value) => JSON.stringify(canon(value ?? null));

if (process.env.VERIFY_FUZZ_DUMP) {
}
const cases = [...fixedCases(), ...Array.from({ length: rounds }, makeCase)];
const expected = [];
for (const [i, c] of cases.entries()) {
  if (process.env.VERIFY_FUZZ_TRACE)
    console.error(`case ${i} ${c.op} ${c.op === 'http' ? JSON.stringify(c.input) : ''}`);
  expected.push(await typescript(c));
}

if (capture) {
  const file = join(ROOT, 'tests/golden/refs/verify.json');
  mkdirSync(dirname(file), { recursive: true });
  const random = cases.length - rounds;
  const chosen = cases
    .map((input, i) => ({ input, output: expected[i] ?? null }))
    .filter((_, i) => i < random || i < random + 400);
  writeFileSync(file, `${JSON.stringify(chosen)}\n`);
  console.log(`verify-fuzz: wrote ${chosen.length} cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 30 });
if (run.status !== 0) {
  console.error(`verify-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = text(expected[i]);
  const b = text(got[i]);
  if (a !== b) {
    console.error(
      `verify-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 2500)}\nrust: ${b.slice(0, 2500)}`,
    );
    process.exit(1);
  }
}
console.log(`verify-fuzz: ${cases.length} cases agree`);
