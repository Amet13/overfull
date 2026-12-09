#!/usr/bin/env node
// Differential fuzzing of the small venue checks: `leftover-color`, `placeholder-text`,
// the `.aux` label parser, the main-text-end finder, the page limit, the paper size and the
// text block check (packages/core/src/venue) against
// the Rust crate `overfull-venue` (docs/design/rust-rewrite.md, phase 3).
//
//   cargo build --release -p overfull-venue --example checks
//   node scripts/checks-fuzz.mjs [--rounds 500] [--seed 1]
//   node scripts/checks-fuzz.mjs --capture   rewrite tests/golden/venue-checks/cases.json
//
// Exits 1 on the first divergence.

import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
registerHooks({
  resolve(specifier, context, nextResolve) {
    try {
      return nextResolve(specifier, context);
    } catch (error) {
      if (
        error?.code === 'ERR_MODULE_NOT_FOUND' &&
        (specifier.startsWith('./') || specifier.startsWith('../')) &&
        specifier.endsWith('.js')
      ) {
        return nextResolve(`${specifier.slice(0, -3)}.ts`, context);
      }
      throw error;
    }
  },
});
const { leftoverColorProblems } = await import('../packages/core/src/venue/leftover-color.ts');
const { placeholderTextProblems } = await import('../packages/core/src/venue/placeholder-text.ts');
const { parseAuxLabels } = await import('../packages/core/src/venue/aux-file.ts');
const { inferMainTextEnd } = await import('../packages/core/src/venue/main-end.ts');
const { pageLimitProblems, pageLimitText, paperSizeProblems } = await import(
  '../packages/core/src/venue/pages.ts'
);
const { marginProblems } = await import('../packages/core/src/venue/margins.ts');
const { draftLeftoverProblems } = await import('../packages/core/src/venue/draft-leftovers.ts');
const { disclosureProblems } = await import('../packages/core/src/venue/disclosure.ts');
const { requiredSectionProblems, checklistProblems } = await import(
  '../packages/core/src/venue/required-sections.ts'
);
const { reviewRecordProblems, roundNamesReviewers, isReviewRoundFile, reviewRecordPaths } =
  await import('../packages/core/src/venue/review-records.ts');

const { arxivProblems } = await import('../packages/core/src/venue/arxiv.ts');
const { layoutProblems } = await import('../packages/core/src/venue/layout.ts');
const { anonymityLinkProblems } = await import('../packages/core/src/venue/links.ts');
const { figureAltSourceProblems } = await import('../packages/core/src/pdf/accessibility.ts');
const { anonymityProblems } = await import('../packages/core/src/venue/anonymity.ts');

const { staleProfileProblems, pastEditionLimits } = await import(
  '../packages/core/src/venue/stale.ts'
);

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? fallback : Number(process.argv[i + 1]);
};
const rounds = arg('--rounds', 900);
const capture = process.argv.includes('--capture');
let state = arg('--seed', 1) >>> 0;
const random = () => {
  state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
  return state / 2 ** 32;
};
const int = (n) => Math.floor(random() * n);
const pick = (list) => list[int(list.length)];
const chance = (p) => random() < p;
const bin = join(ROOT, 'target/release/examples/checks');

const TEX = [
  '\\textcolor{red}{x}',
  '\\textcolor[rgb]{1,0,0}{x}',
  '\\color{blue}',
  '\\color [x] {green}',
  '\\textcolor{darkred}{x}',
  '\\hl{x}',
  '\\st{x}',
  '\\sout{x}',
  '\\hlx',
  '\\stuff',
  '\\added{a}',
  '\\deleted[id=1]{a}',
  '\\replaced {a}{b}',
  '\\highlight{a}',
  '\\comment{a}',
  '\\commentary',
  'Lorem ipsum',
  'lorem\u00a0IPSUM',
  'LOREM\u2003ipsum dolor',
  'Lorem\u0085ipsum',
  'loremipsum',
  'Lorem ipsumx',
  'sLorem ipsum',
  'Lorem ips\u017fm',
  '\\lipsum',
  '\\lipsum[1-3]',
  '\\lipsumx',
  '\\todo{x}',
  '\\todo[inline]{x}',
  '\\missingfigure{x}',
  'TODO',
  'FIXME',
  'XXX',
  'TODOs',
  'aTODO',
  '\\TODO',
  '\\FIXME',
  '\\XXX',
  '@TODO',
  '\\\\TODO',
  'todo',
  '% TODO comment',
  '%',
  '\\%',
  '{',
  '}',
  ' ',
  '\n',
  '\r\n',
  'text',
  '\u00e9',
  '\u65e5\u672c',
  '\ud83d\ude00',
];
const tex = () => {
  let s = '';
  for (let i = int(10); i > 0; i--) s += pick(TEX) + pick(['', ' ', '\n', ' x ', '']);
  return s;
};
const files = () =>
  Array.from({ length: 1 + int(3) }, (_, i) => ({ path: `f${i}.tex`, content: tex() }));
const ALLOW = [
  [],
  [],
  ['\\todo'],
  ['XXX'],
  ['red', 'lipsum'],
  ['TODO', '\\hl'],
  ['textcolor'],
  ['ipsum'],
];

const HEADS = [
  'References',
  'REFERENCES',
  'Bibliography',
  'Literature Cited',
  'Appendix',
  'Appendix A',
  'Appendix A: Proofs',
  'Appendix A. Extra',
  'Appendices',
  'APPENDIX B',
  '7 References',
  '12 7 References 31 32',
  'A. Appendix',
  '3.1 Bibliography',
  'references',
  'Referencesx',
  'Introduction',
  'Method',
  'Results',
  'Related Work',
  'Running Head',
  '12',
  'iv',
  'Appendix A\rx',
  'Appendix A: x\u2028y',
];
const pageText = () => {
  const lines = [];
  for (let i = int(8); i > 0; i--)
    lines.push(
      pick([
        pick(HEADS),
        pick(HEADS),
        'Running Head',
        'Some body text.',
        String(1 + int(30)),
        ' \u00a0 ',
        '',
        'Lorem ipsum',
        'TODO write',
        'Appendix',
      ]),
    );
  return lines.join(pick(['\n', '\n', '\n\n', '\r\n']));
};
const pages = () => Array.from({ length: int(7) }, (_, i) => ({ number: i + 1, text: pageText() }));

const TITLES = [
  'References',
  'Bibliography',
  'Appendix',
  'Appendices',
  'Introduction',
  '\\numberline {A}Proofs',
  '\\numberline {1}Introduction',
  '\\numberline {2}References',
  'Related \\emph{Work}',
  '\\numberline {B}{\\relax Extra}',
  'appendix A',
  'Literature Cited',
];
const tocLine = () =>
  `${pick(['', ' ', '  '])}\\@writefile{toc}{\\contentsline ${pick(['{section}', '{chapter}', '{part}', '{subsection}', '{figure}', ' {section}'])}{${pick(TITLES)}}{${pick(['1', '2', '3', '4', '9', '12', '0', 'x', '', ' 5 ', '99999'])}}{${pick(['section.1', 'x'])}}${pick(['', '%'])}}`;
