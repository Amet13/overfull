// Markdown rendering of a results.json, for the workflow's job summary.
import { CLASSES, FABRICATED, STATUSES } from './score.mjs';

const pct = (p) => (p.rate === null ? 'n/a' : `${(p.rate * 100).toFixed(1)}%`);
const ci = (p) =>
  p.low === null ? '' : ` (95% CI ${(p.low * 100).toFixed(1)}–${(p.high * 100).toFixed(1)}%)`;
const frac = (p) => `${p.k}/${p.n}`;
const secs = (s) => (s === null || s === undefined ? 'n/a' : s.toFixed(2));

export function toMarkdown(r) {
  const m = r.metrics;
  const lines = [];
  lines.push(`## Reference check benchmark, ${r.date.slice(0, 10)}`, '');
  lines.push(
    `Overfull ${r.overfullVersion}, mode ${r.mode}${r.partial ? ` (partial: ${r.dark?.length ? `${r.dark.join(', ')} failed every request` : '--limit was used'}; do not publish)` : ''}. ` +
      `${r.datasets.real.entries} real and ${r.datasets.fabricated.entries} fabricated entries.`,
    '',
  );
  lines.push(
    `| Class | total | ${STATUSES.join(' | ')} |`,
    `|---|---:|${STATUSES.map(() => '---:').join('|')}|`,
  );
  for (const c of CLASSES) {
    const row = r.counts[c];
    lines.push(`| ${c} | ${row.total} | ${STATUSES.map((s) => row[s]).join(' | ')} |`);
  }
  lines.push('', '| Metric | Value | Count |', '|---|---:|---:|');
  lines.push(
    `| False "not found" on real works | ${pct(m.falseNotFoundOnReal)}${ci(m.falseNotFoundOnReal)} | ${frac(m.falseNotFoundOnReal)} |`,
  );
  lines.push(
    `| Real works flagged as mismatch | ${pct(m.falseMismatchOnReal)} | ${frac(m.falseMismatchOnReal)} |`,
  );
  lines.push(
    `| Real works with incomplete lookup | ${pct(m.lookupIncompleteOnReal)} | ${frac(m.lookupIncompleteOnReal)} |`,
  );
  for (const c of FABRICATED)
    lines.push(
      `| Detection, ${c} | ${pct(m.detection[c])}${ci(m.detection[c])} | ${frac(m.detection[c])} |`,
    );
  lines.push(
    `| Unverifiable, real works | ${pct(m.unverifiable.real)} | ${frac(m.unverifiable.real)} |`,
  );
  lines.push(
    `| Unverifiable, all entries | ${pct(m.unverifiable.all)} | ${frac(m.unverifiable.all)} |`,
  );
  for (const [path, p] of Object.entries(m.byPath ?? {})) {
    const label = path === 'title' ? 'title only' : 'DOI or other identifier';
    lines.push(
      `| False "not found" on real works, ${label} | ${pct(p.falseNotFoundOnReal)} | ${frac(p.falseNotFoundOnReal)} |`,
      `| Unverifiable, real works, ${label} | ${pct(p.unverifiableOnReal)} | ${frac(p.unverifiableOnReal)} |`,
    );
  }
  for (const c of CLASSES)
    if (m.ambiguous?.[c]?.k)
      lines.push(
        `| reference-ambiguous warnings, ${c} | ${pct(m.ambiguous[c])} | ${frac(m.ambiguous[c])} |`,
      );
  if (m.secondsPerEntry.n)
    lines.push(
      `| Seconds per entry, median / p95 | ${secs(m.secondsPerEntry.median)} / ${secs(m.secondsPerEntry.p95)} | ${m.secondsPerEntry.n} |`,
    );
  lines.push(`| Total time | ${secs(m.secondsPerEntry.total)} s | |`);
  if (r.sources?.length)
    lines.push(
      '',
      '| Source | requests | failed requests | entries where it was switched off |',
      '|---|---:|---:|---:|',
    );
  for (const s of r.sources)
    lines.push(`| ${s.host} | ${s.requests} | ${s.failures} | ${s.skippedByBreaker} |`);
  const misses = r.entries.filter((e) => e.class === 'real' && e.status === 'not-found');
  if (misses.length) {
    lines.push(
      '',
      'Real works reported as not found:',
      '',
      ...misses.map((e) => `- \`${e.key}\`: ${e.reason ?? ''}`),
    );
  }
  lines.push(
    '',
    'To publish these numbers, run `node bench/refs/run.mjs`, then `node bench/refs/headline.mjs --write`, and commit `bench/refs/results.json` and `README.md` in a pull request.',
  );
  return `${lines.join('\n')}\n`;
}
