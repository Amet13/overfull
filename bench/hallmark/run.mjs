#!/usr/bin/env node
// Runs Overfull's reference verification over a split of HALLMARK, the public benchmark
// of citation hallucination detection (github.com/rpatrik96/hallmark, MIT licence), and
// writes results.json.
//
//   node bench/hallmark/run.mjs                      # dev_public, live network (monthly workflow)
//   node bench/hallmark/run.mjs --limit 20           # first 20 valid and 20 hallucinated (partial)
//   node bench/hallmark/docs.mjs                     # then put the table on the accuracy page
//   node bench/hallmark/predictions.mjs > p.jsonl    # the answers in HALLMARK's own format
//
// Options: --split (dev_public | test_public), --data file (a local copy of the split,
//   checked against the pinned hash), --out (default bench/hallmark/results.json),
//   --limit N, --seed N, --summary file (append Markdown, e.g. $GITHUB_STEP_SUMMARY),
//   --timeout-ms.
// OVERFULL_MAILTO, OPENALEX_API_KEY and SEMANTIC_SCHOLAR_API_KEY are passed on like the CLI does.
//
// The split is downloaded from a pinned commit into memory (never to disk) and checked
// against its SHA-256, so every run scores the same entries.
import { createHash } from 'node:crypto';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { repoRoot, verifyEntries } from '../refs/lib/core.mjs';
import { rng } from '../refs/lib/rng.mjs';
import { darkSources } from '../refs/score.mjs';
import { confidenceOf, labelOf, outages, reasonOf, score, toMarkdown } from './score.mjs';

const here = dirname(fileURLToPath(import.meta.url));

/** HALLMARK v1.2 at a fixed commit; the hashes are of the JSONL files. */
const DATASET = {
  version: 'v1.2',
  commit: '848b453eb37c5cabeaa5ed73c2865e0f95af52c6',
  sha256: {
    dev_public: '7e7576ea26337a4075df9d4a3acad7c9a252583e659e235c355233a221286f7f',
    test_public: '40bbd388e362e68e2b72d092adaa5ac3cbe20c7d838abbde29dc0c4288ea79c8',
  },
};

const { values } = parseArgs({
  options: {
    split: { type: 'string', default: 'dev_public' },
    data: { type: 'string' },
    out: { type: 'string', default: join(here, 'results.json') },
    limit: { type: 'string' },
    seed: { type: 'string', default: '1' },
    summary: { type: 'string' },
    'timeout-ms': { type: 'string', default: '15000' },
  },
});

function fail(message, code = 2) {
  console.error(`bench/hallmark/run.mjs: ${message}`);
  process.exit(code);
}

const split = values.split;
const want = DATASET.sha256[split];
if (!want) fail(`unknown split ${split}; use ${Object.keys(DATASET.sha256).join(' or ')}`);
const sha256 = (text) => createHash('sha256').update(text).digest('hex');

// ---- dataset ----
async function loadSplit() {
  let text;
  if (values.data) {
    try {
      text = readFileSync(values.data, 'utf8');
    } catch (e) {
      fail(`cannot read ${values.data}: ${e.message}`);
    }
  } else {
    const url = `https://raw.githubusercontent.com/rpatrik96/hallmark/${DATASET.commit}/data/${DATASET.version}/${split}.jsonl`;
    console.error(`downloading ${url}`);
    const res = await fetch(url);
    if (!res.ok) fail(`download failed: HTTP ${res.status} for ${url}`, 1);
    text = await res.text();
  }
  const got = sha256(text);
  if (got !== want) fail(`${split}.jsonl has SHA-256 ${got}, expected ${want}`, 1);
  return text
    .split('\n')
    .filter((line) => line.trim())
    .map((line) => JSON.parse(line));
}

/** A HALLMARK row → the entry `overfull check` would read from a .bib file. */
function toEntry(row, i) {
  const fields = {};
  for (const [k, v] of Object.entries(row.fields ?? {})) {
    if (typeof v === 'string' && v.trim()) fields[k.toLowerCase()] = v;
  }
  return { key: row.bibtex_key, type: row.bibtex_type || 'misc', fields, line: i + 1, raw: '' };
}

let rows = await loadSplit();
const keys = new Set();
for (const r of rows) {
  if (r.label !== 'VALID' && r.label !== 'HALLUCINATED')
    fail(`entry ${r.bibtex_key} has label ${r.label}`, 1);
  if (keys.has(r.bibtex_key)) fail(`duplicate key ${r.bibtex_key}`, 1);
  keys.add(r.bibtex_key);
}
const counts = {
  valid: rows.filter((r) => r.label === 'VALID').length,
  hallucinated: rows.filter((r) => r.label === 'HALLUCINATED').length,
};
const limited = values.limit !== undefined;
if (limited) {
  const n = Number(values.limit);
  if (!(n > 0)) fail('--limit needs a positive number');
  const taken = { VALID: 0, HALLUCINATED: 0 };
  rows = rows.filter((r) => ++taken[r.label] <= n);
}
rows = rng(Number(values.seed)).shuffle(rows);