const LABELS = [
  '\\newlabel{a}{{1}{2}}',
  '\\newlabel{a}{{1}{2}{Section}{section.1}{}}',
  '\\newlabel{b}{{\\relax 3.2}{\\protect ix}{x}{y}{}}',
  '\\newlabel {c} {{ 4 }{ 5 }}',
  '\\newlabel{d}{{1}}',
  '\\newlabel{e}{}',
  '\\newlabel{f}',
  '\\newlabel{g}{{{x}y}{z}}',
  '\\newlabel{a}{{9}{9}}',
  '\\newlabel{h}{x{1}{2}}',
  '\\newlabel{\u00fcn\u00ef}{{1}{\ud83d\ude00}}',
  '\\newlabel{i}{{1}{2}',
  '\\newlabel{j}{{1\\}}{2}}',
  '\\relax',
  '\\citation{a}',
  '\\bibcite{a}{1}',
];
const aux = () => {
  const lines = [];
  for (let i = int(8); i > 0; i--)
    lines.push(chance(0.5) ? pick(LABELS) : chance(0.7) ? tocLine() : pick(['', '\\relax ', '%']));
  return lines.join(pick(['\n', '\n', '\r\n', ' ']));
};

const MM = [0, 12.3, 20, 25.4, 30, 38.1, 100, 141.5, 150, 170, 172.25, 190.5, 210, 215.9, 297];
const FLOAT_NAMES = [
  'fig:a',
  'Fig:b',
  'figure:c',
  'FIGURE:d',
  'tab:e',
  'table:f',
  'Table:g',
  'fig:app-x',
  'tab:app',
  'fig:appendix.y',
  'fig:x-app',
  'fig:x.appendix',
  'fig:apple',
  'fig:app1',
  'fig:',
  'fig\u017f:z',
  'figx:z',
  'sec:intro',
  'app:proofs',
  'appendix:a',
  'appendix',
  'proofs-app',
  'x.appendix.y',
  'overfull:main-end',
  'end',
];
const REFS = ['1', '2', '3.1', 'A.1', 'B', 'a', 'A1', '', 'iv', 'A.'];
const PAGES = ['1', '3', '5', '7', '8', '9', '10', '12', 'x', 'iv', '', '007', '0', '99', '12a'];
const auxLabels = () => {
  const lines = [];
  for (let i = int(9); i > 0; i--)
    lines.push(
      chance(0.8)
        ? `\\newlabel{${pick(FLOAT_NAMES)}}{{${pick(REFS)}}{${pick(PAGES)}}{x}{y}{}}`
        : chance(0.5)
          ? tocLine()
          : pick(['', '\\relax']),
    );
  return lines.join('\n');
};
const pageFacts = (n) => {
  const page = {
    number: n,
    text: pageText(),
    widthMm: pick([210, 215.9, 210, 215.9, 595, 209.99999999999997, 216.5, 297, 148.5, 0]),
    heightMm: pick([297, 279.4, 297, 279.4, 842, 296.9, 280, 210, 0.1]),
  };
  if (chance(0.7)) {
    const left = pick(MM);
    const top = pick(MM);
    page.textBox = {
      leftMm: left,
      rightMm: left + pick(MM),
      topMm: top,
      bottomMm: top + pick(MM),
    };
    if (chance(0.7)) {
      page.textEdges = {};
      for (const e of ['left', 'right', 'top', 'bottom'])
        if (chance(0.7))
          page.textEdges[e] = {
            text: pick(['Hello', 'wide table row', '', 'é\ud83d\ude00', 'x']),
            rect: [pick(MM) + 0.004, pick(MM) + 0.005, 10.125, 99.995],
          };
    }
  }
  return page;
};
const factsOrNone = () => {
  if (chance(0.15)) return undefined;
  const count = int(14);
  return {
    pageCount: chance(0.85) ? count : int(14),
    pages: Array.from({ length: chance(0.9) ? count : int(14) }, (_, i) => pageFacts(i + 1)),
  };
};
const profileFor = () => {
  const profile = { id: 'x', name: pick(['Test Venue', 'ICML \u00e9', '']), description: '' };
  if (chance(0.85))
    profile.pageLimit = {
      max: pick([1, 2, 4, 6, 8, 8, 9, 10, 0, 7.5, 8.5, 9, 100]),
      ...(chance(0.7) ? { endLabel: pick(['overfull:main-end', 'end', 'end', '']) } : {}),
    };
  if (chance(0.7)) profile.paper = pick(['a4', 'letter', 'any']);
  if (chance(0.6))
    profile.textBlock = {
      widthMm: pick([100, 141.5, 150, 170, 172.25, 190.5]),
      ...(chance(0.5) ? { leftMm: pick(MM) } : {}),
      ...(chance(0.5) ? { topMm: pick(MM), heightMm: pick(MM) } : {}),
    };
  return profile;
};
const withEnd = (a) =>
  chance(0.7)
    ? `${a}\n\\newlabel{${pick(['overfull:main-end', 'end'])}}{{1}{${pick(PAGES)}}{}{}{}}`
    : a;

const DRAFT_TEX = [
  '\\usepackage{draftwatermark}',
  '\\usepackage[final]{watermark}',
  '\\usepackage{wallpaper, graphicx}',
  '\\RequirePackage{lineno}',
  '\\usepackage{ lineno }',
  '\\usepackage{xcolor,lineno}',
  '\\usepackage{linenox}',
  '\\usepackage{watermarks}',
  '\\usepackage[a]{lineno}',
  '\\usepackage*{wallpaper}',
  '\\SetWatermarkText{DRAFT}',
  '\\SetWatermarkScale{1}',
  '\\SetWatermarkColor[gray]{0.8}',
  '\\SetWatermarkAngleOffset{3}',
  '\\SetWatermarkTextual',
  '\\DraftwatermarkText',
  '\\linenumbers',
  '\\modulolinenumbers[5]',
  '\\pagewiselinenumbers',
  '\\linenumbersx',
  '\\nolinenumbers',
  '% \\linenumbers',
  '% \\usepackage{lineno}',
  '\\%\\linenumbers',
  'text',
  '\n',
  ' ',
  '{',
  '}',
];
const draftFiles = () =>
  Array.from({ length: int(4) }, (_, i) => ({
    path: `d${i}.tex`,
    content: Array.from(
      { length: int(8) },
      () => pick(DRAFT_TEX) + pick(['', '\n', ' ', '\r\n']),
    ).join(''),
  }));
const DRAFT_ALLOW = [
  [],
  [],
  ['\\SetWatermarkText'],
  ['linenumbers'],
  ['\\linenumbers', 'DRAFT'],
  ['SetWatermark'],
];
const draftProfile = () => ({
  id: 'x',
  name: 'T',
  description: '',
  ...(chance(0.6) ? { arxiv: chance(0.8) } : {}),
  ...(chance(0.5) ? { leftoversAllow: pick(DRAFT_ALLOW) } : {}),
});

