/** One product description (issue 129): "Preflight for the paper you already have." */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const read = (f: string) => readFileSync(new URL(`../../${f}`, import.meta.url), 'utf8');
const TAGLINE = /preflight for the paper you already have/i;
const PAIR = 'Before you submit: overfull. After they read it:';

describe('product description', () => {
  it('README, landing page and plugin manifests use the same description', () => {
    for (const f of [
      'README.md',
      'site/src/pages/index.astro',
      'site/scripts/og.html',
      '.claude-plugin/plugin.json',
      '.claude-plugin/marketplace.json',
      'gemini-extension.json',
    ])
      expect(read(f), f).toMatch(TAGLINE);
  });

  it('the old tagline is gone and the pair line is where the tagline is', () => {
    for (const f of ['README.md', 'site/src/pages/index.astro', 'site/src/layouts/Base.astro'])
      expect(read(f), f).not.toMatch(/the check you run before you submit/i);
    expect(read('README.md')).toContain(PAIR);
    expect(read('site/src/layouts/Base.astro')).toContain(PAIR);
  });
});
