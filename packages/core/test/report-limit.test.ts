/**
 * `limitProblems` bounds what an agent reads. A thesis draft gave a 1.5 MB JSON report
 * (1,604 undefined-reference problems), which no agent can read whole. Keeping the first
 * N problems of each rule, with a count of the rest, must not change what the run
 * found: statuses, the tally and the exit code come from every problem.
 */
import { describe, expect, it } from 'vitest';
import { formatHuman, formatMarkdown, limitProblems, onlyRules } from '../src/report/index.js';
import { tally } from '../src/report/shared.js';
import type { Problem, Report } from '../src/types.js';

const undefinedRef = (i: number): Problem => ({
  rule: 'undefined-reference',
  check: 'build',
  severity: 'warning',
  message: `Reference \`fig:${i}\` is undefined`,
  location: { file: 'main.tex', line: i },
  evidence: `LaTeX Warning: Reference \`fig:${i}' on page 1 undefined`,
});

const report: Report = {
  tool: 'overfull',
  version: '0.0.0',
  status: 'fail',
  checks: [
    {
      check: 'build',
      status: 'fail',
      problems: [
        ...Array.from({ length: 30 }, (_, i) => undefinedRef(i + 1)),
        {
          rule: 'latex-error',
          check: 'build',
          severity: 'error',
          message: 'Undefined control sequence',
        },
      ],
    },
    { check: 'references', status: 'pass', problems: [] },
  ],
};

describe('limitProblems', () => {
  const limited = limitProblems(report, 5);
  const build = limited.checks[0];

  it('keeps the first N problems of each rule and counts the rest', () => {
    expect(build?.problems.map((p) => p.rule)).toEqual([
      ...Array(5).fill('undefined-reference'),
      'latex-error',
    ]);
    expect(build?.problems[4]?.location?.line).toBe(5);
    expect(build?.omitted).toEqual([
      { rule: 'undefined-reference', severity: 'warning', count: 25 },
    ]);
    expect(limited.checks[1]?.omitted).toBeUndefined();
  });

  it('changes no status and no count, and leaves the report as it was', () => {
    expect(limited.status).toBe('fail');
    expect(build?.status).toBe('fail');
    expect(tally(limited)).toEqual(tally(report));
    expect(report.checks[0]?.problems).toHaveLength(31);
  });

  it('says how many were left out in the terminal and in Markdown', () => {
    expect(formatHuman(limited)).toContain('25 more undefined-reference');
    expect(formatMarkdown(limited)).toContain('25 more `undefined-reference`');
  });
});

describe('limitProblems with above', () => {
  it('cuts down only the rules with more than `above` problems', () => {
    const few = { ...report, checks: [{ ...(report.checks[0] as Report['checks'][number]) }] };
    const twelve = limitProblems(few, 10, { above: 29 });
    expect(twelve.checks[0]?.problems).toHaveLength(11);
    expect(twelve.checks[0]?.omitted).toEqual([
      { rule: 'undefined-reference', severity: 'warning', count: 20 },
    ]);
    expect(limitProblems(few, 10, { above: 30 }).checks[0]?.problems).toHaveLength(31);
  });

  it('points to --rule for the rest', () => {
    expect(formatHuman(limitProblems(report, 10, { above: 20 }))).toContain(
      '… 20 more undefined-reference in build (--rule undefined-reference)',
    );
  });
});

describe('onlyRules', () => {
  const only = onlyRules(report, ['latex-error']);

  it('keeps the problems of the rules asked for and counts the others', () => {
    expect(only.checks[0]?.problems.map((p) => p.rule)).toEqual(['latex-error']);
    expect(only.checks[0]?.omitted).toEqual([
      { rule: 'undefined-reference', severity: 'warning', count: 30 },
    ]);
  });

  it('changes no status and no count', () => {
    expect(only.status).toBe('fail');
    expect(tally(only)).toEqual(tally(report));
  });
});
