import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { applyEdits, type Problem, proposeFixes, unifiedDiff } from '../src/index.js';

const problem = (rule: string, file: string, line: number): Problem => ({
  rule,
  check: 'build',
  severity: 'error',
  message: 'x',
  location: { file, line },
});

const doc = (body: string) =>
  `\\documentclass{article}\n\\begin{document}\n${body}\n\\end{document}\n`;

/** The patched text for one problem on line 3 (the first body line). */
function fixed(rule: string, body: string): string | undefined {
  const src = doc(body);
  const { patches } = proposeFixes([problem(rule, 'main.tex', 3)], () => src);
  const edits = patches.flatMap((p) => p.edits);
  return edits.length ? applyEdits(src, edits) : undefined;
}

describe('fixers reproduce the corpus fixed.tex files', () => {
  for (const [id, rule, line] of [
    ['ampersand-in-text', 'misplaced-alignment-tab', 3],
    ['underscore-in-text', 'missing-dollar', 4],
  ] as const) {
    it(id, () => {
      const dir = new URL(`../../../corpus/${id}/`, import.meta.url);
      const main = readFileSync(new URL('main.tex', dir), 'utf8');
      const want = readFileSync(new URL('fixed.tex', dir), 'utf8');
      const { patches } = proposeFixes([problem(rule, 'main.tex', line)], () => main);
      expect(
        applyEdits(
          main,
          patches.flatMap((p) => p.edits),
        ),
      ).toBe(want);
    });
  }
});

describe('the ampersand fixer', () => {
  it('escapes & in running text, all of them on the line', () => {
    expect(fixed('misplaced-alignment-tab', 'R&D and Q&A')).toBe(doc('R\\&D and Q\\&A'));
  });
  it('leaves an & that is already escaped, in math, in a comment or in a table', () => {
    for (const body of [
      'R\\&D',
      '$a & b$',
      'text % R&D',
      '\\begin{tabular}{ll} a & b \\\\ \\end{tabular}',
      '\\begin{verbatim} a & b \\end{verbatim}',
      '\\verb|a & b|',
      '\\url{http://x.org/?a&b}',
    ])
      expect(fixed('misplaced-alignment-tab', body), body).toBeUndefined();
  });
});

describe('the underscore fixer', () => {
  it('escapes _ in running text and in \\texttt', () => {
    expect(fixed('missing-dollar', 'see output_file.csv and \\texttt{a_b}')).toBe(
      doc('see output\\_file.csv and \\texttt{a\\_b}'),
    );
  });
  it('leaves math, keys, file names, urls, verbatim and macro definitions alone', () => {
    for (const body of [
      '$x_1$',
      '\\(x_1\\)',
      '\\[x_1\\]',
      '\\begin{equation} x_1 \\end{equation}',
      '\\cite{smith_2020} \\label{sec_a} \\ref{sec_a}',
      '\\includegraphics{fig_1.pdf}',
      '\\url{http://x.org/a_b}',
      '\\href{http://x.org/a_b}{link}',
      '\\verb|a_b|',
      '\\newcommand{\\foo}{a_b}',
      'a\\_b',
      '% a_b',
    ])
      expect(fixed('missing-dollar', body), body).toBeUndefined();
  });
  it('does not edit before \\begin{document}', () => {
    const src = '\\title{a_b}\n\\begin{document}\nx\n\\end{document}\n';
    expect(proposeFixes([problem('missing-dollar', 'main.tex', 1)], () => src).patches).toEqual([]);
  });
});

describe('proposeFixes', () => {
  it('reports a rule with no fixer, an unreadable file and a problem without a line', () => {
    const r = proposeFixes(
      [
        problem('undefined-control-sequence', 'main.tex', 3),
        problem('missing-dollar', 'gone.tex', 3),
        { ...problem('missing-dollar', 'main.tex', 3), location: { file: 'refs.bib', line: 2 } },
      ],
      (f) => (f === 'main.tex' ? doc('a_b') : undefined),
    );
    expect(r.patches).toEqual([]);
    expect(r.skipped.map((s) => s.reason)).toEqual([
      'no mechanical fix',
      'the file cannot be read',
      'the problem has no line in a .tex file',
    ]);
  });
  it('gives one patch for the same rule and line reported twice', () => {
    const p = problem('missing-dollar', 'main.tex', 3);
    const r = proposeFixes([p, { ...p }], () => doc('a_b'));
    expect(r.patches).toHaveLength(1);
    expect(r.fixed).toHaveLength(2);
  });
  it('shows a unified diff with context', () => {
    const r = proposeFixes([problem('missing-dollar', 'main.tex', 3)], () => doc('a_b'));
    expect(r.patches[0]?.diff).toBe(
      '--- a/main.tex\n+++ b/main.tex\n@@ -1,4 +1,4 @@\n \\documentclass{article}\n \\begin{document}\n-a_b\n+a\\_b\n \\end{document}\n',
    );
  });
});

describe('applyEdits and unifiedDiff', () => {
  it('refuses an edit whose old text is no longer there, and overlapping edits', () => {
    const e = { file: 'a', start: 0, end: 1, old: 'x', new: 'y' };
    expect(applyEdits('zb', [e])).toBeUndefined();
    expect(applyEdits('xb', [e, { ...e, start: 0 }])).toBeUndefined();
    expect(applyEdits('xb', [e])).toBe('yb');
  });
  it('merges hunks that are close and splits those that are far', () => {
    const a = Array.from({ length: 30 }, (_, k) => `l${k}`);
    const b = [...a];
    b[2] = 'X';
    b[25] = 'Y';
    expect(unifiedDiff('f', a.join('\n'), b.join('\n')).match(/^@@/gm)).toHaveLength(2);
    expect(unifiedDiff('f', 'a', 'a')).toBe('');
  });
});
