import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { PdfFacts } from '../src/pdf/index.js';
import {
  builtinProfiles,
  detectEngine,
  parseAuxLabels,
  resolveProfile,
  type TexFile,
  venueCheck,
  venueRules,
} from '../src/venue/index.js';
import { LINEAR_BUDGET_MS, timed } from './linear-time.js';

const aux = readFileSync(new URL('./fixtures/venue/paper.aux', import.meta.url), 'utf8');

function facts(pageCount: number, extra: Partial<PdfFacts> = {}): PdfFacts {
  return {
    pageCount,
    pages: Array.from({ length: pageCount }, (_, i) => ({
      number: i + 1,
      text: '',
      widthMm: 210,
      heightMm: 297,
    })),
    info: {},
    xmp: {},
    tagged: true,
    hasStructTree: true,
    figures: [],
    ...extra,
  };
}

const tex = (content: string, path = 'main.tex'): TexFile => ({ path, content });
const rules = (r: ReturnType<typeof venueCheck>) => r.problems.map((p) => p.rule);

describe('parseAuxLabels', () => {
  it('reads hyperref five-field labels and skips biblatex noise', () => {
    const labels = parseAuxLabels(aux);
    expect(labels.get('sec:intro')).toEqual({ ref: '1', page: '1' });
    expect(labels.get('fig:arch')).toEqual({ ref: '1', page: '3' });
    expect(labels.get('eq:main')).toEqual({ ref: '2.1', page: '4' });
    expect(labels.get('overfull:main-end')?.page).toBe('10');
    expect(labels.get('front:abstract')).toEqual({ ref: '', page: 'iii' });
    expect(labels.size).toBe(6);
  });

  it('reads the plain two-field form', () => {
    expect(parseAuxLabels('\\newlabel{a}{{3}{7}}').get('a')).toEqual({ ref: '3', page: '7' });
  });
});

describe('resolveProfile', () => {
  it('returns built-ins by name', () => {
    expect(resolveProfile('thesis').accessibility).toBe('required');
    expect(resolveProfile('double-blind').anonymous).toBe(true);
    expect(resolveProfile('arxiv').arxiv).toBe(true);
    expect(Object.keys(builtinProfiles).sort()).toEqual([
      'arxiv',
      'double-blind',
      'generic',
      'paper',
      'thesis',
    ]);
  });

  it('merges inline fields over the base profile', () => {
    const p = resolveProfile({ extends: 'paper', pageLimit: { max: 9 }, anonymous: true });
    expect(p).toMatchObject({
      id: 'paper',
      disclosure: 'recommended',
      anonymous: true,
      pageLimit: { max: 9 },
    });
    expect(builtinProfiles.paper?.anonymous).toBeUndefined();
  });

  it('throws a helpful error for unknown names', () => {
    expect(() => resolveProfile('neurips')).toThrow(/Built-in profiles: generic, thesis/);
  });
});

