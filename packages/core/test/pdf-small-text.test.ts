import { describe, expect, it } from 'vitest';
import { getRule, type PdfFacts, smallTextProblems } from '../src/index.js';

const page = (number: number, sizes: number[]) => ({
  number,
  text: '',
  widthMm: 210,
  heightMm: 297,
  ...(sizes.length
    ? { smallText: sizes.map((sizePt) => ({ sizePt, text: `label${sizePt}` })) }
    : {}),
});

const facts = (pages: ReturnType<typeof page>[]): PdfFacts => ({
  pageCount: pages.length,
  pages,
  info: {},
  xmp: {},
  tagged: false,
  hasStructTree: false,
  figures: [],
});

describe('smallTextProblems', () => {
  it('is silent without small text', () => {
    expect(smallTextProblems(facts([page(1, [])]))).toEqual([]);
  });
  it('ignores a couple of script-level items', () => {
    expect(smallTextProblems(facts([page(1, [4.2, 4.5])]))).toEqual([]);
  });
  it('ignores 5 to 7 pt text with the default threshold', () => {
    expect(smallTextProblems(facts([page(1, [5, 6, 6.5, 6.9])]))).toEqual([]);
  });
  it('reports the smallest item and its page', () => {
    const p = smallTextProblems(facts([page(1, [6]), page(3, [3.8, 4.1, 4.9])]));
    expect(p).toHaveLength(1);
    expect(p[0]?.rule).toBe('figure-text-too-small');
    expect(p[0]?.location).toEqual({ page: 3 });
    expect(p[0]?.message).toContain('3 text items below 5 pt');
    expect(p[0]?.message).toContain('3.8 pt');
  });
  it('honours a custom threshold', () => {
    const f = facts([page(2, [5.5, 5.8, 5.9])]);
    expect(smallTextProblems(f)).toEqual([]);
    expect(smallTextProblems(f, 6)).toHaveLength(1);
  });
  it('is a registered rule with an explanation', () => {
    expect(getRule('figure-text-too-small')?.fix).toContain('figsize');
  });
});
