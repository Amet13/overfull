import { existsSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { docsBlock } from '../docs.mjs';
import {
  confidenceOf,
  labelOf,
  outages,
  reasonOf,
  score,
  toMarkdown,
  toPredictions,
} from '../score.mjs';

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

describe('when a run is partial', () => {
  const host = (h: string, requests: number, failures: number, failedEntries: number) => ({
    host: h,
    requests,
    failures,
    failedEntries,
  });

  it('an index that left many entries without an answer is an outage', () => {
    const sources = [host('api.crossref.org', 600, 600, 590), host('sparql.dblp.org', 900, 0, 0)];
    expect(outages(sources, 1119)).toEqual(['api.crossref.org']);
  });

  // A run on 2026-12-05: arXiv failed its first two requests, the client took it out for
  // the rest of the run, and every later arXiv lookup was skipped without a request.
  it('counts the entries a host was skipped for, not only its requests', () => {
    expect(outages([host('export.arxiv.org', 2, 2, 150)], 1119)).toEqual(['export.arxiv.org']);
    // Out from halfway, after answering at first: still an outage.
    expect(outages([host('export.arxiv.org', 120, 2, 300)], 1119)).toEqual(['export.arxiv.org']);
  });

  it('a host that left at most 1% of the entries unanswered is not', () => {
    const s2 = (n: number) => [host('api.semanticscholar.org', 2 * n, 2 * n, n)];
    expect(outages(s2(2), 1119)).toEqual([]);
    expect(outages(s2(11), 1119)).toEqual([]);
    expect(outages(s2(12), 1119)).toEqual(['api.semanticscholar.org']);
    expect(outages([host('doi.org', 405, 6, 6)], 1119)).toEqual([]);
  });

  it("does not count dblp's walled search API while its SPARQL endpoint answered", () => {
    const walled = host('dblp.org', 1, 1, 600);
    expect(outages([walled, host('sparql.dblp.org', 900, 0, 0)], 1119)).toEqual([]);
    expect(outages([walled], 1119)).toEqual(['dblp.org']);
  });

  it('reads results without per-entry counts as before: a host that failed every request', () => {
    const old = [
      { host: 'api.crossref.org', requests: 3, failures: 3 },
      { host: 'doi.org', requests: 3, failures: 1 },
    ];
    expect(outages(old, 1119)).toEqual(['api.crossref.org']);
  });

  it('names the hosts that left a few entries unanswered in the table caption', () => {
    const items = [
      { key: 'a', label: 'VALID', predicted: 'VALID', type: null, tier: null, reason: 'verified' },
    ];
    const run = {
      overfullVersion: '4.1.0',
      date: '2026-12-05T00:00:00Z',
      dataset: { version: 'v1.2', split: 'dev_public', valid: 501, hallucinated: 618 },
      partial: false,
      sources: [
        host('sparql.dblp.org', 1083, 0, 0),
        host('api.semanticscholar.org', 4, 4, 2),
        host('doi.org', 405, 1, 1),
        host('dblp.org', 1, 1, 1),
      ],
      metrics: score(items),
    };
    const caption = toMarkdown(run).split('\n')[0];
    expect(caption).toContain(
      '; api.semanticscholar.org did not answer for 2 entries, doi.org did not answer for 1 entry.',
    );
    expect(caption).not.toContain('partial');
    const outage = {
      ...run,
      partial: true,
      outages: ['export.arxiv.org'],
      sources: [...run.sources, host('export.arxiv.org', 2, 2, 150)],
    };
    expect(toMarkdown(outage).split('\n')[0]).toContain(
      '**partial run: export.arxiv.org did not answer for 150 entries; do not publish**',
    );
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