describe('page limit', () => {
  const profile = resolveProfile({ pageLimit: { max: 9, endLabel: 'overfull:main-end' } });

  it('counts pages up to the end label', () => {
    const r = venueCheck(profile, { facts: facts(14), aux });
    expect(r.status).toBe('fail');
    expect(r.problems[0]).toMatchObject({
      rule: 'page-limit-exceeded',
      message: 'The main text is 10 pages; the limit is 9 (14 pages in total)',
      data: { pages: 10, max: 9 },
    });
  });

  it('passes when the label is within the limit', () => {
    const p = resolveProfile({ pageLimit: { max: 10, endLabel: 'overfull:main-end' } });
    const r = venueCheck(p, { facts: facts(14), aux });
    expect(r.status).toBe('pass');
    expect(r.summary).toContain('main text 10 pages, limit 10 (14 in total)');
  });

  it('warns about main-text floats that landed after the end label', () => {
    const floatAux = [
      '\\newlabel{fig:arch}{{1}{1}{Overview}{figure.1}{}}',
      '\\newlabel{overfull:main-end}{{5}{2}{Conclusion}{section*.9}{}}',
      '\\newlabel{fig:latency}{{2}{3}{Latency}{figure.2}{}}',
      '\\newlabel{tab:results}{{1}{3}{Results}{table.1}{}}',
      '\\newlabel{app:proofs}{{A}{4}{Proofs}{appendix.A}{}}',
      '\\newlabel{fig:app-extra}{{3}{3}{Extra}{figure.3}{}}',
      '\\newlabel{fig:proof}{{A.1}{4}{Proof sketch}{figure.A.1}{}}',
      '\\newlabel{fig:late}{{4}{5}{After appendix start}{figure.4}{}}',
    ].join('\n');
    const p = resolveProfile({ pageLimit: { max: 9, endLabel: 'overfull:main-end' } });
    const r = venueCheck(p, { facts: facts(5), aux: floatAux });
    const floats = r.problems.filter((x) => x.rule === 'float-after-main-end');
    expect(floats.map((x) => x.data?.label)).toEqual(['fig:latency', 'tab:results']);
    expect(floats[0]).toMatchObject({ severity: 'warning', location: { page: 3 } });
    expect(floats[0]?.message).toBe(
      'Figure fig:latency floated to page 3, after the end of the main text (page 2); it may not count toward the page limit but reviewers will see it outside the main text',
    );
    expect(r.status).toBe('warn');
    expect(venueRules.some((x) => x.id === 'float-after-main-end')).toBe(true);
  });

  it('without the label and without a back-matter heading, warns instead of counting every page', () => {
    // 12 pages may be 9 of main text plus references: no error over the total.
    const r = venueCheck(profile, { facts: facts(12), aux: '\\relax' });
    expect(rules(r)).toEqual(['page-limit-label-missing']);
    expect(r.problems[0]?.message).toBe(
      '\\label{overfull:main-end} not found in the .aux, and Overfull could not tell where the main text ends (no References or appendix heading); the paper is 12 pages in total, the limit for the main text is 9',
    );
    expect(r.status).toBe('warn');
    expect(r.summary).toContain('12 pages, limit 9');
  });

  it('counts total pages without an end label', () => {
    const r = venueCheck(resolveProfile({ pageLimit: { max: 8 } }), { facts: facts(8) });
    expect(r.status).toBe('pass');
  });
});

describe('paper size', () => {
  it('warns on letter pages when A4 is expected', () => {
    const f = facts(2);
    for (const p of f.pages) Object.assign(p, { widthMm: 215.9, heightMm: 279.4 });
    const r = venueCheck(resolveProfile({ paper: 'a4' }), { facts: f });
    expect(r.problems[0]).toMatchObject({ rule: 'paper-size-mismatch', severity: 'warning' });
    expect(r.problems[0]?.message).toMatch(/US Letter.*expects A4.*2 pages differ/);
  });
});

