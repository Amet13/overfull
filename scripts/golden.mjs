#!/usr/bin/env node
// Golden outputs of the build-log analysis, the oracle for the Rust rewrite
// (docs/design/rust-rewrite.md, phase 0).
//
//   node scripts/golden.mjs --capture   write tests/golden/log/<case>.json from corpus/<case>/main.log
//   node scripts/golden.mjs --verify    fail when the current analysis differs from the committed files
//
// A Rust implementation passes a phase when it reproduces these files byte for byte.
// Runs with plain `node` (22.18 or newer), loading the TypeScript sources directly.

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const GOLDEN = join(ROOT, 'tests/golden/log');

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

const { analyzeLog, logRules } = await import('../packages/core/src/log/index.ts');

const cases = readdirSync(join(ROOT, 'corpus'), { withFileTypes: true })
  .filter((d) => d.isDirectory())
  .map((d) => d.name)
  .filter((id) => {
    try {
      readFileSync(join(ROOT, 'corpus', id, 'main.log'));
      return true;
    } catch {
      return false;
    }
  })
  .sort();

const mode = process.argv[2];
if (mode !== '--capture' && mode !== '--verify') {
  console.error('usage: golden.mjs --capture | --verify');
  process.exit(2);
}
if (mode === '--capture') mkdirSync(GOLDEN, { recursive: true });

let bad = 0;
for (const id of cases) {
  const log = readFileSync(join(ROOT, 'corpus', id, 'main.log'), 'utf8');
  const text = `${JSON.stringify(analyzeLog(log), null, 2)}\n`;
  const file = join(GOLDEN, `${id}.json`);
  if (mode === '--capture') {
    writeFileSync(file, text);
  } else {
    let want = null;
    try {
      want = readFileSync(file, 'utf8');
    } catch {}
    if (want !== text) {
      console.error(`golden differs: ${id}`);
      bad++;
    }
  }
}

// The rule registry the Rust crate must equal (crates/overfull-log/tests/rules.rs).
const rulesFile = join(ROOT, 'tests/golden/rules/log.json');
const rulesText = `${JSON.stringify(logRules, null, 2)}\n`;
if (mode === '--capture') {
  mkdirSync(join(ROOT, 'tests/golden/rules'), { recursive: true });
  writeFileSync(rulesFile, rulesText);
} else {
  let want = null;
  try {
    want = readFileSync(rulesFile, 'utf8');
  } catch {}
  if (want !== rulesText) {
    console.error('golden differs: rules/log.json');
    bad++;
  }
}
// The PDF rules and veraPDF clause table (crates/overfull-pdf/tests/rules.rs).
const { pdfRules, veraPdfClauses } = await import('../packages/core/src/pdf/rules.ts');
const pdfRulesFile = join(ROOT, 'tests/golden/rules/pdf.json');
const pdfRulesText = `${JSON.stringify({ rules: pdfRules, clauses: veraPdfClauses }, null, 2)}\n`;
if (mode === '--capture') {
  writeFileSync(pdfRulesFile, pdfRulesText);
} else {
  let want = null;
  try {
    want = readFileSync(pdfRulesFile, 'utf8');
  } catch {}
  if (want !== pdfRulesText) {
    console.error('golden differs: rules/pdf.json');
    bad++;
  }
}
// The veraPDF report parser on the fixture reports (crates/overfull-pdf/tests/verapdf.rs).
const { parseVeraPdfReport } = await import('../packages/core/src/pdf/verapdf.ts');
const veraDir = join(ROOT, 'packages/core/test/fixtures/pdf');
const veraGolden = join(ROOT, 'tests/golden/verapdf');
if (mode === '--capture') mkdirSync(veraGolden, { recursive: true });
for (const name of readdirSync(veraDir).filter((n) => /^verapdf-.*\.(xml|json)$/.test(n))) {
  const file = join(veraGolden, `${name.replace(/\.(xml|json)$/, '')}.json`);
  const text = `${JSON.stringify(parseVeraPdfReport(readFileSync(join(veraDir, name), 'utf8')), null, 2)}\n`;
  if (mode === '--capture') {
    writeFileSync(file, text);
  } else {
    let want = null;
    try {
      want = readFileSync(file, 'utf8');
    } catch {}
    if (want !== text) {
      console.error(`golden differs: verapdf/${name}`);
      bad++;
    }
  }
}
if (bad) process.exit(1);
console.log(`${mode === '--capture' ? 'wrote' : 'verified'} ${cases.length} golden files`);
