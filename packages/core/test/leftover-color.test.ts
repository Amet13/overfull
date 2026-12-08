/** leftover-color: colored or highlighted change text left in the sources. */
import { describe, expect, it } from 'vitest';
import { getRule, resolveProfile, venueCheck } from '../src/index.js';

const run = (content: string, profile = 'generic') =>
  venueCheck(resolveProfile(profile), {
    texFiles: [{ path: 'main.tex', content }],
  }).problems.filter((p) => p.rule === 'leftover-color');

describe('leftover-color', () => {
  it('is documented', () => {
    expect(getRule('leftover-color')?.severity).toBe('warning');
  });

  it('reports primary-color text with file and line', () => {
    const p = run('A\n\\textcolor{red}{new text}\n{\\color{blue} more}\n');
    expect(p.map((h) => h.location)).toEqual([
      { file: 'main.tex', line: 2 },
      { file: 'main.tex', line: 3 },
    ]);
  });

  it('reports soul and changes markup under every profile', () => {
    expect(
      run('\\hl{x} \\st{y}\n\\added[id=AB]{z}\n\\replaced{a}{b}', 'neurips-2026'),
    ).toHaveLength(4);
  });

  it('ignores comments, named colors and look-alike macros', () => {
    expect(
      run(
        '% \\textcolor{red}{x}\n\\textcolor{myaccent}{x}\n\\color{gray}\n\\hline \\stretch \\added',
      ),
    ).toEqual([]);
  });
});
