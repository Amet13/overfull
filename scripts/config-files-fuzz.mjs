#!/usr/bin/env node
// Differential fuzz of the Rust name validators, .latexmkrc reader, main-file detection and
// bibliography discovery (crates/overfull-cli/src/{paths,project_files}.rs) against the
// TypeScript of packages/cli/src/{safety,config,project}.ts, on random names and project folders.
//
//   cargo build --release -p overfull-cli --example files && pnpm --filter @overfull/core build
//   node scripts/config-files-fuzz.mjs [--rounds N] [--seed S]

import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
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
const safety = await import('../packages/cli/src/safety.ts');
const config = await import('../packages/cli/src/config.ts');
const project = await import('../packages/cli/src/project.ts');

const flag = (n, d) => {
  const i = process.argv.indexOf(n);
  return i > 0 ? Number(process.argv[i + 1]) : d;
};
const rounds = flag('--rounds', 3000);
let seed = flag('--seed', 1);
const rnd = (n) => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return (seed >>> 8) % n;
};
const pick = (a) => a[rnd(a.length)];
const many = (a, max) => Array.from({ length: rnd(max + 1) }, () => pick(a)).join('');

const nameAtoms = [
  'a',
  'b',
  'main',
  '.tex',
  '.',
  '..',
  '/',
  '/',
  '-',
  '_',
  '\\',
  'é',
  ' ',
  '1',
  'x/y',
  '../',
  './',
  '--',
  '\n',
  '$',
  'ß',
];
const imageAtoms = [
  'ghcr.io',
  '/',
  'amet13',
  'overfull',
  ':',
  '4-slim',
  '5000',
  `@sha256:${'a'.repeat(64)}`,
  '@sha256:abc',
  '-',
  '--rm',
  '.',
  '_',
  '__',
  'A',
  'a',
  'x',
  '',
  ' ',
  'é',
];
const cases = [];
const expected = [];
const tmp = mkdtempSync(join(tmpdir(), 'cfg-fuzz-'));
const caught = (f) => {
  try {
    return { ok: f() };
  } catch (e) {
    return { error: e.message };
  }
};

const rcAtoms = [
  '$out_dir',
  '$aux_dir',
  '$jobname',
  ' = ',
  '=',
  "'build'",
  '"out/x"',
  "'../x'",
  "'/abs'",
  "'-x'",
  "'a b'",
  "'x$y'",
  ' # c',
  '#',
  '\\#',
  '$#',
  '\n',
  '\r',
  '\u2028',
  '\t',
  '\u00a0',
  '\ufeff',
  ';',
  'x',
  "'.'",
  "'a.b-c_d'",
  '$out_dir=',
  "'é'",
];
const texAtoms = [
  '\\documentclass{article}',
  '\\documentclass',
  '\\documentclassx',
  '\\documentclass_',
  '%',
  '% ',
  '\\%',
  '\\\\%',
  '\n',
  '\r',
  '\u2028',
  'x',
  '\\bibliography{refs}',
  '\\bibliography{a, b.bib,,c}',
  '\\addbibresource{r.bib}',
  '\\addbibresource[x]{ s.bib }',
  '\\bibliography{ }',
  '{',
  '}',
  'é',
  '\\bibliography{../up/x}',
  '\\bibliography{/abs}',
  '\\bibliography{./a/../b}',
];
const bases = ['main', 'paper', 'a', 'b', 'Paper', 'x-diff1234ab', 'overfull-diff', 'y-diff12'];
const dirsPool = ['.', 'out', 'build'];

