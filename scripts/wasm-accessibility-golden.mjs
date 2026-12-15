// Golden cases for the accessibility check of the browser entry (crates/overfull-wasm): the
// PDF facts of tests/golden/accessibility under several venue profiles, run through the
// TypeScript `accessibilityCheck` and the `browserAccessibility` step of
// site/src/scripts/pipeline.ts (copied here, as that file needs a browser).
//   node scripts/wasm-accessibility-golden.mjs            writes tests/golden/wasm/accessibility.json
//   node scripts/wasm-accessibility-golden.mjs --check    fails when the file is stale

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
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
const { resolveProfile, accessibilityCheck, statusOf } = core;

const PROFILES = [
  'generic',
  'thesis',
  'neurips-2026',
  'iclr-2027',
  'springer-lncs',
  'ieee-conference',
];

// Same as `browserAccessibility` in site/src/scripts/pipeline.ts.
function browserAccessibility(result) {
  const problems = result.problems.map((p) =>
    p.rule === 'verapdf-not-run'
      ? {
          ...p,
          severity: 'info',
          message:
            'veraPDF does not run in the browser. Full PDF/UA validation runs in `overfull check`.',
        }
      : p,
  );
  const counted = problems.filter((p) => p.severity !== 'info').length;
  return {
    ...result,
    problems,
    status: statusOf(problems),
    summary: counted
      ? `${counted} accessibility problem${counted === 1 ? '' : 's'}`
      : 'Tagged, language and title set',
  };
}

const source = JSON.parse(
  readFileSync(join(ROOT, 'tests/golden/accessibility/cases.json'), 'utf8'),
);
const cases = [];
source.forEach((c, i) => {
  if (!c.input?.facts) return;
  for (const profile of PROFILES) {
    const level = resolveProfile(profile).accessibility;
    const result = browserAccessibility(
      accessibilityCheck(c.input.facts, { verapdf: null, level }),
    );
    cases.push({
      name: `${i}/${profile}`,
      input: { profile, facts: c.input.facts },
      expected: JSON.parse(JSON.stringify(result)),
    });
  }
});
const out = `${JSON.stringify(cases, null, 1)}\n`;
const path = join(ROOT, 'tests/golden/wasm/accessibility.json');
if (process.argv.includes('--check')) {
  assert.equal(readFileSync(path, 'utf8'), out, 'tests/golden/wasm/accessibility.json is stale');
  console.log(`wasm accessibility golden: ${cases.length} cases current`);
} else {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, out);
  console.log(`wrote ${cases.length} cases`);
}
