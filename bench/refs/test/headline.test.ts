/** README.md and the landing page show the same benchmark numbers as results.json. */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { benchHeadline } from '../../../site/src/lib/results';
import { END, headline, loadResults, readmeBlock, START, withBlock } from '../headline.mjs';

const readme = readFileSync(new URL('../../../README.md', import.meta.url), 'utf8');
const results = loadResults();

describe('benchmark headline', () => {
  it('README.md carries the block generated from results.json', () => {
    expect(readme).toContain(START);
    expect(readme).toContain(END);
    expect(
      withBlock(readme, readmeBlock(results)),
      'run: node bench/refs/headline.mjs --write',
    ).toBe(readme);
  });

  it('a changed results.json without the regenerated text is caught', () => {
    const changed = structuredClone(results);
    changed.date = '2099-01-01T00:00:00Z';
    expect(withBlock(readme, readmeBlock(changed))).not.toBe(readme);
  });

  it('the landing page shows the same numbers and date', () => {
    const h = headline(results);
    expect(h).not.toBeNull();
    expect(benchHeadline()).toEqual({
      date: h.date,
      falseNotFound: h.falseNotFound.text,
      detected: h.detected.text,
    });
  });

  it('a partial or replayed run is never published', () => {
    expect(headline({ ...results, partial: true })).toBeNull();
    expect(headline({ ...results, mode: 'replay' })).toBeNull();
    expect(readmeBlock(null)).toContain('No measured run has been published yet.');
  });
});