describe('anonymity', () => {
  const profile = resolveProfile('double-blind');

  it('flags PDF author, \\author names, acknowledgments and self references', () => {
    const src = tex(
      [
        '\\author{Ada Lovelace \\and Charles Babbage}',
        '% \\author{Hidden In Comment}',
        'In our previous work [3] we showed it.',
        '\\section*{Acknowledgments}',
        '\\section{Use of AI tools}',
        'No generative AI tools were used in the research or the writing of this paper.',
      ].join('\n'),
    );
    const r = venueCheck(profile, {
      facts: facts(1, { info: { author: 'Ada Lovelace' } }),
      texFiles: [src],
    });
    expect(rules(r)).toEqual([
      'anonymity-pdf-author',
      'anonymity-author-named',
      'anonymity-acknowledgments',
      'anonymity-self-reference',
    ]);
    expect(r.problems[1]).toMatchObject({ location: { file: 'main.tex', line: 1 } });
    expect(r.problems[3]?.severity).toBe('info');
  });

  describe('acknowledgments with a PDF', () => {
    const ackSrc = tex(
      [
        '\\ifPaperAnonymous\\else',
        '\\section*{Acknowledgments}',
        'We thank the funders.',
        '\\fi',
      ].join('\n'),
    );
    const withText = (...texts: string[]) => {
      const f = facts(texts.length);
      texts.forEach((t, i) => {
        if (f.pages[i]) f.pages[i].text = t;
      });
      return f;
    };
    const ack = (r: ReturnType<typeof venueCheck>) =>
      r.problems.filter((p) => p.rule === 'anonymity-acknowledgments');

    it('is silent when the PDF prints no acknowledgments heading', () => {
      const r = venueCheck(profile, {
        facts: withText('Title\nAnonymous Authors\n1 Introduction', 'References\n[1] A. B.'),
        texFiles: [ackSrc],
      });
      expect(ack(r)).toEqual([]);
    });

    it('warns when the PDF prints one, at the source line and page', () => {
      for (const line of [
        'Acknowledgments',
        '7 Acknowledgements',
        'Acknowledgments. We thank X.',
      ]) {
        const r = venueCheck(profile, {
          facts: withText('1 Introduction', `Results\n${line}\nReferences`),
          texFiles: [ackSrc],
        });
        expect(ack(r)).toHaveLength(1);
        expect(ack(r)[0]?.location).toEqual({ file: 'main.tex', line: 2, page: 2 });
      }
    });

    it('does not take body text for a heading', () => {
      const r = venueCheck(profile, {
        facts: withText(
          'Acknowledgments are omitted for review.\nThe acknowledgments follow later',
        ),
        texFiles: [],
      });
      expect(ack(r)).toEqual([]);
    });

    it('reports a PDF-only heading by page', () => {
      const r = venueCheck(profile, { facts: withText('x', 'ACKNOWLEDGMENTS') });
      expect(ack(r)[0]?.location).toEqual({ page: 2 });
    });

    it('falls back to the sources when the PDF has no text', () => {
      const r = venueCheck(profile, { facts: facts(2), texFiles: [ackSrc] });
      expect(ack(r)).toHaveLength(1);
    });

    it('stays linear on a heading followed by a long run of tabs', () => {
      // PDF text is outside data: a heading word and 100 000 tabs with no end took
      // seconds with a pattern that let two `\s*` share the run.
      for (const tail of ['x', '.']) {
        const f = withText(`Acknowledgment${'\t'.repeat(100_000)}${tail}`);
        expect(timed(() => venueCheck(profile, { facts: f }))).toBeLessThan(LINEAR_BUDGET_MS);
      }
    });
  });

  it('accepts Anonymous authors and macro-only \\author', () => {
    const r = venueCheck(profile, {
      facts: facts(1, { info: { author: 'Anonymous' } }),
      texFiles: [
        tex(
          '\\author{Anonymous Authors}\n\\section{AI use statement}\nNo generative AI tools were used in the research or the writing of this paper.',
        ),
        tex('\\author{\\metaAuthor}', 'b.tex'),
      ],
    });
    expect(r.status).toBe('pass');
  });
});

describe('anonymity with a class that hides the authors', () => {
  const body =
    '\\author{Ada Lovelace \\\\ University of London}\n\\begin{document}x\\end{document}\n';
  const doc = (preamble: string) => tex(`\\documentclass{article}\n${preamble}\n${body}`);
  const named = (id: string, preamble: string) =>
    venueCheck(resolveProfile(id), { texFiles: [doc(preamble)] }).problems.filter(
      (p) => p.rule === 'anonymity-author-named',
    );

  it.each([
    ['neurips-2026', '\\usepackage{neurips_2026}'],
    ['neurips-2026', '\\usepackage[main,nonatbib]{neurips_2026}'],
    ['icml-2026', '\\usepackage{icml2026}'],
    ['acl-rolling-review', '\\usepackage[review]{acl}'],
    ['emnlp-2026', '\\usepackage[review]{acl}'],
    ['iclr-2027', '\\usepackage{iclr2027_conference}\n%\\iclrfinalcopy'],
    ['aaai-2027', '\\usepackage[submission]{aaai2027}'],
    ['cvpr-2027', '\\usepackage[review]{cvpr}'],
    ['eccv-2026', '\\usepackage[review,year=2026,ID=123]{eccv}'],
  ])('%s accepts real names with %s', (id, preamble) => {
    expect(named(id, preamble)).toEqual([]);
  });

  it.each([
    ['neurips-2026', '\\usepackage[final]{neurips_2026}', /`final` option.*remove that option/],
    ['icml-2026', '\\usepackage[accepted]{icml2026}', /`accepted` option/],
    ['acl-rolling-review', '\\usepackage{acl}', /without the `review` option.*add the `review`/],
    ['iclr-2027', '\\usepackage{iclr2027_conference}\n\\iclrfinalcopy', /uses `\\iclrfinalcopy`/],
    ['eccv-2026', '\\usepackage[review=false]{eccv}', /without the `review` option/],
  ])('%s flags names when review mode is off (%s)', (id, preamble, fix) => {
    const problems = named(id, preamble);
    expect(problems).toHaveLength(1);
    expect(problems[0]?.severity).toBe('error');
    expect(problems[0]?.fix).toMatch(fix);
  });

  it('still flags names when the venue class is not loaded', () => {
    const problems = named('neurips-2026', '');
    expect(problems).toHaveLength(1);
    expect(problems[0]?.fix).toMatch(/\\author\{Anonymous\}/);
  });

  it('ignores the venue style file itself when looking for the final-copy command', () => {
    const sty = tex('\\def\\iclrfinalcopy{\\iclrfinaltrue}', 'iclr2027_conference.sty');
    const r = venueCheck(resolveProfile('iclr-2027'), {
      texFiles: [doc('\\usepackage{iclr2027_conference}'), sty],
    });
    expect(rules(r)).not.toContain('anonymity-author-named');
  });
});

