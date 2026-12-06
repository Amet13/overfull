// Scoring of Overfull on HALLMARK (github.com/rpatrik96/hallmark, MIT). Pure functions:
// no network, no files.
//
// An entry is flagged when `overfull check` gives it an error or a warning that says the
// entry is wrong: not found in any index, its DOI or arXiv id names another work, its
// metadata differs from the record, or another work has its title (reference-ambiguous).
// "Lookup failed" (too few indexes answered) and "unverifiable" (info) say nothing about
// the entry: they are UNCERTAIN, which HALLMARK counts as VALID.
import { proportion } from '../../evals/lib/stats.mjs';
import { darkSources } from '../refs/score.mjs';

/**
 * The hosts that make a run partial: those that left more than 1% of the entries without
 * an answer (`failedEntries` counts the entries for which a request to the host failed,
 * or was skipped because the client took the host out for the rest of the run). An index
 * that is down, from the start or from halfway, leaves many; Semantic Scholar's rate
 * limit without a key leaves the one or two entries that reach that fallback, and such a
 * run is published with the host and its count named on the page. The dblp search API
 * does not count while dblp's SPARQL endpoint answered, as in bench/refs.
 * Results written before `failedEntries` existed: every host that failed every request.
 * sources: { host, requests, failures, failedEntries }.
 */
export function outages(sources, entryCount) {
  if (sources.some((s) => s.failedEntries === undefined)) return darkSources(sources);
  const sparqlAnswered = sources.some(
    (s) => s.host === 'sparql.dblp.org' && s.requests > s.failures,
  );
  return sources
    .filter((s) => s.failedEntries > entryCount / 100)
    .filter((s) => !(s.host === 'dblp.org' && sparqlAnswered))
    .map((s) => s.host);
}

/** Hosts that left some entries without an answer, but not enough to be an outage. */
export function minorFailures(sources, entryCount) {
  const out = outages(sources, entryCount);
  return sources
    .filter((s) => (s.failedEntries ?? 0) > 0 && !out.includes(s.host))
    .filter((s) => !(s.host === 'dblp.org' && sources.some((x) => x.host === 'sparql.dblp.org')))
    .map((s) => ({ host: s.host, entries: s.failedEntries }));
}

/** Overfull's answer for one entry → a HALLMARK prediction label. */
export function labelOf(result) {
  if (result.status === 'not-found' || result.status === 'mismatch') return 'HALLUCINATED';
  if (result.wrongWork || result.ambiguous) return 'HALLUCINATED';
  if (result.status === 'verified') return 'VALID';
  return 'UNCERTAIN';
}

/**
 * HALLMARK asks for P(label is correct). Overfull has no calibrated score, so these are
 * fixed per answer: they rank answers for AUROC and are not probabilities.
 */
export function confidenceOf(result) {
  if (result.wrongWork) return 0.95;
  if (result.status === 'not-found') return 0.9;
  if (result.status === 'verified') return 0.9;
  if (result.status === 'mismatch') return 0.75;
  if (result.ambiguous) return 0.6;
  return 0.5;
}

/** Which Overfull answer led to the label, for the per-reason table. */
export function reasonOf(result) {
  if (result.wrongWork) return 'wrong-work';
  if (result.status === 'mismatch' || result.status === 'not-found') return result.status;
  if (result.ambiguous) return 'ambiguous';
  return result.status;
}

const flagged = (p) => p.label === 'HALLUCINATED';

/**
 * items: { key, label (truth: VALID | HALLUCINATED), type, tier, predicted, reason }.
 * Detection rate = flagged hallucinated / hallucinated; FPR = flagged valid / valid;
 * UNCERTAIN counts as VALID, as HALLMARK scores it.
 */
export function score(items) {
  const bad = items.filter((i) => i.label === 'HALLUCINATED');
  const good = items.filter((i) => i.label === 'VALID');
  for (const i of items) {
    if (i.label !== 'VALID' && i.label !== 'HALLUCINATED')
      throw new Error(`unknown label "${i.label}" for ${i.key}`);
    if (!['VALID', 'HALLUCINATED', 'UNCERTAIN'].includes(i.predicted))
      throw new Error(`unknown prediction "${i.predicted}" for ${i.key}`);
  }
  const tp = bad.filter((i) => flagged({ label: i.predicted })).length;
  const fp = good.filter((i) => flagged({ label: i.predicted })).length;
  const precision = tp + fp ? tp / (tp + fp) : null;
  const recall = bad.length ? tp / bad.length : null;
  const f1 =
    precision !== null && recall !== null && precision + recall > 0
      ? (2 * precision * recall) / (precision + recall)
      : null;
  const rate = (rows) =>
    proportion(rows.filter((i) => flagged({ label: i.predicted })).length, rows.length);
  const tiers = Object.fromEntries(
    [1, 2, 3].map((t) => [`tier${t}`, rate(bad.filter((i) => i.tier === t))]),
  );
  const types = [...new Set(bad.map((i) => i.type))].sort();
  const reasons = (rows) => {
    const out = {};
    for (const r of rows) out[r.reason] = (out[r.reason] ?? 0) + 1;
    return out;
  };
  return {
    detectionRate: rate(bad),
    falsePositiveRate: rate(good),
    precision,
    f1,
    uncertainOnValid: proportion(
      good.filter((i) => i.predicted === 'UNCERTAIN').length,
      good.length,
    ),
    uncertainOnHallucinated: proportion(
      bad.filter((i) => i.predicted === 'UNCERTAIN').length,
      bad.length,
    ),
    ...tiers,
    byType: Object.fromEntries(
      types.map((t) => {
        const rows = bad.filter((i) => i.type === t);
        return [t, { tier: rows[0]?.tier ?? null, ...rate(rows) }];
      }),
    ),
    reasonsOnValid: reasons(good),
    reasonsOnHallucinated: reasons(bad),
  };
}

