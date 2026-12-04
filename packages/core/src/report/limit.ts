import type { CheckResult, Problem, Report } from '../types.js';

/**
 * The report with at most `max` problems of each rule in each check: the first ones, in
 * the check's order. Each check lists what it left out in `omitted`. Statuses are not
 * recomputed, and `tally` counts the omitted problems too, so the result says the same
 * as the full report in fewer words. `max` below 1 keeps every problem.
 */
export function limitProblems(report: Report, max: number): Report {
  if (!(max >= 1)) return report;
  return { ...report, checks: report.checks.map((c) => limitCheck(c, Math.floor(max))) };
}

function limitCheck(check: CheckResult, max: number): CheckResult {
  const seen = new Map<string, number>();
  const kept: Problem[] = [];
  const omitted = new Map<string, NonNullable<CheckResult['omitted']>[number]>();
  for (const p of check.problems) {
    const n = (seen.get(p.rule) ?? 0) + 1;
    seen.set(p.rule, n);
    if (n <= max) {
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
