/** reviewer-flagged-reference: open proofback notes on doubtful references. */
import { describe, expect, it } from 'vitest';
import { parseBib } from '../src/bib/index.js';
import { refsCheck } from '../src/refs/index.js';
import type { RefResult } from '../src/refs/types.js';

const bib = '@article{good, title={A}}\n@article{bad, title={B}}\n';
const entries = parseBib(bib).map((e) => ({ ...e, file: 'refs.bib' }));
const results: RefResult[] = [
  { key: 'good', status: 'verified' },
  { key: 'bad', status: 'not-found' },
];
const tex = [
  {
    path: 'main.tex',
    content: 'Intro.\nSee \\cite{good} here.\nAnd \\citep{good,bad} there.\nEnd.\n',
  },
];
const round = (items: unknown[]) => [
  { path: '.proofback/rounds/r1.json', text: JSON.stringify({ round: {}, items }) },
];
const item = (line: number, status = 'open', file = 'main.tex') => ({
  status,
  author: 'Jane Doe',
  body: 'secret reviewer text',
  target: { file, line, end_line: line },
});

const run = (rounds: ReturnType<typeof round>) =>
  refsCheck(results, { entries, texFiles: tex, reviewRounds: rounds }).problems.filter(
    (p) => p.rule === 'reviewer-flagged-reference',
  );

describe('reviewer-flagged-reference', () => {
  it('warns on an open note whose line cites a doubtful key, and never prints reviewer text', () => {
    const p = run(round([item(3)]));
    expect(p).toHaveLength(1);
    expect(p[0]).toMatchObject({
      severity: 'warning',
      location: { file: 'main.tex', line: 3 },
      data: { key: 'bad', status: 'not-found' },
    });
    expect(JSON.stringify(p)).not.toMatch(/Jane|secret/);
  });

  it('ignores verified keys, settled notes and lines without a cite', () => {
    expect(run(round([item(2)]))).toEqual([]);
    expect(run(round([item(3, 'done'), item(3, 'wontfix')]))).toEqual([]);
    expect(run(round([item(1)]))).toEqual([]);
  });

  it('finds the entry a note on the .bib file points to, and reads `discuss` as open', () => {
    const line = entries.find((e) => e.key === 'bad')?.line as number;
    const p = run(round([item(line, 'discuss', 'refs.bib')]));
    expect(p.map((x) => x.data?.key)).toEqual(['bad']);
  });

  it('is silent offline and for unreadable round files', () => {
    const offline = results.map((r) => ({
      ...r,
      status: 'unverifiable' as const,
      reason: 'offline',
    }));
    expect(
      refsCheck(offline, {
        entries,
        texFiles: tex,
        reviewRounds: round([item(3)]),
      }).problems.filter((p) => p.rule === 'reviewer-flagged-reference'),
    ).toEqual([]);
    expect(run([{ path: '.proofback/rounds/x.json', text: '{not json' }])).toEqual([]);
  });
});
