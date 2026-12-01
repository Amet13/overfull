/**
 * Source locations for PDF findings (issue 132) with proofback's locator and real
 * fixtures built by TeX Live (`latexmk -pdf -synctex=1` in the slim image):
 *   fixtures/locate/ref        an unresolved \ref in sections/method.tex, line 5
 *   fixtures/locate/twocolumn  a two-column page with a line in the right margin,
 *                              sections/body.tex line 8
 */
import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { locateProblems, type Report, resolveProfile, venueCheck } from '@overfull/core';
import { afterEach, describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { loadProofback, proofbackLocator } from '../src/locator.js';
import { readPdfFacts } from '../src/pdf.js';

const fixture = (name: string) =>
  fileURLToPath(new URL(`./fixtures/locate/${name}`, import.meta.url));
const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
function copy(name: string, drop: string[] = []): string {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-locate-'));
  dirs.push(dir);
  cpSync(fixture(name), dir, { recursive: true });
  for (const f of drop) rmSync(join(dir, f));
  return dir;
}
const check = (cwd: string, extra = {}) =>
  runCheck({
    cwd,
    checks: ['output'],
    offline: true,
    verapdf: false,
    env: { PATH: process.env.PATH },
    ...extra,
  });
const problem = (r: Report, rule: string) =>
  r.checks.flatMap((c) => c.problems).find((p) => p.rule === rule);

describe('locator: PDF findings get a source file and line', () => {
  it('an unresolved \\ref in sections/method.tex', async () => {
    const r = await check(copy('ref'));
    const loc = problem(r, 'pdf-unresolved-reference')?.location;
    // The ?? is on line 5; `exact` also gives the columns of the matched text.
    expect(loc).toMatchObject({ file: 'sections/method.tex', line: 5, page: 1 });
    expect(loc?.column).toBeGreaterThan(0);
    expect(problem(r, 'pdf-source-unlocated')).toBeUndefined();
  });

  it('without the SyncTeX file: the same report as before, plus one info note', async () => {
    const without = await check(copy('ref', ['main.synctex.gz']));
    const before = await check(copy('ref', ['main.synctex.gz']), { locator: null });
    const notes = without.checks
      .flatMap((c) => c.problems)
      .filter((p) => p.rule === 'pdf-source-unlocated');
    expect(notes).toHaveLength(1);
    expect(notes[0]).toMatchObject({
      severity: 'info',
      data: { missing: 'no SyncTeX file (main.synctex.gz)' },
    });
    const strip = (r: Report) =>
      JSON.stringify({
        ...r,
        checks: r.checks.map((c) => ({
          ...c,
          problems: c.problems.filter((p) => p.rule !== 'pdf-source-unlocated'),
        })),
      });
    expect(strip(without)).toBe(strip(before));
    expect(problem(without, 'pdf-unresolved-reference')?.location).toEqual({ page: 1 });
    expect(without.status).toBe(before.status);
  });

  it('without the locator: one info note that names it; --synctex finds a moved file', async () => {
    const dir = copy('ref');
    const r = await check(dir, { locator: async () => undefined });
    expect(problem(r, 'pdf-source-unlocated')?.data).toEqual({
      missing: 'proofback is not installed',
    });
    cpSync(join(dir, 'main.synctex.gz'), join(dir, 'other.synctex.gz'));
    rmSync(join(dir, 'main.synctex.gz'));
    const moved = await check(dir, { synctex: join(dir, 'other.synctex.gz') });
    expect(problem(moved, 'pdf-unresolved-reference')?.location?.file).toBe('sections/method.tex');
  });

  it('a locator that throws: one note, without the error text', async () => {
    const r = await check(copy('ref'), {
      locator: async () => ({
        locate: () => {
          throw new Error('secret line from sections/method.tex');
        },
      }),
    });
    const note = problem(r, 'pdf-source-unlocated');
    expect(note?.data).toEqual({ missing: 'the locator failed' });
    expect(JSON.stringify(r)).not.toContain('secret line');
    expect(problem(r, 'pdf-unresolved-reference')?.location).toEqual({ page: 1 });
  });

  it('a two-column page: text-outside-block points to the line in the margin', async () => {
    const dir = fixture('twocolumn');
    const facts = await readPdfFacts(join(dir, 'main.pdf'));
    const page = facts.pages[0];
    const box = page?.textBox;
    expect(page?.textEdges?.right?.text).toMatch(/very long identifier/);
    // A block that ends 20 mm left of the overflowing line, as a venue profile records it.
    const profile = {
      ...resolveProfile('generic'),
      textBlock: {
        leftMm: box?.leftMm ?? 0,
        widthMm: (box?.rightMm ?? 0) - (box?.leftMm ?? 0) - 20,
      },
    };
    const result = venueCheck(profile, { facts });
    const report: Report = {
      tool: 'overfull',
      version: '0',
      status: result.status,
      checks: [result],
    };
    const pb = await loadProofback();
    if (!pb) throw new Error('proofback (an optional dependency) is not installed');
    const sources = Object.fromEntries(
      ['main.tex', ...readdirSync(join(dir, 'sections')).map((f) => `sections/${f}`)].map((f) => [
        f,
        readFileSync(join(dir, f), 'utf8'),
      ]),
    );
    const placed = await locateProblems(
      report,
      proofbackLocator(
        pb,
        new Uint8Array(readFileSync(join(dir, 'main.pdf'))),
        new Uint8Array(readFileSync(join(dir, 'main.synctex.gz'))),
        sources,
      ),
    );
    expect(placed).toBe(1);
    const p = problem(report, 'text-outside-block');
    expect(p?.location).toMatchObject({ file: 'sections/body.tex', line: 8, page: 1 });
  });
});