const DISC_TITLES = [
  'Use of Generative AI',
  'AI Use Disclosure',
  'Statement on LLM usage',
  'Large Language Model tools',
  'Large\u00a0Language Models used',
  'Generative models',
  'AI',
  'Use of tools',
  'Declaration of ChatGPT assistance',
  'GenAI statement',
  'Artificial Intelligence disclosure',
  'artificial\nintelligence usage',
  'LLMs assistance',
  'LLMx used',
  'Detailed AI',
  'Introduction',
  'Results and discussion',
  'Related Work',
  'Assistants',
  'Background \\emph{AI} use',
  'Fair use of AIs',
  'AI tools',
];
const DISC_BODY = [
  'We used a large language model to polish the English of Section 2. The authors checked all text.',
  'TODO',
  'TBD: fill this in later, and then some more words to be long enough.',
  'Placeholder',
  'We did not use any AI tools in the preparation of this manuscript at all.',
  'Short.',
  '',
  '[Describe your use of AI tools here, and be honest about how much was used.]',
  '[write here',
  'xx',
  'xxx and a very long filler sentence follows this text to go past forty characters.',
  'Please fill  in this section.',
  'Please fill\tin this section.',
  'LOREM IPSUM dolor sit amet, consectetur adipiscing elit sed do eiusmod tempor.',
  'Lorem\u00a0ipsum dolor sit amet, consectetur adipiscing elit sed do eiusmod tempor.',
  'A statement that is perfectly fine and long enough to pass the length test of forty.',
  'This statement is long, with \\textbf{markup}, {braces}, ~tildes and \\label{x} labels inside it, plus more text to exceed the one hundred and twenty character cut so an ellipsis is added at the end of it.',
  'Text \\emph{only} with \\ref{a}.',
  'We used tools \\\\ and more tools, all of which were checked by every author of the paper in full.',
  '% commented out placeholder\nReal text that is fine and long enough for the length test to pass.',
  'Text with \u00e9\u65e5\u672c characters that is long enough to pass the minimal length test here.',
  'todo',
  'Filled in.',
];
const discSection = () => {
  const cmd = pick([
    'section',
    'section*',
    'subsection',
    'paragraph',
    'chapter',
    'addsec',
    'subsubsection',
    'sectionx',
  ]);
  const head = `\\${cmd}${pick(['', ' ', '[short]'])}{${pick(DISC_TITLES)}}`;
  const label = chance(0.3)
    ? pick(['\\label{overfull:disclosure}', '\\label {overfull:disclosure}', '\\label{other}'])
    : '';
  const stop = chance(0.4)
    ? pick([
        '\n\\section{Next}',
        '\n\\bibliography{x}',
        '\n\\end{document}',
        '\n\\appendix',
        '\n\\sectionx more',
        '\n\\printbibliography',
      ])
    : '';
  return `${head}${pick(['', '\n', ' '])}${label}${pick(['', '\n'])}${pick(DISC_BODY)}${stop}\n`;
};
const discFiles = () =>
  Array.from({ length: chance(0.15) ? 0 : 1 + int(2) }, (_, i) => ({
    path: `s${i}.tex`,
    content: Array.from({ length: int(4) }, () =>
      chance(0.6)
        ? discSection()
        : pick([
            '\\section{Intro}\nHello.\n',
            '% \\section{AI use}\n',
            '\\label{overfull:disclosure}\n',
            'text\n',
          ]),
    ).join(''),
  }));
const discFacts = () => {
  if (chance(0.4)) return undefined;
  return {
    pageCount: 2,
    pages: Array.from({ length: int(3) }, (_, i) => ({
      number: i + 1,
      text: Array.from({ length: int(4) }, () =>
        pick([pick(DISC_TITLES), 'Body text', 'x'.repeat(90) + ' AI use', '']),
      ).join('\n'),
      widthMm: 210,
      heightMm: 297,
    })),
  };
};

const SEC_TITLES = [
  'Limitations',
  'Broader Impact',
  'Ethics Statement',
  'Paper Checklist',
  'NeurIPS Paper Checklist',
  'Reproducibility',
  'Introduction',
  'Limitations and \\textbf{Risks}',
  'Limita\\-tions',
  '\\emph{Ethical} considerations',
  '3.2 Ethics',
  'LIMITATIONS',
  'Ethic~Statement',
  '',
  'Checklist \\\\ items',
  'Caf\u00e9 limitations',
];
const SEC_PATTERNS = [
  '^limitations?$',
  'limitation',
  'broader\\s+impacts?',
  'ethic',
  '^ethics? statement$',
  'checklist',
  '(unclosed',
  '[',
  '',
  '\\bethic',
  'impact|risk',
  '^\\s*$',
  'caf.',
  '[a-z]+ statement',
];
const secFiles = () =>
  chance(0.2)
    ? []
    : Array.from({ length: 1 + int(2) }, (_, i) => ({
        path: `p${i}.tex`,
        content: Array.from({ length: int(5) }, () =>
          pick([
            `\\${pick(['section', 'section*', 'subsection', 'paragraph', 'chapter', 'addsec', 'sectionx'])}${pick(['', ' ', '[s]'])}{${pick(SEC_TITLES)}}\n`,
            `% \\section{${pick(SEC_TITLES)}}\n`,
            '\\answerYes{} \\answerNA{x}\n',
            '\\answerTODO{}\n',
            '\\answerTODOx\n',
            '\\justificationTODO{}\n',
            '\\justificationTODOs\n',
            '[Delete this instruction block]\n',
            'delete THIS instruction block\n',
            'DELETE this instruction\u00a0block\n',
            'text\n',
            '\\answerNo',
            '\\answerMaybe\n',
          ]),
        ).join(''),
      }));
const secFacts = () =>
  chance(0.4)
    ? undefined
    : {
        pageCount: 2,
        pages: Array.from({ length: int(3) }, (_, i) => ({
          number: i + 1,
          text: Array.from({ length: int(5) }, () =>
            pick([
              pick(SEC_TITLES),
              `${1 + int(9)}. ${pick(SEC_TITLES)}`,
              `1.2 \u00a0${pick(SEC_TITLES)}`,
              'x'.repeat(78),
              'x'.repeat(79),
              'x'.repeat(80),
              'Body text',
              '',
            ]),
          ).join('\n'),
          widthMm: 210,
          heightMm: 297,
        })),
      };
const sections = () =>
  chance(0.1)
    ? pick([undefined, []])
    : Array.from({ length: 1 + int(3) }, () => ({
        title: pick(SEC_TITLES),
        match: pick(SEC_PATTERNS),
        ...(chance(0.5) ? { level: pick(['required', 'recommended']) } : {}),
        ...(chance(0.4) ? { note: pick(['', 'See the call.', 'x\ny']) } : {}),
      }));
const checklistSpec = () =>
  chance(0.1)
    ? undefined
    : {
        title: pick(SEC_TITLES),
        match: pick(SEC_PATTERNS),
        ...(chance(0.4) ? { note: pick(['', 'Mandatory.']) } : {}),
      };
