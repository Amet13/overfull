// Golden cases for the offline references check of the browser entry (crates/overfull-wasm),
// made by the TypeScript of site/src/scripts/pipeline.ts (offline branch): every corpus .bib
// alone, with an .aux that cites some keys and a missing one, and an .aux alone.
//   node scripts/wasm-references-golden.mjs            writes tests/golden/wasm/references.json
//   node scripts/wasm-references-golden.mjs --check   fails when the file is stale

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
const { parseBibWithIssues, citedKeys, missingKeys, verifyEntries, refsCheck, statusOf } = core;

async function offlineReferences(files) {
  const bibs = files.filter((f) => f.kind === 'bib');
  const auxes = files.filter((f) => f.kind === 'aux');
  const entries = [];
  const issues = [];
  for (const b of bibs) {
    const parsed = parseBibWithIssues(b.text);
    entries.push(...parsed.entries.map((e) => ({ ...e, file: b.name })));
    issues.push(...parsed.issues);
  }
  const cited = [...new Set(auxes.flatMap((a) => citedKeys(a.text)))];
  if (!bibs.length) {
    return {
      check: 'references',
      status: 'skipped',
      problems: [],
      skippedReason: `${cited.length} cited keys found; add the .bib file to check them`,
    };
  }
  const extra = cited.length ? missingKeys(cited, entries) : [];
  const toCheck = cited.length ? entries.filter((e) => cited.includes(e.key)) : entries;
  const offline = await verifyEntries(toCheck, { offline: true });
  const check = refsCheck(offline, { entries, issues, bibFile: bibs[0]?.name, extra });
  const note = `Online verification is off: ${toCheck.length} of ${entries.length} entries parsed, none looked up`;
  if (check.status === 'skipped' || offline.every((r) => r.reason === 'offline')) {
    check.skippedReason = note;
    check.summary = note;
    check.status = check.problems.length ? statusOf(check.problems) : 'skipped';
  }
  return check;
}

const cases = [];
for (const name of readdirSync(join(ROOT, 'corpus')).sort()) {
  const dir = join(ROOT, 'corpus', name);
  let bib;
  try {
    bib = readFileSync(join(dir, 'references.bib'), 'utf8');
  } catch {
    continue;
  }
  const keys = [...bib.matchAll(/^@\w+\s*\{\s*([^,\s]+)\s*,/gm)].map((m) => m[1]);
  const half = keys.slice(0, Math.ceil(keys.length / 2));
  const aux = (ks) => `${ks.map((k) => `\\citation{${k}}`).join('\n')}\n`;
  const b = { name: 'references.bib', kind: 'bib', text: bib };
  for (const [label, files] of [
    ['bib', [b]],
    ['bib+aux', [b, { name: 'main.aux', kind: 'aux', text: aux([...half, 'ghost2099']) }]],
    ['aux', [{ name: 'main.aux', kind: 'aux', text: aux(half) }]],
  ]) {
    cases.push({ name: `${name}/${label}`, files, expected: await offlineReferences(files) });
  }
}
const out = `${JSON.stringify(cases, null, 1)}\n`;
const path = join(ROOT, 'tests/golden/wasm/references.json');
if (process.argv.includes('--check')) {
  assert.equal(readFileSync(path, 'utf8'), out, 'tests/golden/wasm/references.json is stale');
  console.log(`wasm references golden: ${cases.length} cases current`);
} else {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, out);
  console.log(`wrote ${cases.length} cases`);
}
