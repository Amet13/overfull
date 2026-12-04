// Scoring for the reference-check benchmark. Pure functions: no network, no files.
//
// An item is { key, class, status, seconds?, wrongWork?, path?, ambiguous? }:
//   class   x-bench label of the entry: real | invented | wrong-metadata | wrong-doi
//   status  what the check answered: verified | mismatch | not-found | unverifiable | error
//   wrongWork  set by the check when the entry's own DOI resolves to a different work
//   path    how the entry is looked up: identifier (DOI, arXiv, ACL, PubMed id) or title
//   ambiguous  the check reported reference-ambiguous (a warning: another work has the title)
import { proportion, quantile } from '../../evals/lib/stats.mjs';

export const STATUSES = ['verified', 'mismatch', 'not-found', 'unverifiable', 'error'];
export const FABRICATED = ['invented', 'wrong-metadata', 'wrong-doi'];
export const CLASSES = ['real', ...FABRICATED];

/** A fabricated entry counts as detected when the check reports it: not found, a mismatch, or a DOI of another work. */
export function isDetected(item) {
  return item.status === 'not-found' || item.status === 'mismatch' || Boolean(item.wrongWork);
}

/** Real-work rates and detection for one lookup path. */
function pathMetrics(items) {
  const real = items.filter((i) => i.class === 'real');
  const share = (status) => proportion(real.filter((i) => i.status === status).length, real.length);
  return {
    falseNotFoundOnReal: share('not-found'),
    falseMismatchOnReal: share('mismatch'),
    unverifiableOnReal: share('unverifiable'),
    lookupIncompleteOnReal: share('error'),
    detection: Object.fromEntries(
      FABRICATED.map((c) => {
        const rows = items.filter((i) => i.class === c);
        return [c, proportion(rows.filter(isDetected).length, rows.length)];
      }),
    ),
  };
}

/**
 * Hosts that failed every request they got: the run did not measure what they add, so it
 * is partial. The dblp search API (dblp.org) is behind a bot wall; it does not count when
 * the SPARQL endpoint, which the check uses first, answered.
 */
export function darkSources(sources) {
  const answered = (host) =>
    sources.some((s) => s.host === host && s.requests > 0 && s.failures < s.requests);
  return sources
    .filter((s) => s.requests > 0 && s.failures >= s.requests)
    .filter((s) => !(s.host === 'dblp.org' && answered('sparql.dblp.org')))
    .map((s) => s.host);
}

export function score(items) {
  const counts = Object.fromEntries(
    CLASSES.map((c) => [c, { total: 0, ...Object.fromEntries(STATUSES.map((s) => [s, 0])) }]),
  );
  for (const it of items) {
    const row = counts[it.class];
    if (!row) throw new Error(`unknown class "${it.class}" for ${it.key}`);
    if (!STATUSES.includes(it.status))
      throw new Error(`unknown status "${it.status}" for ${it.key}`);
    row.total++;
    row[it.status]++;
  }
  const real = items.filter((i) => i.class === 'real');
  const detection = {};
  for (const c of FABRICATED) {
    const rows = items.filter((i) => i.class === c);
    const detected = rows.filter(isDetected);
    detection[c] = {
      ...proportion(detected.length, rows.length),
      // Entries the check passed as verified: the failures that matter.
      verified: rows.filter((i) => i.status === 'verified' && !i.wrongWork).length,
      // Entries it could not decide (no scholarly source answered, or the type is not checkable).
      undecided: rows.filter((i) => i.status === 'unverifiable' || i.status === 'error').length,
    };
  }
  const secs = items.map((i) => i.seconds).filter((s) => typeof s === 'number');
  const withPath = items.some((i) => i.path);
  const ambiguous = Object.fromEntries(
    CLASSES.map((c) => {
      const rows = items.filter((i) => i.class === c);
      return [c, proportion(rows.filter((i) => i.ambiguous).length, rows.length)];
    }),
  );
  return {
    counts,
    metrics: {
      // Real works the check called "not found". The number that matters most.
      falseNotFoundOnReal: proportion(
        real.filter((i) => i.status === 'not-found').length,
        real.length,
      ),
      // Real works that were found but flagged as a mismatch.
      falseMismatchOnReal: proportion(
        real.filter((i) => i.status === 'mismatch').length,
        real.length,
      ),
      // Real works the check could not decide because an index was unreachable.
      lookupIncompleteOnReal: proportion(
        real.filter((i) => i.status === 'error').length,
        real.length,
      ),
      detection,
      unverifiable: {
        real: proportion(real.filter((i) => i.status === 'unverifiable').length, real.length),
        all: proportion(items.filter((i) => i.status === 'unverifiable').length, items.length),
      },
      // Per lookup path: a pooled rate hides that the title-only path is the weak one.
      ...(withPath
        ? {
            byPath: {
              identifier: pathMetrics(items.filter((i) => i.path === 'identifier')),
              title: pathMetrics(items.filter((i) => i.path === 'title')),
            },
          }
        : {}),
      // Entries reported as reference-ambiguous (a warning), per class. Not in detection.
      ambiguous,
      secondsPerEntry: {
        n: secs.length,
        median: quantile(secs, 0.5),
        p95: quantile(secs, 0.95),
        total: secs.reduce((a, b) => a + b, 0),
      },
    },
  };
}