for (let i = 0; i < rounds; i++) {
  const kind = rnd(5);
  if (kind === 0) {
    const value = many(nameAtoms, 6);
    const what = pick(['main file', 'jobname', 'output directory']);
    for (const k of ['jobname', 'rel']) {
      cases.push({ op: 'name', kind: k, value, what });
      expected.push(
        caught(() =>
          k === 'jobname' ? safety.safeJobname(value) : safety.safeRelPath(value, what),
        ),
      );
    }
  } else if (kind === 1) {
    const value = many(imageAtoms, 7);
    cases.push({ op: 'name', kind: 'image', value, what: 'build.image' });
    expected.push(caught(() => safety.safeImage(value, 'build.image')));
  } else if (kind === 2) {
    const dir = join(tmp, `c${i}`);
    mkdirSync(dir);
    if (rnd(5) > 0) writeFileSync(join(dir, pick(['.latexmkrc', 'latexmkrc'])), many(rcAtoms, 14));
    cases.push({ op: 'rc', root: dir });
    expected.push(config.latexmkrcDirs(dir));
  } else if (kind === 3) {
    const dir = join(tmp, `c${i}`);
    mkdirSync(dir);
    const n = rnd(6);
    for (let j = 0; j < n; j++) {
      const stem = pick(bases);
      const how = rnd(6);
      const ext = how === 0 ? '.log' : how === 1 ? '.pdf' : how === 2 ? '.TEX' : '.tex';
      const sub = rnd(4) === 0 ? 'out' : '.';
      mkdirSync(join(dir, sub), { recursive: true });
      writeFileSync(join(dir, sub, stem + ext), many(texAtoms, 8));
    }
    const dirs = [pick(dirsPool), pick(dirsPool)];
    cases.push({ op: 'main', root: dir, dirs });
    expected.push(project.detectMain(dir, dirs));
  } else {
    const dir = join(tmp, `c${i}`);
    mkdirSync(dir);
    const main = pick(['main.tex', 'paper.tex', 'sub/main.tex', 'a/b/c.tex', 'x.tex']);
    mkdirSync(dirname(join(dir, main)), { recursive: true });
    writeFileSync(join(dir, main), many(texAtoms, 10));
    for (let j = 0; j < rnd(4); j++)
      writeFileSync(join(dir, pick(['r.bib', 'a.bib', 'Z.bib', 'é.bib', 'x.BIB', 'n.txt'])), '');
    cases.push({ op: 'bib', root: dir, main });
    expected.push(config.loadConfig(dir, undefined, {}, { main }).bib);
  }
}

const bin = process.env.OVERFULL_FILES || join(ROOT, 'target/release/examples/files');
const r = spawnSync(bin, [], {
  input: `${cases.map((c) => JSON.stringify(c)).join('\n')}\n`,
  encoding: 'utf8',
  maxBuffer: 1 << 28,
});
if (r.error || r.status !== 0) {
  console.error(`config-files-fuzz: cannot run ${bin}: ${r.error?.message ?? r.stderr}`);
  process.exit(2);
}
const got = r.stdout
  .trim()
  .split('\n')
  .map((l) => JSON.parse(l));
const norm = (v) => JSON.stringify(v, (_, x) => (x === undefined ? null : x));
let bad = 0;
for (let i = 0; i < cases.length; i++) {
  const e = expected[i];
  const want =
    cases[i].op === 'rc'
      ? { outDir: e.outDir ?? null, auxDir: e.auxDir ?? null, jobname: e.jobname ?? null }
      : cases[i].op === 'main'
        ? { main: e.main ?? null, how: e.how ?? null, candidates: e.candidates }
        : e;
  if (norm(want) !== norm(got[i])) {
    if (bad++ < 5)
      console.error(
        `config-files-fuzz: ${JSON.stringify(cases[i])}\n  node: ${norm(want)}\n  rust: ${norm(got[i])}`,
      );
  }
}
if (process.env.FUZZ_STATS)
  console.error(
    JSON.stringify({
      rc: expected.filter((e, i) => cases[i].op === 'rc' && (e.outDir || e.auxDir || e.jobname))
        .length,
      main: expected.filter((e, i) => cases[i].op === 'main' && e.main).length,
      multi: expected.filter((e, i) => cases[i].op === 'main' && e.candidates.length > 1).length,
      bib: expected.filter((e, i) => cases[i].op === 'bib' && e.length > 1).length,
      okNames: expected.filter((e, i) => cases[i].op === 'name' && e.ok !== undefined).length,
    }),
  );
rmSync(tmp, { recursive: true, force: true });
if (bad) {
  console.error(`config-files-fuzz: ${bad} of ${cases.length} differ`);
  process.exit(1);
}
console.log(`config-files-fuzz: ${cases.length} cases agree`);
