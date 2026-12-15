#!/usr/bin/env node
// Corpus runner for the build-log rules.
//
//   node scripts/corpus.mjs --capture [id...]   compile cases in Docker, write corpus/<id>/main.log
//   node scripts/corpus.mjs --verify  [id...]   recompile into a temp dir and check that the
//                                               expected rules fire (and fixed.tex is clean)
//   node scripts/corpus.mjs --check   [id...]   check the committed main.log files only (no Docker)
//
//   node scripts/corpus.mjs --print-image       print the TeX Live image the cases compile in
//
// The TeX Live image is the one docker/Dockerfile pins for its texbase-full stage (read from
// the Dockerfile, so the corpus and the images cannot drift apart); OVERFULL_TEX_IMAGE
// overrides it. The logs are read by the `overfull` binary (OVERFULL_BIN, default target/release/overfull).

import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { cp, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));

/** The image of the Dockerfile's `texbase-full` stage (`FROM texlive/texlive:…@sha256:… AS texbase-full`). */
function dockerfileTexImage() {
  const dockerfile = readFileSync(join(ROOT, 'docker/Dockerfile'), 'utf8');
  const m = /^FROM\s+(texlive\/texlive:\S+@sha256:[0-9a-f]{64})\s+AS\s+texbase-full\s*$/m.exec(
    dockerfile,
  );
  if (!m)
    throw new Error(
      'docker/Dockerfile has no pinned `FROM texlive/texlive:…@sha256:… AS texbase-full`',
    );
  return m[1];
}

const IMAGE = process.env.OVERFULL_TEX_IMAGE || dockerfileTexImage();
const CORPUS = join(ROOT, 'corpus');
const CONCURRENCY = Number(process.env.OVERFULL_CORPUS_JOBS || 4);
const ENGINES = new Set(['lualatex', 'pdflatex', 'xelatex']);
/** Files that describe a case rather than belong to the document. */
const CASE_ONLY_FILES = new Set(['case.json', 'main.log', 'fixed.tex']);

/** The overfull executable that reads the logs (OVERFULL_BIN, else the release build). */
const OVERFULL = process.env.OVERFULL_BIN ?? join(ROOT, 'target/release/overfull');

async function loadCases(ids) {
  const names = (await readdir(CORPUS, { withFileTypes: true }))
    .filter((d) => d.isDirectory())
    .map((d) => d.name)
    .sort();
  const unknown = ids.filter((id) => !names.includes(id));
  if (unknown.length > 0) throw new Error(`unknown corpus case(s): ${unknown.join(', ')}`);
  const selected = ids.length > 0 ? ids : names;
  return Promise.all(selected.map(loadCase));
}

async function loadCase(id) {
  const dir = join(CORPUS, id);
  const spec = JSON.parse(await readFile(join(dir, 'case.json'), 'utf8'));
  if (!ENGINES.has(spec.engine)) throw new Error(`${id}: unknown engine ${spec.engine}`);
  const files = await readdir(dir);
  return { id, dir, spec, hasFixed: files.includes('fixed.tex') };
}

function commandFor(spec) {
  const flags = ['-interaction=nonstopmode', ...(spec.flags ?? [])];
  if (spec.run === 'once') return [spec.engine, ...flags, 'main.tex'];
  return ['latexmk', `-${spec.engine}`, ...flags, 'main.tex'];
}

