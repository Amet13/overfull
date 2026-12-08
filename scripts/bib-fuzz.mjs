#!/usr/bin/env node
// Differential run of the bibliography code: compares the TypeScript implementation
// (packages/core/src/bib) with the Rust crate `overfull-bib` on every .bib file of the
// repository and on mutated copies of them (docs/design/rust-rewrite.md, phase 2).
//
//   cargo build --release -p overfull-bib --example bib
//   node scripts/bib-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/bib-fuzz.mjs --capture    write tests/golden/bib/*.json for the .bib files
//   node scripts/bib-fuzz.mjs --verify     check that those files are current
//
// The golden files let `cargo test -p overfull-bib` check the Rust crate without Node.
//
// For each text it compares the parse result with its issues, the names of every entry, the
// plain text of every field, the formatted entry, and the cited keys (read as an .aux file).
// Exits 1 on the first divergence and writes the case to a new temporary directory.

import { spawnSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { registerHooks } from 'node:module';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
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
const originalEmit = process.emit;
process.emit = function quiet(event, warning, ...rest) {
  if (event === 'warning' && warning?.name === 'ExperimentalWarning') return false;
  return originalEmit.call(this, event, warning, ...rest);
};
const { parseBibWithIssues, parseNames, texToPlain, formatBibEntry, citedKeys, citesAll } =
  await import('../packages/core/src/bib/index.ts');

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 500);
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const pick = (list) => list[Math.floor(random() * list.length)];

const bin = join(ROOT, 'target/release/examples/bib');

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name === '.git' || name === 'target') continue;
    const path = join(dir, name);
    if (statSync(path).isDirectory()) yield* walk(path);
    else if (/\.(?:bib|aux|bcf)$/.test(name)) yield path;
  }
}
const files = [...walk(ROOT)];
const samples = files.map((p) => readFileSync(p, 'utf8'));
samples.push(
  '@article{a,\n author = {Knuth, Donald E. and van der Aalst, Wil and {ATLAS Collaboration} and others},\n title = {The {\\TeX}book: \\"{o}ber \\\'e \\v{c} $\\alpha$ -- x},\n}\n',
  '\\citation{a,b}\n\\abx@aux@cite{0}{c}\n\\abx@aux@cite{d}\n\\citation{*}\n',
);

const MUTATIONS = [
  (s) =>
    s
      .split('\n')
      .filter(() => random() > 0.08)
      .join('\n'),
  (s) => s.slice(0, Math.floor(random() * s.length)),
  (s) => s.replace(/[{}]/g, (c) => (random() < 0.04 ? '' : c)),
  (s) => s.replace(/,/g, (c) => (random() < 0.04 ? '' : c)),
  (s) => s.replace(/=/g, (c) => (random() < 0.04 ? '' : c)),
  (s) => s.replace(/"/g, (c) => (random() < 0.1 ? '' : c)),
  (s) => s.replace(/\n/g, (c) => (random() < 0.1 ? '\r\n' : c)),
  (s) => s.replace(/ and /g, (c) => (random() < 0.3 ? '  AND\t' : c)),
  (s) => s.replace(/[A-Za-z]/g, (c) => (random() < 0.01 ? `\\"${c}` : c)),
  (s) => s.replace(/\s/g, (c) => (random() < 0.02 ? '%\n' : c)),
  (s) => s.replace(/@/g, (c) => (random() < 0.1 ? ' @' : c)),
  (s) => s.replace(/[a-z]{4}/g, (c) => (random() < 0.01 ? `${c}é😀` : c)),
  (s) => s.replace(/\bauthor\b/g, (c) => (random() < 0.3 ? 'Author' : c)),
];

function reference(text) {
  const parsed = parseBibWithIssues(text);
  return {
    parsed,
    names: parsed.entries.map((e) => ({
      author: parseNames(e.fields.author),
      editor: parseNames(e.fields.editor),
    })),
    plain: parsed.entries.map((e) =>
      Object.fromEntries(Object.entries(e.fields).map(([k, v]) => [k, texToPlain(v)])),
    ),
    formatted: parsed.entries.map(formatBibEntry),
    cited: citedKeys(text),
    citesAll: citesAll(text),
  };
}

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .filter((k) => value[k] !== undefined)
        .map((k) => [k, canonical(value[k])]),
    );
  }
  return value;
}

const GOLDEN = join(ROOT, 'tests/golden/bib');
if (process.argv.includes('--capture') || process.argv.includes('--verify')) {
  const capture = process.argv.includes('--capture');
  if (capture) mkdirSync(GOLDEN, { recursive: true });
  let stale = 0;
  for (const [i, file] of files.entries()) {
    if (!file.endsWith('.bib')) continue;
    const name = `${relative(ROOT, file).replaceAll('/', '__')}.json`;
    const text = `${JSON.stringify(canonical(JSON.parse(JSON.stringify(reference(samples[i])))), null, 1)}\n`;
    if (capture) writeFileSync(join(GOLDEN, name), text);
    else {
      let want = null;
      try {
        want = readFileSync(join(GOLDEN, name), 'utf8');
      } catch {}
      if (want !== text) {
        console.error(`golden differs: ${name}`);
        stale++;
      }
    }
  }
  if (stale) process.exit(1);
  console.log(`${capture ? 'wrote' : 'verified'} bibliography golden files`);
  process.exit(0);
}

function saveCase(text) {
  const file = join(mkdtempSync(join(tmpdir(), 'bib-fuzz-')), 'case.txt');
  writeFileSync(file, text);
  console.error(`  case written to ${file}`);
}

let bad = 0;
for (let round = 0; round < rounds && bad === 0; round++) {
  let text = pick(samples);
  const applied = [];
  if (round > samples.length) {
    for (let n = 1 + Math.floor(random() * 3); n > 0; n--) {
      const m = Math.floor(random() * MUTATIONS.length);
      applied.push(m);
      text = MUTATIONS[m](text);
    }
  }
  const want = canonical(JSON.parse(JSON.stringify(reference(text))));
  const run = spawnSync(bin, [], { input: text, maxBuffer: 1 << 28 });
  if (run.status !== 0) {
    console.error(`rust failed (mutations ${applied}): ${run.stderr}`);
    saveCase(text);
    bad++;
    break;
  }
  const got = canonical(JSON.parse(run.stdout.toString()));
  if (JSON.stringify(got) !== JSON.stringify(want)) {
    console.error(`DIVERGENCE (mutations ${applied})`);
    for (const part of Object.keys(want)) {
      if (JSON.stringify(got[part]) !== JSON.stringify(want[part])) {
        console.error(`  differs in ${part}`);
        const a = JSON.stringify(got[part], null, 1).split('\n');
        const b = JSON.stringify(want[part], null, 1).split('\n');
        for (let i = 0; i < Math.max(a.length, b.length); i++) {
          if (a[i] !== b[i]) {
            console.error(`  rust: ${a[i]}\n  ts:   ${b[i]}`);
            break;
          }
        }
      }
    }
    saveCase(text);
    bad++;
  }
}
if (bad) process.exit(1);
console.log(`${rounds} bibliography texts: Rust and TypeScript agree`);