describe('anonymity and author macros', () => {
  const profile = resolveProfile('double-blind');
  const author = (texFiles: TexFile[]) =>
    venueCheck(profile, { texFiles }).problems.filter((p) => p.rule === 'anonymity-author-named');

  it.each([
    '\\newcommand\\PaperAuthors{Ada Lovelace, Charles Babbage}',
    '\\newcommand{\\PaperAuthors}{Ada Lovelace, Charles Babbage}',
    '\\renewcommand*{\\PaperAuthors}{Ada Lovelace, Charles Babbage}',
    '\\def\\PaperAuthors{Ada Lovelace, Charles Babbage}',
    '\\newcommand\\First{Ada Lovelace}\\newcommand\\PaperAuthors{\\First{} and Charles Babbage}',
  ])('expands %s from another file', (definition) => {
    const problems = author([
      tex(definition, 'metadata.tex'),
      tex('\\input{metadata}\n\\author{\\PaperAuthors\\\\[2pt] \\small Somewhere}'),
    ]);
    expect(problems).toHaveLength(1);
    expect(problems[0]?.message).toContain('Ada Lovelace');
    expect(problems[0]?.location).toEqual({ file: 'main.tex', line: 2 });
  });

  it('accepts a macro that expands to Anonymous, and skips macros with arguments', () => {
    expect(
      author([tex('\\newcommand\\PaperAuthors{Anonymous Authors}\n\\author{\\PaperAuthors}')]),
    ).toEqual([]);
    expect(author([tex('\\newcommand\\Who[1]{Ada #1}\n\\author{\\Who{x}}')])).toEqual([]);
  });

  it('stops on recursive macros', () => {
    const problems = author([tex('\\def\\A{\\A\\A x}\n\\author{\\A}')]);
    expect(problems).toEqual([]);
  });
});

describe('disclosure', () => {
  it('is an error when required and missing', () => {
    const p = resolveProfile({ disclosure: 'required' });
    const r = venueCheck(p, { texFiles: [tex('\\section{Results}')] });
    expect(r.problems[0]).toMatchObject({ rule: 'disclosure-missing', severity: 'error' });
  });

  it.each([
    '\\section*{Use of Generative AI}',
    '\\section{LLM Usage Statement}',
    '\\paragraph{Declaration of AI assistance}',
    '\\subsection*{Statement}\\label{overfull:disclosure}',
  ])('accepts %s', (heading) => {
    const p = resolveProfile({ disclosure: 'required' });
    const statement = `${heading}\nNo generative AI tools were used in the research or the writing of this paper.`;
    expect(venueCheck(p, { texFiles: [tex(statement)] }).status).toBe('pass');
  });

  it('is only advice when recommended', () => {
    const r = venueCheck(resolveProfile('paper'), { texFiles: [tex('\\section{Results}')] });
    expect(r.problems[0]?.severity).toBe('info');
    expect(r.status).toBe('pass');
  });
});

