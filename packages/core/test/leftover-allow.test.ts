/** venue.leftoversAllow: kept-on-purpose macros and words are not reported. */
import { describe, expect, it } from 'vitest';
import { resolveProfile, venueCheck } from '../src/index.js';

const run = (content: string, leftoversAllow?: string[]) =>
  venueCheck(
    resolveProfile({ extends: 'generic', ...(leftoversAllow ? { leftoversAllow } : {}) }),
    {
      texFiles: [{ path: 'main.tex', content }],
    },
  ).problems.filter((p) =>
    ['placeholder-text', 'leftover-color', 'draft-leftovers'].includes(p.rule),
  );

const SRC = '\\todo{a}\nXXX here\n\\textcolor{red}{x}\n\\hl{y}\n\\SetWatermarkText{DRAFT}\n';

describe('leftoversAllow', () => {
  it('reports everything without a list', () => {
    expect(run(SRC)).toHaveLength(5);
  });

  it('skips allowed macros and words only', () => {
    const rest = run(SRC, ['\\todo', 'XXX', '\\hl']);
    expect(rest.map((p) => p.rule).sort()).toEqual(['draft-leftovers', 'leftover-color']);
  });

  it('is case-sensitive and does not match part of a longer name', () => {
    expect(run('xxx\nXXX\n', ['xxx'])).toHaveLength(1);
    expect(run('\\todonotes{a}\n\\todo{b}\n', ['\\todonote'])).toHaveLength(1);
  });

  it('an allowed color name keeps that color', () => {
    expect(run('\\textcolor{red}{x}\n\\textcolor{blue}{y}\n', ['red'])).toHaveLength(1);
  });
});