const REVIEW_PATHS = [
  '.proofback/rounds/r1.json',
  '.proofback/config.json',
  '.proofback/',
  'notes/reviews.md',
  'notes/response.md',
  'notes/reviews.MD',
  'paper-answered.pdf',
  'Paper-ANSWERED.PDF',
  'a/b-answered.pdf',
  'answered.pdf',
  'main.tex',
  'x.proofback/y',
  '.proofback/rounds/a/b.json',
  '.proofback/rounds/.json',
  '.proofback/rounds/x.json.bak',
  '.proofback/rounds/x\n.json',
  '\u00e9-answered.pdf',
];
const ROUND_TEXTS = [
  '{"round":{"anonymized":false},"items":[{"author":"R1"}]}',
  '{"round":{"anonymized":true},"items":[{"author":"R1"}]}',
  '{"items":[{"author":"  "},{"author":"R2"}]}',
  '{"items":[{"author":"  "}]}',
  '{"items":[{"author":1},null,[],"x"]}',
  '{"items":{"author":"R"}}',
  '{"round":"x","items":[{"author":"R"}]}',
  '{"round":{"anonymized":"true"},"items":[{"author":"R"}]}',
  '{"round":null,"items":[{"author":"\u00a0\u3000"}]}',
  '[]',
  'null',
  '"x"',
  '{"items":[{"author":"R"}',
  '',
  '\ufeff{"items":[{"author":"R"}]}',
  '{"items":[{"author":"R"}],"items":[]}',
];
const reviewPaths = () => Array.from({ length: int(6) }, () => pick(REVIEW_PATHS));
const reviewProfile = () => ({
  id: 'x',
  name: 'X',
  description: '',
  ...(chance(0.6) ? { arxiv: chance(0.6) } : {}),
  ...(chance(0.6) ? { anonymous: chance(0.6) } : {}),
  ...(chance(0.3) ? { reviewRecords: pick(['check', 'ignore']) } : {}),
});

const ANON_PIECES = [
  '\\documentclass{article}\n',
  '\\documentclass[review]{acmart}\n',
  '\\documentclass[final]{ieeeconf}\n',
  '\\documentclass[ anonymous = true , x=false ]{acmart}\n',
  '\\documentclass[anonymous=false]{acmart}\n',
  '\\usepackage[final,review]{neurips}\n',
  '\\usepackage[preprint]{neurips_2025}\n',
  '\\usepackage{neurips_2025}\n',
  '\\RequirePackage[ review ]{neurips_2025}\n',
  '\\usepackage[ draft = false ]{aistats}\n',
  '\\newcommand{\\me}{Jane Doe}\n',
  '\\newcommand*\\inst{Univ of X}\n',
  '\\renewcommand { \\\\who } {Ann Lee and Bob Ray}\n',
  '\\providecommand\\a[1]{arg}\n',
  '\\def\\nm{Carl Ng}\n',
  '\\gdef\\nm{Dee Kay}\n',
  '\\newcommand{\\deep}{\\me and \\nm}\n',
  '\\newcommand{\\loop}{\\loop x}\n',
  '\\author{Jane Doe}\n',
  '\\author{Jane Doe \\\\ Univ of X \\\\ jane@x.org}\n',
  '\\author{Jane Doe\\thanks{Funded.} \\and Bob Ray\\footnote{x}}\n',
  '\\author{\\me}\n',
  '\\author{\\who \\and \\nm}\n',
  '\\author{Anonymous Authors}\n',
  '\\author{Anonymous submission}\n',
  '\\author{Paper ID 12}\n',
  '\\author{Author names hidden}\n',
  '\\author{authorname withheld}\n',
  '\\author[1]{Eve Moss}\n',
  '\\author{\\IEEEauthorblockN{Fay Roe}\\IEEEauthorblockA{Dept of Y, Z}}\n',
  '\\author{Gil Park, Hal Tan; Ivy Oh}\n',
  '\\author{\\textbf{Jo Kim}\\\\[2pt] Lab X}\n',
  '\\author{J}\n',
  '\\author{12 34}\n',
  '\\author{Zo\u00eb M\u00fcller \\and Ren\u00e9 \u00c9mile}\n',
  '\\author{Universit\u00e4t Ulm}\n',
  '\\author{Universit\u00c4t Ulm \\and Max Mu}\n',
  '\\author{Ann Lee, Google Research}\n',
  '\\author{DEEPMIND Ann Lee}\n',
  '\\author{Very Long Name Indeed Very Long Name Indeed Very Long Name Indeed Very Long}\n',
  '\\author{\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4 \u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4 \u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4 \u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4 \u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4 \u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4\u00c4 \u00c4\u00c4}\n',
  '% \\author{Hidden Name}\n',
  '\\author{',
  '\\author',
  '\\authors{Not One}\n',
  '\\author*{Star Name}\n',
  '\\section{Acknowledgments}\n',
  '\\section*{Acknowledgements}\n',
  '\\subsection {  ACKNOWLEDG}\n',
  '\\begin{acknowledgments}\n',
  '\\acknowledgments\n',
  '\\acknowledgements\n',
  '\\acknowledgmentsx\n',
  '\\acknowledgement\n',
  '\\section{Intro}\n',
  'In our previous work we showed it.\n',
  'Our  own\npaper shows more. My recent studies agree.\n',
  'our priorresult is odd. OUR EARLIER RESULT.\n',
  'my earlier results\n',
  'Smith et al. showed.\n',
  'text\n',
  '%\n',
  '\u00e9\n',
];
const anonFiles = () => {
  if (chance(0.08)) return undefined;
  return Array.from({ length: int(4) }, (_, i) => ({
    path: pick([`m${i}.tex`, `m${i}.tex`, `M${i}.TEX`, `m${i}.sty`, `m${i}.cls`]),
    content: Array.from({ length: int(7) }, () => pick(ANON_PIECES)).join(pick(['', ' ', '\n'])),
  }));
};
const ANON_PAGE_LINES = [
  'Acknowledgments',
  '7 Acknowledgments',
  'A. Acknowledgements.',
  'ACKNOWLEDGMENT',
  'Acknowledgements: We thank',
  'Acknowledgments. We thank',
  '3.1  Acknowledgment',
  'Acknowledgments and more',
  'acknowledgments',
  'Thanks',
  '  Acknowledgments  ',
  'Body',
  '',
  'Acknowledgments:',
  '1.2.3 ACKNOWLEDGEMENTS : text',
  'Acknowledgmentsx',
];
const anonFacts = () => {
  if (chance(0.3)) return undefined;
  const authors = [undefined, undefined, '', 'Jane Doe', 'Anonymous', 'Blind Review', 'Paper ID 4'];
  return {
    pageCount: 2,
    pages: Array.from({ length: int(3) }, (_, i) => ({
      number: i + 1,
      text: chance(0.2)
        ? pick(['', '  ', '\u00a0'])
        : Array.from({ length: int(4) }, () => pick(ANON_PAGE_LINES)).join('\n'),
      widthMm: 210,
      heightMm: 297,
    })),
    info: chance(0.7) ? { author: pick(authors) } : {},
    xmp: chance(0.5)
      ? { creators: pick([[], ['Jane Doe'], ['Anonymous'], ['A', 'B'], ['Submission']]) }
      : {},
  };
};
const anonProfile = () => {
  if (chance(0.3)) return undefined;
  const rule = chance(0.15)
    ? undefined
    : {
        package: pick(['acmart', 'neurips_2025', 'aistats', 'ieeeconf']),
        ...(chance(0.4)
          ? { withOptions: pick([['review'], ['review', 'anonymous'], ['final']]) }
          : {}),
        ...(chance(0.4)
          ? { unlessOptions: pick([['final'], ['preprint', 'final'], ['accepted']]) }
          : {}),
        ...(chance(0.3) ? { unlessCommands: pick([['me'], ['nm', 'who'], ['loop']]) } : {}),
      };
  return { id: 'x', name: 'X', description: '', ...(rule ? { anonymizedByClass: rule } : {}) };
};

