#!/usr/bin/env node
// Runs the reference-check benchmark: `overfull check --json` over bench/refs/dataset,
// against the live indexes, scored by score.mjs, written to bench/refs/results.json.
//
//   node bench/refs/run.mjs [--bin target/release/overfull] [--out file] [--limit N]
//
// --limit checks only the first N entries of each file; such a run is partial and is
// never published (headline.mjs and the site ignore it).
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { score } from './score.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const STATUSES = new Set(['verified', 'mismatch', 'not-found', 'unverifiable', 'error']);
const IDENTIFIERS = ['doi', 'eprint', 'pmid', 'isbn'];
const WRONG_WORK = new Set(['reference-doi-wrong-work', 'reference-arxiv-wrong-work']);

/** Splits a .bib file into its comment header and entries: [{ key, raw }]. */
export function splitBib(text) {
  const parts = text.split(/\n(?=@\w+\s*\{)/);
  return parts
    .map((raw) => ({ raw: raw.trim(), key: /^@\w+\s*\{\s*([^,\s]+)/.exec(raw.trim())?.[1] }))
    .filter((e) => e.key);
}

/** 'identifier' when the entry can be looked up by DOI, arXiv id or similar; else 'title'. */
export function lookupPath(raw) {
  return IDENTIFIERS.some((f) => new RegExp(`^\\s*${f}\\s*=\\s*[{"]`, 'mi').test(raw))
    ? 'identifier'
    : 'title';
}

/** The label the dataset gives an entry: `x-bench = {real}` and so on. */
export function benchClass(raw) {
  return /^\s*x-bench\s*=\s*[{"]([^}"]+)/m.exec(raw)?.[1].trim();
}

/** Turns the `check --json` report of a .bib file into one { status, wrongWork, ambiguous } per key. */
export function answers(report) {
  const refs = report.checks?.find((c) => c.check === 'references');
  const out = new Map();
  for (const p of refs?.problems ?? []) {
    const key = p.data?.key;
    if (!key) continue;
    const cur = out.get(key) ?? { status: 'verified', wrongWork: false, ambiguous: false };
    if (STATUSES.has(p.data.status)) cur.status = p.data.status;
    if (WRONG_WORK.has(p.rule)) cur.wrongWork = true;
    if (p.rule === 'reference-ambiguous') cur.ambiguous = true;
    out.set(key, cur);
  }
  return out;
}

function runCheck(bin, dir, file) {
  const t0 = Date.now();
  const r = spawnSync(bin, ['check', file, '--json', '--refresh', '--fail-on', 'never'], {
    cwd: dir,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  });
  const seconds = (Date.now() - t0) / 1000;
  let report;
  try {
    report = JSON.parse(r.stdout);
  } catch {
    throw new Error(`overfull check ${file} gave no JSON: ${r.stderr || r.stdout}`);
  }
  if (report.error) throw new Error(`overfull check ${file}: ${report.error.message}`);
  return { report, seconds };
}

export function run({ bin, limit }) {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-bench-'));
  try {
    writeFileSync(join(dir, 'overfull.yml'), '');
    const items = [];
    const datasets = {};
    let seconds = 0;
    for (const name of ['real', 'fabricated']) {
      const src = join(here, 'dataset', `${name}.bib`);
      const entries = splitBib(readFileSync(src, 'utf8')).slice(0, limit ?? Infinity);
      const file = `${name}.bib`;
      writeFileSync(join(dir, file), `${entries.map((e) => e.raw).join('\n\n')}\n`);
      const { report, seconds: s } = runCheck(bin, dir, file);
      seconds += s;
      const got = answers(report);
      for (const e of entries) {
        const a = got.get(e.key) ?? { status: 'verified', wrongWork: false, ambiguous: false };
        items.push({
          key: e.key,
          class: benchClass(e.raw),
          path: lookupPath(e.raw),
          status: a.status,
          ...(a.wrongWork ? { wrongWork: true } : {}),
          ...(a.ambiguous ? { ambiguous: true } : {}),
        });
      }
      datasets[name] = { file: `bench/refs/dataset/${name}.bib`, entries: entries.length };
    }
    const scored = score(items);
    scored.metrics.secondsPerEntry = {
      n: 0,
      median: null,
      p95: null,
      total: seconds,
    };
    const real = items.filter((i) => i.class === 'real');
    const lookupFailed = real.filter((i) => i.status === 'error').length;
    const version = spawnSync(bin, ['--version'], { encoding: 'utf8' }).stdout.trim();
    return {
      schema: 2,
      date: new Date().toISOString(),
      overfullVersion: version.split(/\s+/).pop(),
      mode: 'live',
      // Not published when entries were skipped or the indexes mostly failed to answer.
      partial: limit !== undefined || lookupFailed > real.length / 10,
      datasets,
      sources: [],
      counts: scored.counts,
      metrics: scored.metrics,
      entries: items,
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const arg = (name) => {
    const i = process.argv.indexOf(name);
    return i < 0 ? undefined : process.argv[i + 1];
  };
  const bin = resolve(arg('--bin') ?? join(root, 'target', 'release', 'overfull'));
  const limit = arg('--limit') === undefined ? undefined : Number(arg('--limit'));
  const out = resolve(arg('--out') ?? join(here, 'results.json'));
  const results = run({ bin, limit });
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, `${JSON.stringify(results, null, 2)}\n`);
  console.log(`Wrote ${out}${results.partial ? ' (partial: do not publish)' : ''}`);
}
