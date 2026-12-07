#!/usr/bin/env node
// Accuracy of the build-log rules on the corpus (corpus/<case>/main.log, recorded from a real
// TeX Live run). No Docker, no network: it reads the committed logs.
//
//   node bench/rules/run.mjs           # print the table
//   node bench/rules/run.mjs --write   # write results.json and the block in docs/guide/accuracy.md
//   node bench/rules/run.mjs --check   # exit 1 when either differs from the logs and the rules
//
// The corpus is where the rules were written, not a sample drawn from the wild: the numbers
// show that nothing regressed, not how often a rule works on your document. The docs say so.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { score } from './score.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const RESULTS = join(here, 'results.json');
const DOC = join(root, 'docs', 'guide', 'accuracy.md');
export const START = '<!-- rules:start (written by bench/rules/run.mjs --write) -->';
export const END = '<!-- rules:end -->';

registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      const relative = specifier.startsWith('./') || specifier.startsWith('../');
      if (error?.code === 'ERR_MODULE_NOT_FOUND' && relative && specifier.endsWith('.js'))
        return nextResolve(`${specifier.slice(0, -3)}.ts`, context);
      throw error;
    }
  },
});
const originalEmit = process.emit;
process.emit = function quiet(event, warning, ...rest) {
  if (event === 'warning' && warning?.name === 'ExperimentalWarning') return false;
  return originalEmit.call(this, event, warning, ...rest);
};
const { analyzeLog, logRules } = await import('../../packages/core/src/log/index.ts');

export function measure() {
  const dir = join(root, 'corpus');
  const ids = readdirSync(dir, { withFileTypes: true })
    .filter((d) => d.isDirectory())
    .map((d) => d.name)
    .sort();
  const cases = ids.map((id) => {
    const spec = JSON.parse(readFileSync(join(dir, id, 'case.json'), 'utf8'));
    const { build, output } = analyzeLog(readFileSync(join(dir, id, 'main.log'), 'utf8'));
    const fired = [...new Set([...build.problems, ...output.problems].map((p) => p.rule))];
    return { id, expect: spec.expect, fired };
  });
  return score(
    cases,
    logRules.map((r) => r.id),
  );
}

const pct = (p) => (p.rate === null ? 'n/a' : `${(p.rate * 100).toFixed(1)}%`);
const range = (p) =>
  p.rate === null ? '' : ` (95% CI ${(p.low * 100).toFixed(1)}–${(p.high * 100).toFixed(1)}%)`;

export function block(r) {
  const lines = [
    START,
    '',
    `Build-log rules on the ${r.cases} cases of \`corpus/\`:`,
    '',
    '| Measure | Value | Count |',
    '|---|---:|---:|',
    `| Cases where the rules raised exactly the expected set | ${pct(r.exactCases)}${range(r.exactCases)} | ${r.exactCases.k}/${r.exactCases.n} |`,
    `| Recall (expected rule raised) | ${pct(r.recall)}${range(r.recall)} | ${r.recall.k}/${r.recall.n} |`,
    `| Precision (raised rule was expected) | ${pct(r.precision)}${range(r.precision)} | ${r.precision.k}/${r.precision.n} |`,
    `| Clean documents with a false alarm | ${r.cleanCases.withFalsePositive}/${r.cleanCases.cases} | |`,
    `| Rules with a corpus case | ${((r.coverage.withCorpusCase / r.coverage.rules) * 100).toFixed(1)}% | ${r.coverage.withCorpusCase}/${r.coverage.rules} |`,
    '',
  ];
  if (r.coverage.without.length > 0)
    lines.push(
      `No corpus case yet: ${r.coverage.without.map((id) => `\`${id}\``).join(', ')}.`,
      '',
    );
  lines.push('| Rule | Expected | Raised | Recall | Precision |', '|---|---:|---:|---:|---:|');
  for (const e of r.perRule)
    lines.push(
      `| \`${e.rule}\` | ${e.expected} | ${e.raised} | ${pct(e.recall)} | ${pct(e.precision)} |`,
    );
  lines.push('', END);
  return lines.join('\n');
}

export function withBlock(text, next) {
  const a = text.indexOf(START);
  const b = text.indexOf(END);
  if (a < 0 || b < a) throw new Error(`${DOC}: markers missing`);
  return text.slice(0, a) + next + text.slice(b + END.length);
}

const mode = process.argv[2];
if (import.meta.url === `file://${process.argv[1]}`) {
  const r = measure();
  const json = `${JSON.stringify(r, null, 2)}\n`;
  const doc = withBlock(readFileSync(DOC, 'utf8'), block(r));
  if (mode === '--write') {
    writeFileSync(RESULTS, json);
    writeFileSync(DOC, doc);
  } else if (mode === '--check') {
    const stale = [];
    if (readFileSync(RESULTS, 'utf8') !== json) stale.push('bench/rules/results.json');
    if (readFileSync(DOC, 'utf8') !== doc) stale.push('docs/guide/accuracy.md');
    if (stale.length > 0) {
      console.error(`stale: ${stale.join(', ')}; run: node bench/rules/run.mjs --write`);
      process.exitCode = 1;
    }
  } else console.log(block(r));
}
