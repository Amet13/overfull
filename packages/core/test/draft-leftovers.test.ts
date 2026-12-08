/** draft-leftovers: draft watermark and line numbers left in the sources. */
import { describe, expect, it } from 'vitest';
import { getRule, resolveProfile, venueCheck } from '../src/index.js';

const run = (content: string, profile = 'generic') =>
  venueCheck(resolveProfile(profile), {
    texFiles: [{ path: 'main.tex', content }],
  }).problems.filter((p) => p.rule === 'draft-leftovers');

describe('draft-leftovers', () => {
  it('is documented', () => {
    expect(getRule('draft-leftovers')?.severity).toBe('warning');
  });

  it('reports a draft watermark with file and line under any profile', () => {
    const p = run('\\usepackage[first]{draftwatermark}\n\\SetWatermarkText{DRAFT}\n');
    expect(p.map((h) => h.location)).toEqual([
      { file: 'main.tex', line: 1 },
      { file: 'main.tex', line: 2 },
    ]);
  });

  it('reports lineno only under an arXiv profile', () => {
    const src = '\\usepackage{lineno}\n\\linenumbers\n';
    expect(run(src, 'generic')).toEqual([]);
    expect(run(src, 'arxiv')).toHaveLength(2);
  });

  it('ignores comments and look-alikes', () => {
    expect(run('% \\usepackage{draftwatermark}\n\\usepackage{watermarkx}\n', 'arxiv')).toEqual([]);
  });
});
