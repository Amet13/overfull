import { existsSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { docsBlock } from '../docs.mjs';
import { confidenceOf, labelOf, reasonOf, score, toMarkdown, toPredictions } from '../score.mjs';

const item = (
  label: string,
  predicted: string,
  extra: Partial<{ type: string; tier: number; reason: string }> = {},
) => ({
  key: `k${Math.random()}`,
  label,
  predicted,
  type: null,
  tier: null,
  reason: 'x',
  ...extra,
});

describe('HALLMARK labels from Overfull answers', () => {
  it('flags what the check reports as wrong, and leaves undecided entries uncertain', () => {
    expect(labelOf({ status: 'not-found' })).toBe('HALLUCINATED');
    expect(labelOf({ status: 'mismatch' })).toBe('HALLUCINATED');
    expect(labelOf({ status: 'unverifiable', wrongWork: { doi: 'x' } })).toBe('HALLUCINATED');
    expect(labelOf({ status: 'unverifiable', ambiguous: true })).toBe('HALLUCINATED');
    expect(labelOf({ status: 'verified' })).toBe('VALID');
    expect(labelOf({ status: 'error' })).toBe('UNCERTAIN');
    expect(labelOf({ status: 'unverifiable' })).toBe('UNCERTAIN');
  });

  it('ranks a wrong DOI above a mismatch above an ambiguous title', () => {
    const c = (r: object) => confidenceOf(r);
    expect(c({ status: 'mismatch', wrongWork: {} })).toBeGreaterThan(c({ status: 'mismatch' }));
    expect(c({ status: 'mismatch' })).toBeGreaterThan(c({ status: 'x', ambiguous: true }));
    expect(reasonOf({ status: 'not-found', wrongWork: {} })).toBe('wrong-work');
    expect(reasonOf({ status: 'error' })).toBe('error');
  });
});

describe('HALLMARK scoring', () => {
  const items = [
    item('HALLUCINATED', 'HALLUCINATED', { type: 'fabricated_doi', tier: 1 }),
    item('HALLUCINATED', 'UNCERTAIN', { type: 'fabricated_doi', tier: 1 }),
    item('HALLUCINATED', 'HALLUCINATED', { type: 'wrong_venue', tier: 2 }),
    item('HALLUCINATED', 'VALID', { type: 'near_miss_title', tier: 3 }),
    item('VALID', 'VALID'),
    item('VALID', 'VALID'),
    item('VALID', 'UNCERTAIN'),
    item('VALID', 'HALLUCINATED'),
  ];

  it('counts UNCERTAIN as VALID, per tier and per type', () => {
    const m = score(items);
    expect(m.detectionRate).toMatchObject({ k: 2, n: 4, rate: 0.5 });
    expect(m.falsePositiveRate).toMatchObject({ k: 1, n: 4, rate: 0.25 });
    expect(m.uncertainOnValid).toMatchObject({ k: 1, n: 4 });
    expect(m.tier1).toMatchObject({ k: 1, n: 2 });
    expect(m.tier2).toMatchObject({ k: 1, n: 1 });
    expect(m.tier3).toMatchObject({ k: 0, n: 1 });
    expect(m.byType.fabricated_doi).toMatchObject({ tier: 1, k: 1, n: 2 });
    expect(m.precision).toBeCloseTo(2 / 3);
    expect(m.f1).toBeCloseTo((2 * (2 / 3) * 0.5) / (2 / 3 + 0.5));
  });

  it('rejects labels it does not know', () => {
    expect(() => score([item('MAYBE', 'VALID')])).toThrow(/unknown label/);
    expect(() => score([item('VALID', 'MAYBE')])).toThrow(/unknown prediction/);
  });
});

describe('HALLMARK predictions', () => {
  it("writes one line per entry in HALLMARK's format", () => {
    const text = toPredictions({
      entries: [
        {
          key: 'a1',
          predicted: 'HALLUCINATED',
          confidence: 0.9,
          reason: 'not-found',
          detail: 'Not found in CrossRef',
          source: 'crossref',
          seconds: 1.5,
        },
        {
          key: 'b2',
          predicted: 'UNCERTAIN',
          confidence: 0.5,
          reason: 'lookup-failed',
          seconds: null,
        },
      ],
    });
    expect(text.endsWith('\n')).toBe(true);
    expect(
      text
        .trimEnd()
        .split('\n')
        .map((l) => JSON.parse(l)),
    ).toEqual([
      {
        bibtex_key: 'a1',
        label: 'HALLUCINATED',
        confidence: 0.9,
        reason: 'Not found in CrossRef',
        api_sources_queried: ['crossref'],
        wall_clock_seconds: 1.5,
      },
      { bibtex_key: 'b2', label: 'UNCERTAIN', confidence: 0.5, reason: 'lookup-failed' },
    ]);
  });
});

describe('the accuracy page', () => {
  const results = new URL('../results.json', import.meta.url);
  it.skipIf(!existsSync(results))('shows the table of the committed run', () => {
    const r = JSON.parse(readFileSync(results, 'utf8'));
    expect(r.partial).toBe(false);
    const page = readFileSync(new URL('../../../docs/guide/accuracy.md', import.meta.url), 'utf8');
    expect(docsBlock(page)).toBe(toMarkdown(r).trim());
  });
});
