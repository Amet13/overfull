/** The browser check runs review-records-in-source on an unpacked project (issue 131). */
import { describe, expect, it } from 'vitest';
import { runBrowserCheck } from '../src/scripts/pipeline';
import { selectPaths } from '../src/scripts/zip';
import { hasWasm } from './wasm';

describe('review records in the browser check', () => {
  it('keeps .proofback/ paths when cleaning a project, and still drops other dot-folders', () => {
    const { kept } = selectPaths([
      'paper/main.tex',
      'paper/.proofback/rounds/r1.json',
      'paper/.git/config',
      'paper/.DS_Store',
    ]);
    expect(kept.map((k) => k.path)).toEqual(['main.tex', '.proofback/rounds/r1.json']);
  });

  it.skipIf(!hasWasm)(
    'reports the paths it is given, and the round file decides the severity',
    async () => {
      const run = (profile: string) =>
        runBrowserCheck(
          [
            {
              name: 'main.tex',
              kind: 'tex',
              text: '\\documentclass{article}\\begin{document}x\\end{document}',
            },
          ],
          {
            profile,
            online: false,
            target: 'paper.zip',
            project: {
              paths: ['main.tex', '.proofback/rounds/r1.json', 'notes/response.md'],
              reviewRounds: [
                {
                  path: '.proofback/rounds/r1.json',
                  text: JSON.stringify({
                    round: { anonymized: false },
                    items: [{ author: 'Jane Doe' }],
                  }),
                },
              ],
            },
          },
        );
      const problems = async (profile: string) =>
        (await run(profile))?.report.checks
          .flatMap((c) => c.problems)
          .filter((p) => p.rule === 'review-records-in-source')
          .map((p) => [p.location?.file, p.severity]);
      expect(await problems('arxiv')).toEqual([
        ['.proofback/', 'warning'],
        ['notes/response.md', 'warning'],
      ]);
      expect(await problems('aaai-2027')).toEqual([
        ['.proofback/', 'error'],
        ['notes/response.md', 'warning'],
      ]);
    },
  );
});
