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

  it('does not report the definition of a silenced \\todo, only its uses', () => {
    expect(run('\\newcommand{\\todo}[1]{}\n\\renewcommand*{\\todo}[1]{}\n\\def\\todo#1{}')).toEqual(
      [],
    );
    expect(run('\\newcommand{\\todo}[1]{}\n\\todo{cite}')).toHaveLength(1);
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

  describe('PDF pages', () => {
    const page = (number: number, text: string) => ({
      number,
      text,
      widthMm: 210,
      heightMm: 297,
    });
    const withPdf = (texts: string[], content?: string) =>
      venueCheck(resolveProfile('generic'), {
        ...(content === undefined ? {} : { texFiles: [{ path: 'main.tex', content }] }),
        facts: {
          pageCount: texts.length,
          pages: texts.map((t, i) => page(i + 1, t)),
          info: {},
          xmp: {},
          tagged: false,
          hasStructTree: false,
          figures: [],
        },
      }).problems.filter((p) => p.rule === 'placeholder-text');

    it('names the PDF page where filler shows when the sources do not have it', () => {
      const p = withPdf(['Intro text', 'Lorem ipsum dolor', 'TODO: cite'], 'section{A}\n');
      expect(p.map((h) => h.location)).toEqual([{ page: 2 }, { page: 3 }]);
      expect(p[0]?.message).toContain('page 2');
    });

    it('reports filler from a PDF alone', () => {
      expect(withPdf(['Lorem ipsum'])).toHaveLength(1);
    });

    it('leaves a marker the sources already explain with its file and line', () => {
      const p = withPdf(['TODO fix'], 'TODO fix\n');
      expect(p.map((h) => h.location)).toEqual([{ file: 'main.tex', line: 1 }]);
    });

    it('does not flag lowercase words or clean pages', () => {
      expect(withPdf(['a todo list', 'all good'])).toEqual([]);
    });
  });
});

describe('placeholder-text and code listings', () => {
  const run = (content: string) =>
    venueCheck(resolveProfile('generic'), {
      texFiles: [{ path: 'main.tex', content }],
    }).problems.filter((p) => p.rule === 'placeholder-text' || p.rule === 'leftover-color');

  it('ignores markers inside verbatim, lstlisting, minted and comment bodies', () => {
    const src = [
      '\\begin{minted}{python}',
      '# TODO: tune',
      '\\end{minted}',
      '\\begin{lstlisting}',
      '\\textcolor{red}{x} XXX',
      '\\end{lstlisting}',
      '\\begin{comment}',
      '\\todo{old}',
      '\\end{comment}',
      'TODO outside',
    ].join('\n');
    expect(run(src).map((p) => p.location?.line)).toEqual([10]);
  });
});