function run(cmd, args, opts = {}) {
  return new Promise((done) => {
    const child = spawn(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'], ...opts });
    let output = '';
    child.stdout.on('data', (chunk) => {
      output += chunk;
    });
    child.stderr.on('data', (chunk) => {
      output += chunk;
    });
    child.on('error', (error) => done({ code: -1, output: String(error) }));
    child.on('close', (code) => done({ code, output }));
  });
}

/** Compiles a case (or its fixed.tex) in a scratch copy and returns the log text. */
async function compile(testCase, { fixed = false } = {}) {
  const work = await mkdtemp(join(tmpdir(), `overfull-corpus-${testCase.id}-`));
  try {
    await cp(testCase.dir, work, {
      recursive: true,
      filter: (src) => !CASE_ONLY_FILES.has(src.slice(testCase.dir.length + 1)),
    });
    if (fixed) await cp(join(testCase.dir, 'fixed.tex'), join(work, 'main.tex'));
    const user =
      typeof process.getuid === 'function'
        ? [`--user`, `${process.getuid()}:${process.getgid()}`]
        : [];
    let result;
    if (process.env.OVERFULL_TEX_LOCAL) {
      // Already inside a TeX Live image (CI runs the corpus in the Overfull image).
      const [cmd, ...args] = commandFor(testCase.spec);
      result = await run(cmd, args, { cwd: work });
    } else {
      const docker = ['run', '--rm', '--network', 'none', ...user, '-e', 'HOME=/tmp'];
      docker.push('-v', `${work}:/w`, '-w', '/w', IMAGE, ...commandFor(testCase.spec));
      result = await run('docker', docker);
    }
    let log;
    try {
      log = await readFile(join(work, 'main.log'), 'utf8');
    } catch {
      throw new Error(`${testCase.id}: no main.log produced\n${result.output.slice(-2000)}`);
    }
    return log;
  } finally {
    await rm(work, { recursive: true, force: true });
  }
}

/** The rules `overfull check` finds in a build log, by check. */
function rulesIn(log) {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-corpus-log-'));
  try {
    writeFileSync(join(dir, 'main.log'), log);
    writeFileSync(
      join(dir, 'main.tex'),
      '\\documentclass{article}\\begin{document}\\end{document}\n',
    );
    const json = execFileSync(
      OVERFULL,
      ['check', '--json', '--offline', '--checks', 'build,output', '--fail-on', 'never'],
      { cwd: dir, encoding: 'utf8', env: { ...process.env, CI: '', GITHUB_ACTIONS: '' } },
    );
    const checks = JSON.parse(json).checks;
    const rules = (id) =>
      new Set(checks.find((c) => c.check === id)?.problems.map((p) => p.rule) ?? []);
    return { build: rules('build'), output: rules('output') };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Compares fired rules with the case's expectations. Returns a list of failure reasons. */
function judge(spec, fired) {
  const all = new Set([...fired.build, ...fired.output]);
  const reasons = [];
  for (const rule of spec.expect) if (!all.has(rule)) reasons.push(`missing ${rule}`);
  for (const rule of all) if (!spec.expect.includes(rule)) reasons.push(`unexpected ${rule}`);
  const primary = spec.expect[0];
  if (primary && !fired[spec.check].has(primary)) reasons.push(`${primary} not in ${spec.check}`);
  return reasons;
}

async function pool(items, worker) {
  const results = new Array(items.length);
  let next = 0;
  const lanes = Array.from({ length: Math.min(CONCURRENCY, items.length) }, async () => {
    while (next < items.length) {
      const index = next++;
      results[index] = await worker(items[index]);
    }
  });
  await Promise.all(lanes);
  return results;
}

function printTable(rows) {
  const header = ['case', 'engine', 'expected', 'fired', 'fixed', 'result'];
  const widths = header.map((h, i) => Math.max(h.length, ...rows.map((r) => r[i].length)));
  const line = (cells) => cells.map((c, i) => c.padEnd(widths[i])).join('  ');
  console.log(line(header));
  console.log(line(widths.map((w) => '-'.repeat(w))));
  for (const row of rows) console.log(line(row));
}

const list = (set) => [...set].join(',') || '-';

async function capture(cases) {
  const rows = await pool(cases, async (c) => {
    const log = await compile(c);
    await writeFile(join(c.dir, 'main.log'), log);
    const fired = rulesIn(log);
    const reasons = judge(c.spec, fired);
    const all = new Set([...fired.build, ...fired.output]);
    return [
      c.id,
      c.spec.engine,
      c.spec.expect.join(',') || '-',
      list(all),
      '',
      reasons.length ? 'MISMATCH' : 'ok',
    ];
  });
  printTable(rows);
  return rows.every((r) => r[5] === 'ok');
}

async function verify(cases, { recompile }) {
  const rows = await pool(cases, async (c) => {
    const log = recompile ? await compile(c) : await readFile(join(c.dir, 'main.log'), 'utf8');
    const fired = rulesIn(log);
    const reasons = judge(c.spec, fired);
    let fixedCell = '';
    if (recompile && c.hasFixed) {
      const fixedFired = rulesIn(await compile(c, { fixed: true }));
      const leaked = c.spec.expect.filter(
        (r) => fixedFired.build.has(r) || fixedFired.output.has(r),
      );
      fixedCell = leaked.length ? `FAIL(${leaked.join(',')})` : 'clean';
      if (leaked.length) reasons.push(`fixed.tex still fires ${leaked.join(',')}`);
    }
    const all = new Set([...fired.build, ...fired.output]);
    const result = reasons.length ? `FAIL: ${reasons.join('; ')}` : 'ok';
    return [c.id, c.spec.engine, c.spec.expect.join(',') || '-', list(all), fixedCell, result];
  });
  printTable(rows);
  const failed = rows.filter((r) => r[5] !== 'ok').length;
  console.log(`\n${rows.length - failed} passed, ${failed} failed (${rows.length} cases)`);
  return failed === 0;
}

async function main() {
  const [mode, ...ids] = process.argv.slice(2);
  if (mode === '--print-image') {
    console.log(IMAGE);
    return true;
  }
  const cases = await loadCases(ids);
  if (mode === '--capture') return capture(cases);
  if (mode === '--verify') return verify(cases, { recompile: true });
  if (mode === '--check') return verify(cases, { recompile: false });
  console.error(
    'usage: node scripts/corpus.mjs --capture|--verify|--check [case-id...] | --print-image',
  );
  return false;
}

main().then(
  (ok) => {
    process.exitCode = ok ? 0 : 1;
  },
  (error) => {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 2;
  },
);
