// Golden cases for the venue check of the browser entry (crates/overfull-wasm), made by the
// TypeScript `venueCheck`: every corpus main.tex under several venue profiles, and PDF facts
// of different page counts and paper sizes (with an .aux that ends the main text).
//   node scripts/wasm-venue-golden.mjs            writes tests/golden/wasm/venue.json
//   node scripts/wasm-venue-golden.mjs --check    fails when the file is stale

import assert from 'node:assert/strict';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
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
const originalEmit = process.emit;
process.emit = function quiet(event, warning, ...rest) {
  if (event === 'warning' && warning?.name === 'ExperimentalWarning') return false;
  return originalEmit.call(this, event, warning, ...rest);
};
const core = await import('../packages/core/src/index.ts');
const { resolveProfile, venueCheck } = core;

const NOW = Date.UTC(2026, 5, 1);
const PROFILES = [
  'generic',
  'neurips-2026',
  'iclr-2027',
  'icml-2026',
  'springer-lncs',
  'ieee-conference',
];

function run(input) {
  const { profile, ...ctx } = input;
  const result = venueCheck(resolveProfile(profile), { ...ctx, now: new Date(NOW) });
  return JSON.parse(JSON.stringify(result));
}

function facts(pageCount, widthMm, heightMm, refsAt) {
  const pages = Array.from({ length: pageCount }, (_, i) => ({
    number: i + 1,
    text: i + 1 === refsAt ? 'References\n[1] A. Smith. A paper.' : `Page ${i + 1} text.`,
    widthMm,
    heightMm,
  }));
  return {
    pageCount,
    pages,
    info: {},
    xmp: {},
    tagged: false,
    hasStructTree: false,
    figures: [],
  };
}

const cases = [];
const add = (name, input) => cases.push({ name, input, now: NOW, expected: run(input) });
for (const name of readdirSync(join(ROOT, 'corpus')).sort()) {
  let tex;
  try {
    tex = readFileSync(join(ROOT, 'corpus', name, 'main.tex'), 'utf8');
  } catch {
    continue;
  }
  for (const profile of PROFILES) {
    add(`${name}/${profile}`, { profile, texFiles: [{ path: 'main.tex', content: tex }] });
  }
}
const aux = (label) => `\\newlabel{${label}}{{1}{9}{}{}{}}\n`;
for (const profile of PROFILES) {
  for (const [label, f] of [
    ['a4-9', facts(9, 210, 297, 9)],
    ['letter-9', facts(9, 215.9, 279.4, 9)],
    ['a4-14', facts(14, 210, 297, 12)],
    ['letter-30', facts(30, 215.9, 279.4, 25)],
  ]) {
    add(`facts/${label}/${profile}`, { profile, facts: f, aux: aux('sec:end') });
    add(`facts+tex/${label}/${profile}`, {
      profile,
      facts: f,
      texFiles: [
        {
          path: 'main.tex',
          content:
            '\\documentclass{article}\n\\author{Jane Doe}\n\\begin{document}\n\\end{document}\n',
        },
      ],
      log: 'This is pdfTeX, Version 3.141592653-2.6-1.40.26 (TeX Live 2025)\n',
      files: ['main.tex', 'main.bbl'],
    });
  }
}
const out = `${JSON.stringify(cases, null, 1)}\n`;
const path = join(ROOT, 'tests/golden/wasm/venue.json');
if (process.argv.includes('--check')) {
  assert.equal(readFileSync(path, 'utf8'), out, 'tests/golden/wasm/venue.json is stale');
  console.log(`wasm venue golden: ${cases.length} cases current`);
} else {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, out);
  console.log(`wrote ${cases.length} cases`);
}