const DATES = [
  '2025-01-31',
  '2024-12-31',
  '2024-02-29',
  '2023-02-29',
  '2025-02-31',
  '2025-13-45',
  '2025-00-00',
  '0050-06-15',
  '0099-12-31',
  '0100-01-01',
  '1999-12-31',
  '2026-12-09',
  '2026-11-09',
  '2026-01-01',
  '2025-10-09',
  '2025-10-10',
  '2025-10-08',
  '2025-1-1',
  '2025-01-011',
  ' 2025-01-01',
  '2025-01-01\n',
  '2025/01/01',
  '',
  '٢٠٢٥-٠١-٠١',
  '9999-12-31',
  '2026-11-08',
  '2026-11-09',
  '2026-11-10',
];
const staleProfile = () => ({
  id: pick(['neurips', 'x', 'é']),
  name: 'X',
  description: '',
  ...(chance(0.7) ? { deadline: pick(DATES) } : {}),
  ...(chance(0.7) ? { checkedOn: pick(DATES) } : {}),
  ...(chance(0.5) ? { year: pick([2026, 2025, 0, 1.5, 'rolling', 1e21]) } : {}),
  ...(chance(0.5) ? { source: pick([[], ['a'], ['a', 'b'], ['https://x.org/cfp']]) } : {}),
});
const NOWS = [
  Date.UTC(2026, 11, 9),
  Date.UTC(2026, 11, 9, 23, 59, 59, 999),
  Date.UTC(2026, 11, 8, 23, 59, 59, 999),
  Date.UTC(2027, 0, 1),
  Date.UTC(2025, 0, 1),
  Date.UTC(2026, 10, 9),
  Date.UTC(2026, 10, 10),
  Date.UTC(2026, 3, 1),
  Date.UTC(2026, 2, 1),
  Date.UTC(2025, 3, 3),
  Date.UTC(2025, 3, 4),
  Date.UTC(2030, 5, 5),
  Date.UTC(1960, 0, 1),
];
const staleNow = (profile) => {
  const base = pick(NOWS);
  const d =
    profile.deadline && /^\d{4}-\d{2}-\d{2}$/.test(profile.deadline)
      ? Date.parse(profile.deadline)
      : NaN;
  const c =
    profile.checkedOn && /^\d{4}-\d{2}-\d{2}$/.test(profile.checkedOn)
      ? Date.parse(profile.checkedOn)
      : NaN;
  const anchor = chance(0.5) ? d : c;
  if (Number.isNaN(anchor) || chance(0.3)) return base;
  const days = pick([0, 29, 30, 31, 32, 365, 424, 425, 426, 427, 428, 429, 430, 431, 432]);
  return (
    anchor +
    (days + (chance(0.5) ? 0 : pick([0, 1, -1, 0.5]))) * 86_400_000 +
    (chance(0.3) ? pick([-1, 1, 3600000]) : 0)
  );
};
const stalePieces = () =>
  Array.from({ length: int(4) }, () => ({
    rule: pick(['page-limit-exceeded', 'page-limit-exceeded', 'paper-size-mismatch']),
    check: 'venue',
    severity: pick(['error', 'warning', 'error']),
    message: pick(['Too long', 'Title', '']),
    ...(chance(0.3) ? { data: { pages: 9 } } : {}),
  }));

const ARX_TEX = [
  '\\includegraphics{fig.pdf}\n',
  '\\includegraphics[width=3cm]{fig.eps}\n',
  '\\includegraphics{FIG.EPS}\n',
  '\\includegraphics{a.ps}\n',
  '\\includegraphics{a.epsx}\n',
  '\\includegraphics{ fig one.png }\n',
  '\\includegraphics{/home/me/fig.png}\n',
  '\\includegraphics{~/fig.png}\n',
  '\\includegraphics{C:\\figs\\a.png}\n',
  '\\includegraphics{c:/figs/a.png}\n',
  '\\includegraphics{\\\\server\\share\\a.png}\n',
  '\\includegraphics{a/b.png,/abs/c.png}\n',
  '\\input{chapters/one}\n',
  '\\input{ /etc/x }\n',
  '\\include{part two}\n',
  '\\subfile{sub/a}\n',
  '\\includepdf[pages=-]{doc.pdf}\n',
  '\\lstinputlisting{code a.py}\n',
  '\\inputminted{python}{x.py}\n',
  '\\bibliography{refs}\n',
  '\\bibliography{refs, more/extra ,/abs/x}\n',
  '\\bibliography{refs.BIB}\n',
  '\\bibliography{a b}\n',
  '\\bibliography{../up/x,./here/y}\n',
  '\\bibliography{}\n',
  '\\addbibresource{refs.bib}\n',
  '\\addbibresource[location=remote]{http://x.org/a.bib}\n',
  '\\addbibresource[ location = remote ]{local.bib}\n',
  '\\addbibresource[location=local]{ref s.bib}\n',
  '\\addbibresource{https://x.org/a.bib}\n',
  '\\addbibresource{HTTP://x.org/a.bib}\n',
  '\\addbibresource{ssh+git://x}\n',
  '\\addbibresource{/abs/a.bib}\n',
  '\\addbibresource{sub/../refs.bib}\n',
  '\\addbibresource{}\n',
  '\\usepackage{minted}\n',
  '\\usepackage[cache=false]{minted}\n',
  '\\usepackage{graphicx,pythontex}\n',
  '\\usepackage{svg}\n',
  '\\usepackage{\u00e9minted}\n',
  '\\usepackage{mintedx}\n',
  '\\usepackage{shellesc}\n',
  '\\usepackage{gnuplottex, other}\n',
  '\\write18{ls}\n',
  '\\immediate\\write18{ls}\n',
  '\\ShellEscape{ls}\n',
  '\\usepackage{graphicx}\n',
  '% \\usepackage{minted}\n',
  '% \\includegraphics{/abs.png}\n',
  'text\n',
  '\u00e9\ud83d\ude00\n',
  '\\input{a}\\input{a}\n',
];
const arxTex = () => {
  let s = '';
  for (let i = int(9); i > 0; i--) s += pick(ARX_TEX);
  return s;
};
const ARX_MAINS = ['main.tex', 'paper/main.tex', 'Main.TeX', 'a b.tex', 'x', 'paper\\main.tex', ''];
const ARX_FILES = [
  'main.tex',
  'paper/main.tex',
  'main.bbl',
  'MAIN.BBL',
  'paper/main.bbl',
  'paper/other.bbl',
  'other.bbl',
  'Main.bbl',
  'refs.bib',
  'REFS.BIB',
  'paper/refs.bib',
  'more/extra.bib',
  'paper/more/extra.bib',
  'a b.bib',
  'sub/../refs.bib',
  'fig one.png',
  'fig.pdf',
  '.hidden file',
  '.proofback/x y.json',
  'dir/a b/c.tex',
  'x\u00a0y.tex',
  'x',
];
const arxPaths = () => Array.from({ length: int(8) }, () => pick(ARX_FILES));
const ARX_LOGS = [
  'This is pdfTeX, Version 3.14',
  'This is LuaHBTeX, Version 1.17',
  'This is LuaTeX, Version 1.17',
  'this is luatex',
  'This is LuaHTeX',
  'This is LuaBTeX',
  'This is LuaTeX',
  'This is XeTeX, Version 3',
  'This is e-pTeX',
  'This is TeX',
  '',
  'x'.repeat(398) + 'This is LuaTeX',
  'x'.repeat(380) + 'This is LuaTeX',
  '\ud83d\ude00'.repeat(150) + 'This is LuaTeX',
  'This is XeTeX\nThis is LuaTeX',
];
const BBL_HEADS = [
  '% $ biblatex auxiliary file $\n% $ biblatex bbl format version 3.3 $\n',
  '% $ biblatex bbl format version 3.2 $\n',
  '% $ biblatex bbl format version 3.1 $\n',
  '% $ biblatex bbl format version 4 $\n',
  '% $ biblatex bbl format version 3. $\n',
  '% biblatex bbl format version 3.3.1\n',
  'biblatex bbl format version \u0663.3\n',
  'no header here\n',
  '',
  `${'x'.repeat(1995)}biblatex bbl format version 3.2`,
  `${'x'.repeat(1960)}biblatex bbl format version 3.2`,
];
const arxCase = () => ({
  op: 'arxiv',
  ...(chance(0.92)
    ? {
        files: Array.from({ length: 1 + int(3) }, (_, i) => ({
          path: pick(['main.tex', 'paper/main.tex', `f${i}.tex`, 'a b.tex']),
          content: arxTex(),
        })),
      }
    : {}),
  ...(chance(0.85) ? { paths: arxPaths() } : {}),
  ...(chance(0.9) ? { main: pick(ARX_MAINS) } : {}),
  ...(chance(0.7) ? { log: pick(ARX_LOGS) } : {}),
  ...(chance(0.5)
    ? {
        bbl: {
          path: pick(['main.bbl', 'MAIN.BBL', 'paper/main.bbl', 'other.bbl', 'Main.bbl']),
          text: pick(BBL_HEADS),
        },
      }
    : {}),
});

