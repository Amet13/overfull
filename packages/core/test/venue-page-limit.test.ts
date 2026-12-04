import { describe, expect, it } from 'vitest';
import type { PdfFacts } from '../src/pdf/index.js';
import { resolveProfile, venueCheck } from '../src/venue/index.js';
import { LINEAR_BUDGET_MS, timed } from './linear-time.js';

const profile = resolveProfile({
  extends: 'paper',
  pageLimit: { max: 8, endLabel: 'overfull:main-end' },
});
const facts = {
  pageCount: 5,
  pages: [],
  info: {},
  xmp: {},
  tagged: true,
  hasStructTree: true,
  figures: [],
} as PdfFacts;
const rules = (ctx: Parameters<typeof venueCheck>[1]) =>
  venueCheck(profile, ctx)
    .problems.map((p) => p.rule)
    .filter((r) => r.startsWith('page-limit'));

describe('page limit with an end label', () => {
  it('with no PDF reports only page-limit-unchecked', () => {
    expect(rules({ texFiles: [{ path: 'main.tex', content: 'x' }] })).toEqual([
      'page-limit-unchecked',
    ]);
    expect(rules({ aux: '\\newlabel{other}{{1}{1}}' })).toEqual(['page-limit-unchecked']);
  });

  it('with a PDF but no label reports page-limit-label-missing', () => {
    expect(rules({ facts, aux: '' })).toEqual(['page-limit-label-missing']);
  });
});

/**
 * Without `\label{overfull:main-end}` the check used to count every page, so a NeurIPS
 * paper of 9 pages plus references and appendix failed its 9-page limit. It now finds
 * where the main text ends: a References or Bibliography heading in the PDF text, or a
 * References or appendix entry in the .aux table of contents.
 */
describe('page limit without the end label', () => {
  const neurips = resolveProfile({
    extends: 'paper',
    pageLimit: { max: 9, endLabel: 'overfull:main-end' },
  });
  const pdf = (texts: string[]): PdfFacts => ({
    ...facts,
    pageCount: texts.length,
    pages: texts.map((text, i) => ({ number: i + 1, text, widthMm: 216, heightMm: 279 })),
  });
  const body = (from: number, count: number) =>
    Array.from({ length: count }, (_, i) => `Body text on page ${from + i}.\n${from + i}`);
  const problemsOf = (ctx: Parameters<typeof venueCheck>[1]) =>
    venueCheck(neurips, ctx).problems.filter((p) => p.rule.startsWith('page-limit'));

  it('9 pages, then references at the top of page 10 and an appendix: within the limit', () => {
    const texts = [
      ...body(1, 9),
      'References\n[1] A. Author. A title. 2020.\n10',
      ...body(11, 3),
      ...body(14, 3),
    ];
    const found = problemsOf({ facts: pdf(texts), aux: '\\relax' });
    expect(found.map((p) => [p.rule, p.severity])).toEqual([
      ['page-limit-label-missing', 'warning'],
    ]);
    expect(found[0]?.message).toContain('counted 9 pages of main text');
    expect(found[0]?.message).toContain('“References” on page 10');
    expect(venueCheck(neurips, { facts: pdf(texts), aux: '\\relax' }).summary).toContain(
      'main text 9 pages, limit 9 (16 in total)',
    );
  });

  it('references in the middle of page 11: the main text is 11 pages, an error on page 11', () => {
    const texts = [
      ...body(1, 10),
      'The conclusion ends here.\nReferences\n[1] A. Author. A title. 2020.\n11',
      ...body(12, 4),
    ];
    const exceeded = problemsOf({ facts: pdf(texts), aux: '\\relax' }).find(
      (p) => p.rule === 'page-limit-exceeded',
    );
    expect(exceeded).toMatchObject({
      severity: 'error',
      location: { page: 11 },
      data: { pages: 11, max: 9 },
    });
    expect(exceeded?.message).toBe('The main text is 11 pages; the limit is 9 (15 pages in total)');
    expect(exceeded?.detail).toContain('No `\\label{overfull:main-end}`');
  });

  it('a running head above the heading does not count as main text', () => {
    const head = 'Under review as a conference paper';
    const texts = [...body(1, 9), 'References\n[1] A.\n10', ...body(11, 4)].map(
      (t) => `${head}\n${t}`,
    );
    const found = problemsOf({ facts: pdf(texts), aux: '\\relax' });
    expect(found.map((p) => p.rule)).toEqual(['page-limit-label-missing']);
  });

  it('an appendix entry in the .aux table of contents ends the main text', () => {
    const toc =
      '\\@writefile{toc}{\\contentsline {section}{\\numberline {A}Proofs}{10}{appendix.A}{}}';
    const texts = [...body(1, 9), 'A Proofs\nProof of the theorem.\n10', ...body(11, 4)];
    const found = problemsOf({ facts: pdf(texts), aux: `\\relax\n${toc}\n` });
    expect(found.map((p) => p.rule)).toEqual(['page-limit-label-missing']);
    expect(found[0]?.message).toContain('“Proofs” on page 10');
  });

  it('nothing tells where the main text ends: a warning, not an error over all pages', () => {
    const found = problemsOf({ facts: pdf(body(1, 16)), aux: '\\relax' });
    expect(found.map((p) => [p.rule, p.severity])).toEqual([
      ['page-limit-label-missing', 'warning'],
    ]);
    expect(found[0]?.message).toContain('could not tell where the main text ends');
    expect(found[0]?.message).toContain('16 pages in total');
  });

  it('stays linear on crafted page text and table of contents', () => {
    const numbers = `${'1 '.repeat(100_000)}x`;
    const appendix = `Appendix A: ${'1 '.repeat(100_000)}x`;
    const toc = '\\@writefile{toc}{\\contentsline {section}{'.repeat(20_000);
    for (const text of [numbers, appendix]) {
      expect(timed(() => problemsOf({ facts: pdf(['x', text]), aux: toc }))).toBeLessThan(
        LINEAR_BUDGET_MS,
      );
    }
  });

  it('a venue that counts every page still fails on the total', () => {
    const allPages = resolveProfile({ extends: 'paper', pageLimit: { max: 9 } });
    const r = venueCheck(allPages, { facts: pdf(body(1, 12)) });
    expect(r.problems.find((p) => p.rule === 'page-limit-exceeded')?.severity).toBe('error');
  });
});
