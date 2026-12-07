// Scoring for the build-log rules. Pure functions: no files, no Node APIs beyond the language.
//
// A corpus case says which rules its log must raise (`expect`). A rule that fires on a case
// that does not expect it is a false positive. Per rule:
//   recall    = cases that expect the rule and raise it / cases that expect it
//   precision = cases that expect the rule and raise it / cases that raise it
import { proportion } from '../../evals/lib/stats.mjs';

/**
 * @param {{id: string, expect: string[], fired: string[]}[]} cases
 * @param {string[]} allRules ids of every rule the log analysis can emit
 */
export function score(cases, allRules) {
  const rules = new Map();
  const entry = (id) => {
    if (!rules.has(id))
      rules.set(id, { rule: id, expected: 0, hit: 0, raised: 0, falsePositive: 0 });
    return rules.get(id);
  };
  let exact = 0;
  let pairsExpected = 0;
  let pairsHit = 0;
  let pairsRaised = 0;
  const clean = { cases: 0, withFalsePositive: 0 };
  const misses = [];
  for (const c of cases) {
    const fired = new Set(c.fired);
    const expected = new Set(c.expect);
    for (const id of expected) {
      const e = entry(id);
      e.expected++;
      pairsExpected++;
      if (fired.has(id)) {
        e.hit++;
        pairsHit++;
      }
    }
    for (const id of fired) {
      const e = entry(id);
      e.raised++;
      pairsRaised++;
      if (!expected.has(id)) e.falsePositive++;
    }
    const same = fired.size === expected.size && [...fired].every((id) => expected.has(id));
    if (same) exact++;
    else misses.push(c.id);
    if (expected.size === 0) {
      clean.cases++;
      if (fired.size > 0) clean.withFalsePositive++;
    }
  }
  const perRule = [...rules.values()]
    .map((e) => ({
      ...e,
      recall: proportion(e.hit, e.expected),
      precision: proportion(e.hit, e.hit + e.falsePositive),
    }))
    .sort((a, b) => a.rule.localeCompare(b.rule));
  const covered = new Set(cases.flatMap((c) => c.expect));
  return {
    cases: cases.length,
    exactCases: proportion(exact, cases.length),
    recall: proportion(pairsHit, pairsExpected),
    precision: proportion(pairsHit, pairsRaised),
    cleanCases: { ...clean },
    coverage: {
      rules: allRules.length,
      withCorpusCase: allRules.filter((id) => covered.has(id)).length,
      without: allRules.filter((id) => !covered.has(id)),
    },
    misses,
    perRule,
  };
}