const LAY_TEX = [
  '\\vspace{-3pt}\n',
  '\\vspace*{-1em}\n',
  '\\vspace{ -2mm }\n',
  '\\vspace -2mm\n',
  '\\vskip -1ex\n',
  '\\vskip{-1ex}\n',
  '\\vspace{3pt}\n',
  '\\vspace{-}\n',
  '\\vspace{\u00a0-3pt}\n',
  '\\begin{figure}\n',
  '\\end{figure*}\n',
  '\\begin{table*}\n',
  '\\begin{wraptable}\n',
  '\\caption{x}\n',
  '\\captionx\n',
  '\\section{A}\n',
  '\\subsubsection{A}\n',
  '\\sections\n',
  '\\paragraph{p}\n',
  '\\setlength{\\abovecaptionskip}{-2pt}\n',
  '\\setlength\\textfloatsep{ -5pt plus 1pt }\n',
  '\\addtolength{\\belowdisplayskip}{-3pt}\n',
  '\\setlength{\\intextsep}{2pt}\n',
  '\\setlength{\\abovedisplayskip}{0pt}\n',
  '\\renewcommand{\\baselinestretch}{0.95}\n',
  '\\renewcommand\\baselinestretch{ .9 }\n',
  '\\renewcommand{\\baselinestretch}{1.0}\n',
  '\\renewcommand{\\baselinestretch}{1.}\n',
  '\\renewcommand{\\baselinestretch}{-2}\n',
  '\\renewcommand{\\baselinestretch}{\\foo}\n',
  '\\renewcommand{\\baselinestretch}{+.5pt}\n',
  '\\renewcommand{\\baselinestretch}{1e-1}\n',
  '\\linespread{0.9}\n',
  '\\linespread{1.1}\n',
  '\\setstretch{0.98}\n',
  '\\setstretch{ 0.98 }\n',
  '\\setlength{\\textwidth}{6in}\n',
  '\\addtolength\\topmargin{-1in}\n',
  '\\textheight=9in\n',
  '\\columnsep = 5pt\n',
  '\\linewidth=3in\n',
  '\\setlength{\\parindent}{0pt}\n',
  '\\usepackage[margin=1in]{geometry}\n',
  '\\usepackage[ left = 1in ]{geometry}\n',
  '\\usepackage{geometry}\n',
  '\\usepackage[a4paper]{geometry}\n',
  '\\usepackage[xmargin=1in]{geometry}\n',
  '\\RequirePackage[top=1in]{geometry}\n',
  '\\geometry{margin=1in}\n',
  '\\newgeometry{width=10cm}\n',
  '\\geometryx{margin=1in}\n',
  '\\usepackage[savetrees]{savetrees}\n',
  '\\usepackage{savetrees}\n',
  '\\usepackage[subtle]{savetrees}\n',
  '\\usepackage{a, savetrees ,b}\n',
  '\\usepackage{savetreesx}\n',
  '\\RequirePackage{savetrees}\n',
  '\\renewcommand{\\normalsize}{\\fontsize{9}{10}\\selectfont}\n',
  '\\renewcommand\\@normalsize{\\small}\n',
  '\\renewcommand{\\normalsizex}{}\n',
  '\\documentclass[10pt]{article}\n',
  '\\documentclass[11pt,twocolumn]{article}\n',
  '\\documentclass[twocolumn, 9.5pt ]{article}\n',
  '\\documentclass[a4paper]{article}\n',
  '\\documentclass[]{article}\n',
  '\\documentclass{article}\n',
  '\\documentclass[x10pt]{article}\n',
  '\\fontsize{9}{11}\\selectfont\n',
  '\\fontsize{9}{11} \\selectfont rest\n',
  '\\fontsize{9}\n{11}\\selectfont\n',
  '\\begin{document}\n',
  '\\end{document}\n',
  '% \\vspace{-3pt}\n',
  '% \\usepackage{savetrees}\n',
  'text \u00e9\ud83d\ude00 text\n',
  '\r\n',
  '\n',
];
const layTex = () => {
  let s = '';
  for (let i = 1 + int(12); i > 0; i--) s += pick(LAY_TEX);
  return s;
};
const LAY_PATHS = [
  'main.tex',
  'paper/main.tex',
  'a.tex',
  'sec/intro.tex',
  'sty/venue.sty',
  'venue.sty',
  'x/venue.sty',
  'neurips.cls',
  'LOCAL.CLS',
  'my.Cls',
  'cls',
  'a.cls.tex',
];
const layProfile = () => {
  const r = int(8);
  const base = {
    id: pick(['x', 'neurips', 'generic', 'thesis', 'acm']),
    name: 'X',
    description: '',
  };
  if (r === 0) return base;
  if (r === 1) return { ...base, styleFiles: [] };
  if (r === 2) return { ...base, pageLimit: { max: 9 } };
  if (r === 3) return { ...base, styleFiles: [{ name: 'venue.sty' }] };
  if (r === 4) return { ...base, styleFiles: [{ name: 'venue.sty' }, { name: 'neurips.cls' }] };
  if (r === 5) {
    return { ...base, pageLimit: { max: 8 }, styleFiles: [{ name: 'main.tex' }] };
  }
  return { ...base, pageLimit: { max: 8 }, styleFiles: [{ name: 'venue.sty' }] };
};
const layCase = () => ({
  op: 'layout',
  profile: layProfile(),
  ...(chance(0.95)
    ? {
        files: Array.from({ length: int(4) }, () => ({
          path: pick(LAY_PATHS),
          content: layTex(),
        })),
      }
    : {}),
  ...(chance(0.8) ? { main: pick(['main.tex', 'paper/main.tex', 'a.tex']) } : {}),
});

