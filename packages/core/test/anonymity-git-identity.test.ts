/** anonymity-git-identity: git user name and remote owner in the PDF. */
import { describe, expect, it } from 'vitest';
import type { PdfFacts, VenueContext } from '../src/index.js';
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
const run = (f: PdfFacts, extra: Partial<VenueContext> = {}) =>
  venueCheck(resolveProfile('double-blind'), { facts: f, ...extra }).problems.filter(
    (p) => p.rule === 'anonymity-git-identity',
  );

describe('anonymity-git-identity', () => {
  it('is documented', () => {
    expect(getRule('anonymity-git-identity')?.severity).toBe('error');
  });
  it('reports the git user name in page text, ignoring case and spacing', () => {
    const p = run(facts({}, 'Thanks to jane   DOE for the data.'), { gitUserNames: ['Jane Doe'] });
    expect(p).toHaveLength(1);
    expect(p[0]?.location).toEqual({ page: 1 });
    expect(p[0]?.data).toMatchObject({ name: 'Jane Doe', source: 'git user name' });
  });
  it('reports the remote owner in metadata', () => {
    const p = run(facts({ keywords: 'code by doe-lab' }), { repoOwners: ['doe-lab'] });
    expect(p).toHaveLength(1);
    expect(p[0]?.data).toMatchObject({ field: 'Keywords', source: 'git remote owner' });
  });
  it('leaves URLs and e-mail addresses to anonymity-link', () => {
    expect(
      run(facts({}, 'see github.com/doe-lab/x or me@doe-lab.org'), { repoOwners: ['doe-lab'] }),
    ).toEqual([]);
  });
  it('ignores single-word user names, short owners and partial words', () => {
    expect(
      run(facts({}, 'Janet Doeman wrote jd things'), {
        gitUserNames: ['Jane', 'Jane Doe'],
        repoOwners: ['jd'],
      }),
    ).toEqual([]);
  });
  it('reports nothing without git identities', () => {
    expect(run(facts({}, 'Jane Doe'))).toEqual([]);
  });
});
