/** The venue a project points to, from its sources and file names (`guessVenue`). */
import { describe, expect, it } from 'vitest';
import { documentClassName, guessVenue } from '../src/venue/index.js';

describe('documentClassName', () => {
  it('reads the class with or without options', () => {
    expect(documentClassName('\\documentclass[11pt,a4paper]{report}\n')).toBe('report');
    expect(documentClassName('\\documentclass{ article }')).toBe('article');
    expect(documentClassName('no class here')).toBeNull();
  });
});

describe('guessVenue', () => {
  it('finds a venue from \\usepackage, a file name or the class', () => {
    const iclr = '\\documentclass{article}\n\\usepackage[final]{times,iclr2027_conference}\n';
    expect(guessVenue({ sources: iclr, documentClass: 'article' })).toMatchObject({
      profile: 'iclr-2027',
      styleFiles: ['iclr2027_conference.sty'],
    });
    expect(guessVenue({ sources: '', fileNames: ['paper/iclr2027_conference.sty'] }).profile).toBe(
      'iclr-2027',
    );
  });

  it('says so when style files match several venues', () => {
    const lookup = (f: string) => (f === 'shared.sty' ? ['a-2027', 'b-2027'] : []);
    const g = guessVenue({ sources: '\\usepackage{shared}' }, lookup);
    expect(g.profile).toBe('generic');
    expect(g.how).toMatch(/several venues \(a-2027, b-2027\)/);
  });

  it('takes a chaptered report as a thesis, else generic', () => {
    expect(guessVenue({ sources: '\\chapter{One}', documentClass: 'report' }).profile).toBe(
      'thesis',
    );
    expect(guessVenue({ sources: '', documentClass: 'report' }).profile).toBe('generic');
    expect(guessVenue({ sources: '', documentClass: 'mythesis' }).profile).toBe('thesis');
  });

  it('reads long runs of unclosed commands in linear time', () => {
    const start = performance.now();
    documentClassName('\\documentclass['.repeat(50_000));
    documentClassName('\\documentclass{{'.repeat(50_000));
    guessVenue({ sources: '\\usepackage['.repeat(50_000) });
    guessVenue({ sources: '\\usepackage{{'.repeat(50_000) });
    expect(performance.now() - start).toBeLessThan(1000);
  });
});
