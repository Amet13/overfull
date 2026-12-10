/** anonymity-pdfauthor-source and anonymity-figure-filename: leaks visible in the sources. */
import { describe, expect, it } from 'vitest';
import { getRule, resolveProfile, venueCheck } from '../src/index.js';

const run = (tex: string, rule: string) =>
  venueCheck(resolveProfile('double-blind'), {
    texFiles: [{ path: 'main.tex', content: tex }],
    main: 'main.tex',
  }).problems.filter((p) => p.rule === rule);

describe('anonymity-pdfauthor-source', () => {
  it('is documented', () => {
    expect(getRule('anonymity-pdfauthor-source')?.severity).toBe('error');
    expect(getRule('anonymity-figure-filename')?.severity).toBe('warning');
  });
  it('reports a name in \\hypersetup', () => {
    const p = run('\\hypersetup{pdfauthor={Jane Smith}}', 'anonymity-pdfauthor-source');
    expect(p).toHaveLength(1);
    expect(p[0]?.location).toEqual({ file: 'main.tex', line: 1 });
  });
  it('follows a macro, hyperref options and \\pdfinfo', () => {
    const tex = [
      '\\newcommand{\\me}{Jane Smith}',
      '\\usepackage[pdfauthor=\\me]{hyperref}',
      '\\pdfinfo{/Author (Raj Patel)}',
    ].join('\n');
    expect(run(tex, 'anonymity-pdfauthor-source')).toHaveLength(2);
  });
  it('accepts Anonymous, unknown macros and commented lines', () => {
    const tex = [
      '\\hypersetup{pdfauthor={Anonymous}}',
      '\\hypersetup{pdfauthor=\\unknownmacro}',
      '% \\hypersetup{pdfauthor={Jane Smith}}',
    ].join('\n');
    expect(run(tex, 'anonymity-pdfauthor-source')).toEqual([]);
  });
});

describe('anonymity-figure-filename', () => {
  const author = '\\author{Jane Smith \\And Raj Patel}\n';
  it('reports a file name with an author name part', () => {
    const p = run(`${author}\\includegraphics{figs/Smith_fig2.pdf}`, 'anonymity-figure-filename');
    expect(p).toHaveLength(1);
    expect(p[0]?.data).toEqual({ name: 'smith' });
  });
  it('splits camelCase and ignores short parts and neutral names', () => {
    const tex = `${author}\\includegraphics{patelAblation.png}\n\\includegraphics{raj.png}\n\\includegraphics{fig_scaling.pdf}`;
    expect(run(tex, 'anonymity-figure-filename')).toHaveLength(1);
  });
  it('does nothing without author names', () => {
    expect(
      run('\\author{Anonymous}\\includegraphics{smith.png}', 'anonymity-figure-filename'),
    ).toEqual([]);
  });
});
