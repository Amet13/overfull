/** anonymity-pdf-path: user names in paths inside the PDF. */
import { describe, expect, it } from 'vitest';
import type { PdfFacts } from '../src/index.js';
import { getRule, resolveProfile, venueCheck } from '../src/index.js';

const facts = (info: PdfFacts['info'] = {}, text = ''): PdfFacts => ({
  pageCount: 1,
  pages: [{ number: 1, text, width: 612, height: 792 }] as PdfFacts['pages'],
  info,
  xmp: {},
  tagged: false,
  hasStructTree: false,
  figures: [],
});
const run = (f: PdfFacts) =>
  venueCheck(resolveProfile('double-blind'), { facts: f }).problems.filter(
    (p) => p.rule === 'anonymity-pdf-path',
  );

describe('anonymity-pdf-path', () => {
  it('is documented', () => {
    expect(getRule('anonymity-pdf-path')?.severity).toBe('warning');
  });
  it('reports a Linux home path in metadata', () => {
    const p = run(facts({ title: '/home/jsmith/papers/x.dvi' }));
    expect(p).toHaveLength(1);
    expect(p[0]?.data).toEqual({ field: 'Title', user: 'jsmith' });
  });
  it('reports macOS and Windows paths in page text with the page', () => {
    const p = run(facts({}, 'see C:\\Users\\Ana Lopez\\fig.png and /Users/bob/x'));
    expect(p).toHaveLength(1);
    expect(p[0]?.location).toEqual({ page: 1 });
    expect(p[0]?.data).toMatchObject({ user: 'Ana Lopez' });
  });
  it('ignores system accounts and plain text', () => {
    expect(run(facts({ producer: '/home/runner/work/x' }, '/Users/Shared/ and /usr/home'))).toEqual(
      [],
    );
  });
});