const LINK_URLS = [
  'https://github.com/janedoe/repo',
  'https://github.com/JaneDoe/repo.',
  'http://www.github.com/jdoe',
  'https://github.com/',
  'https://github.com',
  'https://gitlab.com/some-org/lib/-/issues',
  'https://bitbucket.org/Doe_Jane/x',
  'https://github.com/pytorch/pytorch)',
  'https://github.com/J%C3%B6ns/x',
  'https://anonymous.4open.science/r/abc-1234',
  'https://x.anonymous.4open.science/r/abc',
  'https://osf.io/abcde/?view_only=1234',
  'https://osf.io/abcde/?x=1&view%5Fonly=1',
  'https://osf.io/abcde/',
  'https://janedoe.github.io/paper',
  'https://jdoe.gitlab.io',
  'https://a.b.github.io/x',
  'https://sites.google.com/site/janedoe/home',
  'https://sites.google.com/view/doe-lab',
  'https://sites.google.com/a/x.org/y',
  'https://www.cs.example.edu/~jdoe/page.html',
  'https://example.org/~smithson/',
  'https://cs.ox.ac.uk/people',
  'https://www.u-tokyo.ac.jp/en',
  'https://x.edu.au/a',
  'https://edu/x',
  'https://myedu.com',
  'https://example.com/a',
  'HTTPS://GitHub.COM/Doe/x',
  'https://exämple.edu/x',
  'https://münchen.github.io/x',
  'https://[::1]/x',
  'https://github.com:443/user/x',
  'https://user:pw@github.com/jane/x',
  'https://github.com//jane/x',
  'https://github.com/./jane/x',
  'https://github.com/a b/x',
  'https://127.0.0.1/~x',
  'http://',
  'https://.',
  'https://github.com/jane/x;',
  'https://github.com/jane/x:]',
  'https://github.com/jane/x?q=1#frag',
  'https://github.com/jane/é',
  'https://github.com/jane/😀',
];
const LINK_TEXT = [
  'Our code is at',
  'we release the code at',
  'Code is available at',
  'code will be publicly released',
  'See our implementation:',
  'We make all the data available',
  'We make available',
  'We make the new models freely available',
  'my homepage',
  'our  Project   Page',
  'we open-source',
  'we opensource',
  'I share',
  'we provideX',
  'ourcode',
  'Using the library of',
  'baseline from',
  'xwe release',
  'our repo',
  'our datasets',
  'we make é available',
  '% our code',
  '',
];
const linkFiles = () =>
  Array.from({ length: int(4) }, (_, i) => ({
    path: pick([`m${i}.tex`, `m${i}.tex`, `M${i}.TEX`, `m${i}.sty`, `m${i}.cls`]),
    content: Array.from({ length: int(6) }, () => {
      const r = int(5);
      if (r === 0)
        return `\\author{${pick(['Jane Q. Doe', 'Jöns-Jakob Müller', 'Anonymous', 'Smithson', 'Li Wu', 'A. B. Cde', 'Doe'])}}`;
      if (r === 1) return `${pick(LINK_TEXT)} \\url{${pick(LINK_URLS)}}`;
      if (r === 2) return `${pick(LINK_TEXT)}\n${pick(LINK_URLS)} ${pick(LINK_URLS)}`;
      if (r === 3) return `${pick(['', 'text ', '% '])}${pick(LINK_URLS)}`;
      return pick(['text', '%c', '\\href{' + pick(LINK_URLS) + '}{x}']);
    }).join(pick(['\n', ' ', '\n\n'])),
  }));
const linkCase = () => ({
  op: 'links',
  ...(chance(0.95) ? { files: linkFiles() } : {}),
  facts: chance(0.5)
    ? {
        pageCount: 1,
        pages: [],
        info: chance(0.6)
          ? {
              author: pick([
                '',
                'Jane Doe',
                'Anonymous',
                'Doe, Jane and Smithson',
                'Li Wu & Ann Lee; Bo Brandt',
                'Brand AND Wu',
                'x',
              ]),
            }
          : {},
        xmp: chance(0.5)
          ? { creators: pick([[], ['Jane Doe'], ['Anonymous'], ['Wu Li', 'Smithson']]) }
          : {},
      }
    : undefined,
  ...(chance(0.5)
    ? {
        owners: Array.from({ length: int(3) }, () =>
          pick(['janedoe', 'JaneDoe', 'some-org', 'x', 'MÜLLER', 'pytorch']),
        ),
      }
    : {}),
});

const FIG_PIECES = [
  '\\includegraphics{a.png}',
  '\\includegraphics[width=3cm]{ b.pdf }',
  '\\includegraphics[alt={A chart}]{c.png}',
  '\\includegraphics[width=1cm, alt = {x}]{d}',
  '\\includegraphics[artifact]{e}',
  '\\includegraphics[artifacts]{e}',
  '\\includegraphics[width=1cm,artifact]{é😀.png}',
  '\\includegraphics*[scale=1]{f}',
  '\\includegraphics\n[height=2cm]\n{g}',
  '\\includegraphics[alt]{h}',
  '\\includegraphics[xalt=1]{h}',
  '\\includegraphicsx{h}',
  '\\begin{tikzpicture}',
  '\\begin {tikzpicture}[alt={Graph}]',
  '\\begin{tikzpicture}[scale=2]',
  '\\begin{tikzpicture}\n[artifact]',
  '\\begin{tikzpicture}[artifactx]',
  '\\begin{tikzpicture}\n  [alt = {x}]',
  '\\begin\n{tikzpicture}',
  'é\\begin{tikzpicture}[a=b]',
  '😀 \\begin{tikzpicture}[ x ]',
  '\\begin{tikzpicture}[',
  '\\end{tikzpicture}',
  '% \\includegraphics{c.png}',
  '\\includegraphics{a} % \\begin{tikzpicture}',
  '\\begin{figure}',
  'text',
  '\u00a0\\begin\u00a0{tikzpicture}',
];
const figCase = () => ({
  op: 'figalt',
  severity: pick(['warning', 'error', 'info']),
  files: Array.from({ length: int(4) }, (_, i) => ({
    path: pick([`f${i}.tex`, `d/f${i}.tex`, `é${i}.tex`]),
    content: Array.from({ length: int(7) }, () => pick(FIG_PIECES)).join(pick(['\n', ' ', '\n\n'])),
  })),
});

