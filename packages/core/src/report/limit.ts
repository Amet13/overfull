import type { CheckResult, Problem, Report } from '../types.js';

/**
 * The report with at most `max` problems of each rule in each check: the first ones, in
 * the check's order. Each check lists what it left out in `omitted`. Statuses are not
 * recomputed, and `tally` counts the omitted problems too, so the result says the same
 * as the full report in fewer words. `max` below 1 keeps every problem. With `above`,
 * only rules with more than `above` problems in a check are cut down to `max`.
 */
export function limitProblems(report: Report, max: number, opts: { above?: number } = {}): Report {
  if (!(max >= 1)) return report;
  const above = opts.above ?? 0;
  return {
    ...report,
    checks: report.checks.map((c) => {
      const counts = countRules(c.problems);
      return omit(c, (p, n) => n > max && (counts.get(p.rule) ?? 0) > above);
    }),
  };
}

/**
 * The report with only the problems of `rules`; each check counts the others in
 * `omitted`, so the status, the tally and the exit code still say the same as the full
 * report.
 */
export function onlyRules(report: Report, rules: readonly string[]): Report {
  const wanted = new Set(rules);
  return { ...report, checks: report.checks.map((c) => omit(c, (p) => !wanted.has(p.rule))) };
}

function countRules(problems: Problem[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const p of problems) counts.set(p.rule, (counts.get(p.rule) ?? 0) + 1);
  return counts;
}

/** The check without the problems `drop` picks (`n`: the problem's place in its rule). */
function omit(check: CheckResult, drop: (p: Problem, n: number) => boolean): CheckResult {
  const seen = new Map<string, number>();
  const kept: Problem[] = [];
  const omitted = new Map<string, NonNullable<CheckResult['omitted']>[number]>();
  for (const p of check.problems) {
    const n = (seen.get(p.rule) ?? 0) + 1;
    seen.set(p.rule, n);
    if (!drop(p, n)) {
      kept.push(p);
      continue;
    }
    const o = omitted.get(p.rule) ?? { rule: p.rule, severity: p.severity, count: 0 };
    o.count++;
    omitted.set(p.rule, o);
  }
  if (omitted.size === 0) return check;
  const before = check.omitted ?? [];
  return { ...check, problems: kept, omitted: [...before, ...omitted.values()] };
}

/** "25 more undefined-reference" lines for a check, one per rule left out. */
export function omittedLines(check: CheckResult, code: (rule: string) => string): string[] {
  return (check.omitted ?? []).map((o) => `${o.count} more ${code(o.rule)} in ${check.check}`);
}
