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

/**
 * GitHub keeps at most 1 MiB of a step's job summary and shows nothing of a larger one;
 * a thesis draft's Markdown report reached 630 KB. The Markdown lists the first 20
 * problems of each rule and stops before 900 KB, saying how many it left out.
 */
describe('formatMarkdown bounds the job summary', () => {
  const MiB = 1024 * 1024;
  const size = (s: string) => new TextEncoder().encode(s).length;
  const items = (md: string) => md.split('\n').filter((l) => l.startsWith('- **')).length;

  it('lists the first 20 problems of a rule and counts the rest', () => {
    const md = formatMarkdown(report);
    expect(items(md)).toBe(21);
    expect(md).toContain('fig:20');
    expect(md).not.toContain('fig:21`');
    expect(md).toContain('10 more `undefined-reference` in build');
    expect(md).not.toContain('not listed');
  });

  it('lists every problem with perRule 0', () => {
    expect(items(formatMarkdown(report, { perRule: 0 }))).toBe(31);
  });

  // 3,000 problems of 150 rules, each with a long explanation: 1.9 MB listed in full.
  const long: Report = {
    ...report,
    checks: [
      {
        check: 'build',
        status: 'fail',
        problems: Array.from({ length: 3000 }, (_, i) => ({
          ...undefinedRef(i + 1),
          rule: `rule-${i % 150}`,
          detail: `${'A long explanation of what went wrong. '.repeat(12)}(${i})`,
          fix: 'Change the source and build again.',
        })),
      },
      {
        check: 'references',
        status: 'warn',
        problems: [
          {
            rule: 'reference-not-found',
            check: 'references',
            severity: 'warning',
            message: 'Entry `x` was not found',
          },
        ],
      },
    ],
  };

  it('stays under 1 MiB for a 3,000-problem report, and says what it left out', () => {
    const whole = formatMarkdown(long, { perRule: 0, maxBytes: Number.POSITIVE_INFINITY });
    expect(size(whole)).toBeGreaterThan(MiB);
    const md = formatMarkdown(long);
    expect(size(md)).toBeLessThan(900_000);
    expect(size(md)).toBeGreaterThan(800_000);
    const left = Number(/\*\*(\d+) more items not listed:\*\*/.exec(md)?.[1]);
    expect(items(md) + left).toBe(3001);
    expect(md).toContain('<code>overfull check --json</code> lists every item.');
    // Every block that was opened is closed.
    expect(md.split('<details').length).toBe(md.split('</details>').length);
    // The header still counts every problem.
    expect(md).toContain('0 to fix · 3001 to review');
  });

  it('names the full report it was given', () => {
    const md = formatMarkdown(long, { fullReport: 'Every item is in `overfull-report.html`.' });
    expect(md).toContain('Every item is in <code>overfull-report.html</code>.');
  });

  it('counts the "N more" lines it printed as told, not as left out', () => {
    // perRule 2 lists 300 items and counts 2,700 on "N more" lines: all fits.
    const md = formatMarkdown(long, { perRule: 2 });
    expect(items(md)).toBe(301);
    expect(md).toContain('18 more `rule-0` in build');
    expect(md).not.toContain('not listed');
    // A budget for about 100 items: the rest of build, its "N more" lines and
    // references are left out.
    const small = formatMarkdown(long, { perRule: 2, maxBytes: 100_000 });
    const left = Number(/\*\*(\d+) more items not listed:\*\*/.exec(small)?.[1]);
    expect(items(small) + left).toBe(3001);
    expect(small).not.toContain('more `rule-');
  });
});