describe('arXiv rules', () => {
  const profile = resolveProfile('arxiv');
  const pdflatexLog = 'This is pdfTeX, Version 3.141592653-2.6-1.40.29 (TeX Live 2026)\n';

  it('detects the engine from the log', () => {
    expect(detectEngine(pdflatexLog)).toBe('pdflatex');
    expect(detectEngine('This is LuaHBTeX, Version 1.24.0')).toBe('lualatex');
    expect(detectEngine('This is XeTeX, Version 3.141592653')).toBe('xelatex');
    expect(detectEngine(undefined)).toBeUndefined();
  });

  it('flags absolute paths, eps with pdflatex, minted, spaces and missing .bbl', () => {
    const src = tex(
      [
        '\\usepackage[cache=false]{minted}',
        '\\addbibresource{/home/me/refs.bib}',
        '\\includegraphics[width=3cm]{figures/plot.eps}',
        '\\input{C:\\Users\\me\\intro}',
        '\\includegraphics{figures/my plot.pdf}',
      ].join('\n'),
    );
    const r = venueCheck(profile, {
      texFiles: [src],
      log: pdflatexLog,
      main: 'main.tex',
      files: ['main.tex', 'figures/plot.eps', 'figures/my plot.pdf'],
    });
    expect(rules(r).sort()).toEqual(
      [
        'arxiv-absolute-path',
        'arxiv-absolute-path',
        'arxiv-eps-pdflatex',
        'arxiv-filename-space',
        'arxiv-filename-space',
        'arxiv-missing-bbl',
        'arxiv-shell-escape',
      ].sort(),
    );
    expect(r.status).toBe('fail');
  });

  it('is quiet for a clean project with a .bbl', () => {
    const r = venueCheck(profile, {
      texFiles: [tex('\\addbibresource{refs.bib}\n\\includegraphics{fig/a.pdf}')],
      log: pdflatexLog,
      main: 'main.tex',
      files: ['main.tex', 'main.bbl', 'fig/a.pdf'],
    });
    expect(r.problems).toEqual([]);
  });
});

describe('venueCheck', () => {
  it('is skipped without inputs', () => {
    expect(venueCheck(resolveProfile('generic'), {}).status).toBe('skipped');
  });

  it('documents every rule it can emit', () => {
    const ids = new Set(venueRules.map((r) => r.id));
    for (const id of [
      'page-limit-exceeded',
      'paper-size-mismatch',
      'disclosure-missing',
      'arxiv-missing-bbl',
    ]) {
      expect(ids.has(id)).toBe(true);
    }
  });
});

describe('arXiv engine and .bbl name', () => {
  const profile = resolveProfile('arxiv');
  const texFiles = [tex('\\addbibresource{refs.bib}')];
  it('flags a LuaLaTeX log as an error', () => {
    const r = venueCheck(profile, {
      texFiles,
      log: 'This is LuaHBTeX, Version 1.24.0 (TeX Live 2026)',
      main: 'main.tex',
      files: ['main.tex', 'main.bbl'],
    });
    const p = r.problems.find((x) => x.rule === 'arxiv-unsupported-engine');
    expect(p).toMatchObject({ severity: 'error' });
    expect(p?.fix).toContain('`latexmk -pdf`');
    expect(r.status).toBe('fail');
    expect(venueRules.some((x) => x.id === 'arxiv-unsupported-engine')).toBe(true);
  });

  it('needs the .bib files or <main>.bbl; a <jobname>.bbl must be renamed', () => {
    const run = (files: string[], sources = texFiles) =>
      venueCheck(profile, {
        texFiles: sources,
        log: 'This is pdfTeX, Version 3',
        main: 'main.tex',
        files,
      }).problems.filter((p) => p.rule === 'arxiv-missing-bbl');
    expect(run(['main.tex', 'main.bbl'])).toEqual([]);
    // arXiv runs Biber or BibTeX itself when the .bib is uploaded.
    expect(run(['main.tex', 'refs.bib'])).toEqual([]);
    const [renamed] = run(['main.tex', 'thesis.bbl']);
    expect(renamed?.message).toBe(
      'Found thesis.bbl, but arXiv reads main.bbl (named like main.tex), and refs.bib is not in the project',
    );
    expect(renamed?.severity).toBe('warning');
    const [missing] = run(['main.tex']);
    expect(missing?.message).toBe(
      'Neither main.bbl nor refs.bib is in the project; arXiv needs one of them to build the bibliography',
    );
    expect(missing?.message).not.toMatch(/biber/i);
    // \bibliography{a,b} names a.bib and b.bib relative to the main file.
    const bibtex = [tex('\\bibliography{bib/a, b}', 'paper/main.tex')];
    const check = (files: string[]) =>
      venueCheck(profile, { texFiles: bibtex, main: 'paper/main.tex', files }).problems.filter(
        (p) => p.rule === 'arxiv-missing-bbl',
      );
    expect(check(['paper/main.tex', 'paper/bib/a.bib', 'paper/b.bib'])).toEqual([]);
    expect(check(['paper/main.tex', 'paper/bib/a.bib'])[0]?.data).toMatchObject({
      missingBibs: ['paper/b.bib'],
    });
  });
});

