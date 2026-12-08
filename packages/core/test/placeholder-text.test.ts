/** placeholder-text: filler left in the sources. */
import { describe, expect, it } from 'vitest';
import { getRule, resolveProfile, venueCheck } from '../src/index.js';

const run = (content: string, profile = 'generic') =>
  venueCheck(resolveProfile(profile), {
    texFiles: [{ path: 'main.tex', content }],
  }).problems.filter((p) => p.rule === 'placeholder-text');

describe('placeholder-text', () => {
  it('is documented', () => {
    expect(getRule('placeholder-text')?.severity).toBe('warning');
  });

  it('reports lorem ipsum with file and line', () => {
    const p = run('\\section{A}\nLorem   Ipsum dolor sit amet.\n');
    expect(p).toHaveLength(1);
    expect(p[0]?.location).toEqual({ file: 'main.tex', line: 2 });
  });

  it('reports \\lipsum and todonotes, under every profile', () => {
    expect(run('\\lipsum[1-2]\n\\todo{cite}\n\\missingfigure{plot}', 'neurips-2026')).toHaveLength(
      3,
    );
    expect(run('\\lipsum[1]')).toHaveLength(1);
  });

  it('ignores comments and look-alike macros', () => {
    expect(run('% Lorem ipsum\n% \\todo{x}\n\\todolist \\lipsumfoo')).toEqual([]);
  });

  it('reports TODO, FIXME and XXX markers but not ordinary words', () => {
    const p = run('Fine.\nTODO: cite this.\nSee FIXME and XXX.\n\\TODO{x}\n');
    expect(p.map((h) => h.location?.line).sort()).toEqual([2, 3, 3, 4]);
    expect(run('todo list, Todo, XXXX, MYTODO, \\todolist, % TODO')).toEqual([]);
  });

  it('keeps a generic profile without other rules "not checked" when clean', () => {
    const r = venueCheck(resolveProfile('generic'), {
      texFiles: [{ path: 'main.tex', content: 'Hello' }],
    });
    expect(r.status).toBe('skipped');
  });
});
