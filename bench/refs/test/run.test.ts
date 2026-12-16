import { describe, expect, it } from 'vitest';
import { answers, benchClass, lookupPath, splitBib } from '../run.mjs';

const bib = `% header comment

@article{a1,
  title = {One},
  doi = {10.1/x},
  x-bench = {real},
}

@article{a2,
  title = {Two},
  x-bench = {invented},
}
`;

describe('benchmark runner', () => {
  it('splits a .bib file into entries with their class and lookup path', () => {
    const entries = splitBib(bib);
    expect(entries.map((e: { key: string }) => e.key)).toEqual(['a1', 'a2']);
    expect(entries.map((e: { raw: string }) => benchClass(e.raw))).toEqual(['real', 'invented']);
    expect(entries.map((e: { raw: string }) => lookupPath(e.raw))).toEqual(['identifier', 'title']);
  });

  it('reads one answer per key from a check report; no problem means verified', () => {
    const problem = (rule: string, key: string, status?: string) => ({
      rule,
      data: { key, ...(status ? { status } : {}) },
    });
    const report = {
      checks: [
        {
          check: 'references',
          problems: [
            problem('reference-not-found', 'x', 'not-found'),
            problem('reference-doi-wrong-work', 'y', 'mismatch'),
            problem('reference-ambiguous', 'z', 'verified'),
            problem('reference-duplicate', 'w'),
          ],
        },
      ],
    };
    const got = answers(report);
    expect(got.get('x')).toEqual({ status: 'not-found', wrongWork: false, ambiguous: false });
    expect(got.get('y')).toEqual({ status: 'mismatch', wrongWork: true, ambiguous: false });
    expect(got.get('z')?.ambiguous).toBe(true);
    expect(got.get('q')).toBeUndefined();
  });
});
