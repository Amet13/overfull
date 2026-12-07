import { execFileSync } from 'node:child_process';
import { describe, expect, it } from 'vitest';
import { score } from '../score.mjs';

describe('rule scoring', () => {
  const rules = ['a', 'b', 'c'];
  it('counts hits, misses and false positives per rule', () => {
    const r = score(
      [
        { id: 'one', expect: ['a'], fired: ['a'] },
        { id: 'two', expect: ['b'], fired: ['a'] },
        { id: 'clean', expect: [], fired: [] },
      ],
      rules,
    );
    expect(r.exactCases.k).toBe(2);
    expect(r.misses).toEqual(['two']);
    expect(r.recall).toMatchObject({ k: 1, n: 2 });
    expect(r.precision).toMatchObject({ k: 1, n: 2 });
    expect(r.cleanCases).toEqual({ cases: 1, withFalsePositive: 0 });
    expect(r.coverage.without).toEqual(['c']);
    expect(r.perRule.find((e) => e.rule === 'a')).toMatchObject({ falsePositive: 1 });
  });

  it('flags a false alarm on a clean document', () => {
    const r = score([{ id: 'clean', expect: [], fired: ['a'] }], rules);
    expect(r.cleanCases.withFalsePositive).toBe(1);
  });
});

describe('committed numbers', () => {
  it('results.json and docs/guide/accuracy.md match the corpus logs', () => {
    expect(() =>
      execFileSync('node', ['bench/rules/run.mjs', '--check'], { stdio: 'pipe' }),
    ).not.toThrow();
  });
});