describe('arxiv-bbl-version', () => {
  const profile = resolveProfile('arxiv');
  const bbl = (format: string) =>
    `% $ biblatex auxiliary file $\n% $ biblatex bbl format version ${format} $\n% Do not modify the above lines!\n\\begingroup\n`;
  const run = (text: string, path = 'main.bbl') =>
    venueCheck(profile, {
      texFiles: [tex('\\addbibresource{refs.bib}')],
      main: 'main.tex',
      files: ['main.tex', 'main.bbl', 'refs.bib'],
      bbl: { path, text },
    }).problems.filter((p) => p.rule === 'arxiv-bbl-version');

  it('accepts the format of arXiv’s default TeX Live and BibTeX .bbl files', () => {
    expect(run(bbl('3.3'))).toEqual([]);
    expect(run('\\begin{thebibliography}{1}\n\\bibitem{a} A.\n\\end{thebibliography}\n')).toEqual(
      [],
    );
  });

  it('warns about a newer format', () => {
    const [p] = run(bbl('3.4'));
    expect(p).toMatchObject({
      severity: 'warning',
      location: { file: 'main.bbl' },
      data: { format: '3.4', arxivFormats: ['3.3'], texLive: 2025 },
    });
    expect(p?.message).toBe(
      'main.bbl has biblatex .bbl format 3.4, which arXiv cannot read (TeX Live 2025, the default, reads format 3.3)',
    );
    expect(p?.fix).toContain('Upload the .bib files without the .bbl');
    expect(p?.fix).toContain('biblatex 3.20, Biber 2.20');
  });

  it('names the older TeX Live arXiv offers for an older format', () => {
    const [p] = run(bbl('3.2'));
    expect(p?.message).toContain('only TeX Live 2023 reads it');
    expect(p?.fix).toContain('choose TeX Live 2023');
  });

  it('only checks the .bbl named like the main file', () => {
    expect(run(bbl('3.4'), 'other.bbl')).toEqual([]);
  });

  it('is documented, with the source and date of the arXiv facts', () => {
    const rule = venueRules.find((r) => r.id === 'arxiv-bbl-version');
    expect(rule?.summary).toContain('3.3');
    expect(venueRules.find((r) => r.id === 'arxiv-missing-bbl')?.summary).not.toMatch(
      /does not run biber/i,
    );
  });
});

describe('disclosure placeholder', () => {
  const file = (content: string) => ({ path: 'sections/ai.tex', content });
  it('flags placeholder text in a required disclosure as an error', () => {
    const r = venueCheck(resolveProfile({ extends: 'paper', disclosure: 'required' }), {
      texFiles: [
        file(
          '\\section*{Use of AI tools}\n\\textit{[Placeholder: describe the use of AI tools here.]}\n',
        ),
      ],
    });
    expect(r.problems.map((p) => [p.rule, p.severity])).toContainEqual([
      'disclosure-placeholder',
      'error',
    ]);
  });
  it('flags a nearly empty disclosure as a warning when recommended', () => {
    const r = venueCheck(resolveProfile('paper'), {
      texFiles: [file('\\section*{Use of Generative AI}\nTBD.\n\\section{Next}')],
    });
    expect(r.problems.map((p) => [p.rule, p.severity])).toContainEqual([
      'disclosure-placeholder',
      'warning',
    ]);
  });
  it('fix texts leave the "none were used" statement to the author', () => {
    const missing = venueCheck(resolveProfile({ disclosure: 'required' }), {
      texFiles: [tex('\\section{Results}')],
    }).problems[0];
    const placeholder = venueCheck(resolveProfile({ extends: 'paper', disclosure: 'required' }), {
      texFiles: [file('\\section*{Use of AI tools}\nTBD.\n')],
    }).problems.find((p) => p.rule === 'disclosure-placeholder');
    const rules = venueRules.filter((r) => r.id.startsWith('disclosure'));
    const texts = [missing?.fix, placeholder?.fix, ...rules.map((r) => r.fix)];
    expect(texts).toHaveLength(4);
    for (const t of texts) {
      expect(t).toContain('Only the author can say whether none were used.');
      expect(t).not.toMatch(/say so|state that no/i);
    }
  });

  it('accepts a written statement', () => {
    const r = venueCheck(resolveProfile({ extends: 'paper', disclosure: 'required' }), {
      texFiles: [
        file(
          '\\section*{Use of Generative AI}\nWe used a coding assistant to fix LaTeX build errors and to format tables. The authors wrote all text and checked every change.\n\\printbibliography',
        ),
      ],
    });
    expect(r.problems.filter((p) => p.rule.startsWith('disclosure'))).toEqual([]);
  });
});