// ---- HTTP, with per-host counters (see outages() for when they make the run partial) ----
// One entry is verified at a time, so the requests between two progress calls are one
// entry's: `entry` is the index of the entry being verified (arXiv's batch lookup before
// the first counts as the first's; retraction checks after the last have index rows.length).
// An entry is counted for a host when a request to it got no answer: it failed (seen here
// and by the client) or was skipped because the client took the host out for the run.
let entry = 0;
const hostStats = new Map();
const failedHosts = new Map(); // entry index → hosts that left it without an answer
const stats = (host) => {
  if (!hostStats.has(host))
    hostStats.set(host, { host, requests: 0, failures: 0, entries: new Set() });
  return hostStats.get(host);
};
function noAnswer(host) {
  if (entry >= rows.length) return;
  stats(host).entries.add(entry);
  if (!failedHosts.has(entry)) failedHosts.set(entry, new Set());
  failedHosts.get(entry).add(host);
}
async function countingFetch(input, init = {}) {
  const url = String(input instanceof Request ? input.url : input);
  const host = new URL(url).host;
  const s = stats(host);
  s.requests++;
  const failed = () => {
    s.failures++;
    noAnswer(host);
  };
  const accept = init.headers?.Accept ?? '*/*';
  let res;
  try {
    res = await fetch(url, init);
  } catch (e) {
    failed();
    throw e;
  }
  const contentType = res.headers.get('content-type') ?? '';
  const botWall = /json/.test(accept) && /text\/html/.test(contentType) && res.status !== 404;
  if (res.status === 429 || res.status >= 500 || botWall) failed();
  return res;
}

// ---- run ----
const started = Date.now();
const seconds = [];
let last = started;
const results = await verifyEntries(rows.map(toEntry), {
  fetch: countingFetch,
  mailto: process.env.OVERFULL_MAILTO || undefined,
  ...(process.env.OPENALEX_API_KEY ? { openalexKey: process.env.OPENALEX_API_KEY } : {}),
  ...(process.env.SEMANTIC_SCHOLAR_API_KEY
    ? { semanticScholarKey: process.env.SEMANTIC_SCHOLAR_API_KEY }
    : {}),
  concurrency: 1,
  timeoutMs: Number(values['timeout-ms']),
  onUnavailable: noAnswer,
  onProgress: (done, total) => {
    entry = done;
    const now = Date.now();
    seconds.push((now - last) / 1000);
    last = now;
    if (done % 25 === 0 || done === total) console.error(`${done}/${total}`);
  },
});
if (results.length !== rows.length)
  fail(`expected ${rows.length} results, got ${results.length}`, 1);

const items = rows.map((row, i) => {
  const r = results[i];
  return {
    key: row.bibtex_key,
    label: row.label,
    type: row.hallucination_type ?? null,
    tier: row.difficulty_tier ?? null,
    predicted: labelOf(r),
    confidence: confidenceOf(r),
    reason: reasonOf(r),
    status: r.status,
    ...(r.reason ? { detail: r.reason } : {}),
    ...(r.source ? { source: r.source } : {}),
    ...(failedHosts.has(i) ? { failedHosts: [...failedHosts.get(i)].sort() } : {}),
    seconds: seconds[i] ?? null,
  };
});

const sources = [...hostStats.values()]
  .map(({ entries, ...s }) => ({ ...s, failedEntries: entries.size }))
  .sort((a, b) => b.requests - a.requests);
const dark = darkSources(sources);
const outage = outages(sources, rows.length);
const pkg = JSON.parse(readFileSync(join(repoRoot, 'packages', 'cli', 'package.json'), 'utf8'));
const out = {
  schema: 1,
  date: new Date().toISOString(),
  overfullVersion: pkg.version,
  partial: limited || outage.length > 0,
  ...(dark.length ? { dark } : {}),
  ...(outage.length ? { outages: outage } : {}),
  dataset: {
    name: 'HALLMARK',
    url: 'https://github.com/rpatrik96/hallmark',
    licence: 'MIT',
    version: DATASET.version,
    commit: DATASET.commit,
    split,
    valid: limited ? items.filter((i) => i.label === 'VALID').length : counts.valid,
    hallucinated: limited
      ? items.filter((i) => i.label === 'HALLUCINATED').length
      : counts.hallucinated,
  },
  seed: Number(values.seed),
  wallSeconds: (Date.now() - started) / 1000,
  sources,
  metrics: score(items),
  entries: items,
};
writeFileSync(values.out, `${JSON.stringify(out, null, 2)}\n`);
const table = toMarkdown(out);
if (values.summary) appendFileSync(values.summary, `## HALLMARK\n\n${table}`);
console.error(`wrote ${values.out}`);
process.stdout.write(table);