/**
 * results.json → HALLMARK's prediction format, one JSON object per line, for
 * `hallmark evaluate --predictions <file> --split <split>`.
 */
export function toPredictions(results) {
  return results.entries
    .map((i) =>
      JSON.stringify({
        bibtex_key: i.key,
        label: i.predicted,
        confidence: i.confidence,
        reason: i.detail ?? i.reason,
        ...(i.source ? { api_sources_queried: [i.source] } : {}),
        ...(typeof i.seconds === 'number' ? { wall_clock_seconds: i.seconds } : {}),
      }),
    )
    .map((line) => `${line}\n`)
    .join('');
}

/** The plan's targets: Tier 1 ≥ 95%, Tier 2 ≥ 70%, false positives ≤ 3%. */
export const TARGETS = { tier1: 0.95, tier2: 0.7, falsePositiveRate: 0.03 };

const pct = (p) =>
  p?.rate === null || p?.rate === undefined ? 'n/a' : `${(p.rate * 100).toFixed(1)}%`;
const ci = (p) =>
  p?.low === null || p?.low === undefined
    ? ''
    : ` (95% CI ${(p.low * 100).toFixed(1)}–${(p.high * 100).toFixed(1)}%)`;
const frac = (p) => `${p.k}/${p.n}`;

/** The table on the accuracy page and in the job summary. */
export function toMarkdown(r) {
  const m = r.metrics;
  // Runs written before `outages` existed: every dark host of a partial run was one.
  // Runs written before `outages` existed: every dark host of a partial run was one.
  const outage = r.outages ?? (r.partial ? r.dark : undefined) ?? [];
  const silent = (host) => {
    const n = r.sources?.find((s) => s.host === host)?.failedEntries;
    return n === undefined
      ? `${host} failed every request`
      : `${host} did not answer for ${n} ${n === 1 ? 'entry' : 'entries'}`;
  };
  const minor = minorFailures(r.sources ?? [], r.dataset.valid + r.dataset.hallucinated)
    .filter((m) => !outage.includes(m.host))
    .map((m) => silent(m.host));
  const lines = [
    `Overfull ${r.overfullVersion} on HALLMARK ${r.dataset.version} \`${r.dataset.split}\` ` +
      `(${r.dataset.valid} valid, ${r.dataset.hallucinated} hallucinated entries), ` +
      `${r.date.slice(0, 10)}${r.partial ? `, **partial run: ${outage.length ? outage.map(silent).join(', ') : '--limit was used'}; do not publish**` : ''}` +
      `${minor.length ? `; ${minor.join(', ')}` : ''}.`,
    '',
    '| Measure | Overfull | Count | Target |',
    '|---|---:|---:|---:|',
    `| Detection, all hallucinated entries | ${pct(m.detectionRate)}${ci(m.detectionRate)} | ${frac(m.detectionRate)} | |`,
    `| Detection, Tier 1 (easy) | ${pct(m.tier1)} | ${frac(m.tier1)} | ≥ 95% |`,
    `| Detection, Tier 2 (medium) | ${pct(m.tier2)} | ${frac(m.tier2)} | ≥ 70% |`,
    `| Detection, Tier 3 (hard) | ${pct(m.tier3)} | ${frac(m.tier3)} | |`,
    `| Valid entries flagged (false positives) | ${pct(m.falsePositiveRate)}${ci(m.falsePositiveRate)} | ${frac(m.falsePositiveRate)} | ≤ 3% |`,
    `| Valid entries left undecided | ${pct(m.uncertainOnValid)} | ${frac(m.uncertainOnValid)} | |`,
    `| F1 | ${m.f1 === null ? 'n/a' : m.f1.toFixed(3)} | | |`,
    '',
    '| Hallucination type | Tier | Detected | Count |',
    '|---|---:|---:|---:|',
  ];
  const byTier = Object.entries(m.byType).sort(
    ([a, x], [b, y]) => (x.tier ?? 9) - (y.tier ?? 9) || a.localeCompare(b),
  );
  for (const [type, p] of byTier)
    lines.push(`| \`${type}\` | ${p.tier ?? ''} | ${pct(p)} | ${frac(p)} |`);
  return `${lines.join('\n')}\n`;
}