function makeCase() {
  if (chance(0.1)) return figCase();
  if (chance(0.12)) return linkCase();
  if (chance(0.15)) return arxCase();
  if (chance(0.12)) return layCase();
  if (chance(0.12)) {
    return { op: 'anonymity', files: anonFiles(), facts: anonFacts(), profile: anonProfile() };
  }
  if (chance(0.1)) {
    const profile = staleProfile();
    const now = staleNow(profile);
    return chance(0.6)
      ? { op: 'stale', profile, now }
      : { op: 'pastedition', profile, now, problems: stalePieces() };
  }
  if (chance(0.25)) {
    switch (int(7)) {
      case 0:
        return { op: 'sections', sections: sections(), files: secFiles(), facts: secFacts() };
      case 1:
        return { op: 'checklist', spec: checklistSpec(), files: secFiles(), facts: secFacts() };
      case 2:
        return {
          op: 'reviews',
          profile: reviewProfile(),
          paths: reviewPaths(),
          rounds: Array.from({ length: int(3) }, () => ({
            path: 'r.json',
            text: pick(ROUND_TEXTS),
          })),
        };
      case 3:
        return { op: 'roundtext', text: pick(ROUND_TEXTS) };
      case 4:
        return { op: 'roundfile', path: pick(REVIEW_PATHS) };
      default:
        return { op: 'reviewpaths', paths: reviewPaths() };
    }
  }
  if (chance(0.5)) {
    const profile = profileFor();
    return {
      op: pick(['pagelimit', 'pagelimit', 'pagelimit', 'pagetext', 'papersize', 'margins']),
      profile,
      facts: factsOrNone(),
      ...(chance(0.9) ? { aux: withEnd(auxLabels()) } : {}),
    };
  }
  if (chance(0.3)) {
    return chance(0.5)
      ? { op: 'draft', profile: draftProfile(), files: draftFiles() }
      : {
          op: 'disclosure',
          level: pick(['required', 'recommended', 'off', 'required', 'recommended', undefined]),
          files: discFiles(),
          facts: discFacts(),
        };
  }
  switch (int(5)) {
    case 0:
      return { op: 'color', files: files(), allow: pick(ALLOW) };
    case 1:
      return { op: 'placeholder', files: files(), pages: pages(), allow: pick(ALLOW) };
    case 2:
      return { op: 'aux', aux: aux() };
    default:
      return { op: 'mainend', pages: chance(0.8) ? pages() : [], aux: chance(0.6) ? aux() : '' };
  }
}

const ctxOf = (c) => ({ facts: c.facts, aux: c.aux });

function typescript(c) {
  switch (c.op) {
    case 'color':
      return leftoverColorProblems({ texFiles: c.files }, c.allow);
    case 'placeholder':
      return placeholderTextProblems({ texFiles: c.files, facts: { pages: c.pages } }, c.allow);
    case 'aux':
      return [...parseAuxLabels(c.aux)].map(([name, label]) => ({ name, label }));
    case 'pagelimit':
      return pageLimitProblems(c.profile, ctxOf(c));
    case 'pagetext':
      return pageLimitText(c.profile, ctxOf(c)) ?? null;
    case 'papersize':
      return paperSizeProblems(c.profile, ctxOf(c));
    case 'margins':
      return marginProblems(c.profile, ctxOf(c));
    case 'draft':
      return draftLeftoverProblems(c.profile, { texFiles: c.files });
    case 'sections':
      return requiredSectionProblems(c.sections, { texFiles: c.files, facts: c.facts });
    case 'checklist':
      return checklistProblems(c.spec, { texFiles: c.files, facts: c.facts });
    case 'reviews':
      return reviewRecordProblems(c.profile, { files: c.paths, reviewRounds: c.rounds });
    case 'stale':
      return staleProfileProblems(c.profile, new Date(c.now));
    case 'pastedition':
      return pastEditionLimits(c.profile, new Date(c.now), c.problems);
    case 'roundtext':
      return roundNamesReviewers(c.text);
    case 'roundfile':
      return isReviewRoundFile(c.path);
    case 'reviewpaths':
      return reviewRecordPaths(c.paths);
    case 'arxiv':
      return arxivProblems({
        texFiles: c.files,
        files: c.paths,
        main: c.main,
        log: c.log,
        bbl: c.bbl,
      });
    case 'figalt':
      return figureAltSourceProblems(c.files, c.severity);
    case 'links':
      return anonymityLinkProblems({ texFiles: c.files, facts: c.facts, repoOwners: c.owners });
    case 'layout':
      return layoutProblems(c.profile, { texFiles: c.files, main: c.main });
    case 'anonymity':
      return anonymityProblems({ texFiles: c.files, facts: c.facts }, c.profile);
    case 'disclosure':
      return disclosureProblems(c.level, { texFiles: c.files, facts: c.facts });
    default:
      return inferMainTextEnd({ facts: { pages: c.pages }, aux: c.aux });
  }
}

const cases = Array.from({ length: rounds }, makeCase);
const expected = cases.map((c) => JSON.parse(JSON.stringify(typescript(c) ?? null)));

if (capture) {
  const file = join(ROOT, 'tests/golden/venue-checks/cases.json');
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(
    file,
    `${JSON.stringify(
      cases.slice(0, 800).map((input, i) => ({ input, output: expected[i] })),
      null,
      1,
    )}\n`,
  );
  console.log(`checks-fuzz: wrote 800 cases to ${file}`);
  process.exit(0);
}

const run = spawnSync(bin, { input: JSON.stringify(cases), encoding: 'utf8', maxBuffer: 1 << 28 });
if (run.status !== 0) {
  console.error(`checks-fuzz: ${bin} failed\n${run.stderr}`);
  process.exit(1);
}
const got = JSON.parse(run.stdout);
for (let i = 0; i < cases.length; i++) {
  const a = JSON.stringify(sortKeys(expected[i]));
  const b = JSON.stringify(sortKeys(got[i]));
  if (a !== b) {
    console.error(
      `checks-fuzz: divergence in case ${i}\ninput: ${JSON.stringify(cases[i]).slice(0, 2000)}\nts:   ${a.slice(0, 1000)}\nrust: ${b.slice(0, 1000)}`,
    );
    process.exit(1);
  }
}
console.log(`checks-fuzz: ${cases.length} cases agree`);

function sortKeys(v) {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === 'object')
    return Object.fromEntries(
      Object.keys(v)
        .sort()
        .map((k) => [k, sortKeys(v[k])]),
    );
  return v;
}