describe('required sections and checklist', () => {
  const sections = resolveProfile({
    requiredSections: [{ title: 'Limitations', match: '^limitations?$' }],
  });
  const checklist = resolveProfile({
    checklist: { title: 'NeurIPS Paper Checklist', match: 'paper checklist' },
  });

  it('reports a missing required section', () => {
    const r = venueCheck(sections, { texFiles: [tex('\\section{Intro}\nText.')] });
    expect(r.problems[0]).toMatchObject({ rule: 'required-section-missing', severity: 'error' });
  });

  it('accepts the section under any heading level, starred, with markup', () => {
    for (const h of ['\\section*{Limitations}', '\\section{\\textbf{Limitation}}'])
      expect(venueCheck(sections, { texFiles: [tex(h)] }).status).toBe('pass');
  });

  it('warns when an ICML paper has no Impact Statement', async () => {
    const { venueProfileData } = await import('../src/venue/venues.generated.js');
    for (const id of ['icml-2026', 'icml-2027']) {
      const prof = resolveProfile(venueProfileData[id]!);
      const missing = venueCheck(prof, { texFiles: [tex('\\section{Intro}\nText.')] });
      expect(missing.problems.find((p) => p.rule === 'required-section-missing')).toMatchObject({
        severity: 'warning',
      });
      const ok = venueCheck(prof, { texFiles: [tex('\\section*{Impact Statement}')] });
      expect(rules(ok)).not.toContain('required-section-missing');
    }
  });

  it('ignores a commented-out heading', () => {
    const r = venueCheck(sections, { texFiles: [tex('% \\section*{Limitations}')] });
    expect(rules(r)).toEqual(['required-section-missing']);
  });

  it('reads the PDF when there are no sources', () => {
    const f = facts(1);
    f.pages[0]!.text = 'Intro\nLimitations\nWe ...';
    expect(venueCheck(sections, { facts: f }).status).toBe('pass');
  });

  it('reports a missing checklist', () => {
    const r = venueCheck(checklist, { texFiles: [tex('\\section{Intro}')] });
    expect(rules(r)).toEqual(['checklist-missing']);
  });

  it('reports the unanswered template markers', () => {
    const src =
      '\\section*{NeurIPS Paper Checklist}\n\\item {\\bf Delete this instruction block, but keep the heading}\n\\answerTODO{TODO}\n\\justificationTODO{TODO}';
    const r = venueCheck(checklist, { texFiles: [tex(src)] });
    expect(rules(r).filter((x) => x.startsWith('checklist'))).toEqual([
      'checklist-unfinished',
      'checklist-unfinished',
      'checklist-unfinished',
    ]);
  });

  it('passes a finished checklist', () => {
    const src = '\\section*{NeurIPS Paper Checklist}\n\\answerYes{} \\justification{Section 3.}\n';
    expect(venueCheck(checklist, { texFiles: [tex(src)] }).status).toBe('pass');
  });

  it('applies to the shipped profiles', () => {
    const r = venueCheck(resolveProfile('emnlp-2026'), { texFiles: [tex('\\section{Intro}')] });
    expect(rules(r)).toContain('required-section-missing');
    const n = venueCheck(resolveProfile('neurips-2026'), { texFiles: [tex('\\section{Intro}')] });
    expect(rules(n)).toContain('checklist-missing');
  });
});
