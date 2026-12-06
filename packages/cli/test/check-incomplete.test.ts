/**
 * A check that never saw the document (no log, no PDF) must not say PASS. Until 4.1 an
 * unbuilt project printed PASS and exited 0 with build, output and accessibility
 * skipped, because the references and the sources had no problem.
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { reportStatus } from '@overfull/core';
import { describe, expect, it } from 'vitest';
import { exitCodeFor, runCheck } from '../src/check.js';
import { main } from '../src/main.js';
import { memIo, tempCopy, tempDir } from './helpers.js';

/** A paper with a clean bibliography that was never built. */
function unbuilt(): string {
  const dir = tempDir();
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n\\begin{document}\nText~\\cite{a}.\n\\bibliography{refs}\n\\end{document}\n',
  );
  writeFileSync(join(dir, 'refs.bib'), '@misc{a, title = {A title}, year = {2020}}\n');
  return dir;
}

/** Offline, with the arXiv profile: its venue rules read the sources, so the venue check runs. */
const check = (cwd: string, checks?: string[], profile = 'arxiv') =>
  runCheck({
    cwd,
    offline: true,
    profile,
    ...(checks ? { checks: checks as never } : {}),
    env: { PATH: process.env.PATH },
  });

describe('a run that never saw the document', () => {
  it('is incomplete, not a pass, and exits 1', async () => {
    const report = await check(unbuilt());
    expect(report.status).toBe('incomplete');
    expect(exitCodeFor(report, 'error')).toBe(1);
    expect(exitCodeFor(report, 'never')).toBe(0);
  });

  it('says so in the terminal and in Markdown', async () => {
    const dir = unbuilt();
    const io = memIo(dir);
    expect(await main(['check', '--offline', '--profile', 'arxiv'], io)).toBe(1);
    expect(io.stdoutText()).toContain('INCOMPLETE');
    expect(io.stdoutText()).not.toContain('PASS');
    expect(io.stdoutText()).toContain('The PDF and the log were not checked: No main.log');
    const md = memIo(dir);
    await main(['check', '--offline', '--profile', 'arxiv', '--markdown'], md);
    expect(md.stdoutText()).toContain('## Overfull preflight: INCOMPLETE');
  });

  it('is a pass when only the source checks were asked for', async () => {
    const report = await check(unbuilt(), ['references', 'venue']);
    expect(report.status).toBe('pass');
  });

  it('with no venue rules and no lookups, nothing was checked', async () => {
    // Generic sets no venue rule, so its venue check has nothing to pass.
    const report = await check(unbuilt(), undefined, 'generic');
    const venue = report.checks.find((c) => c.check === 'venue');
    expect(venue?.status).toBe('skipped');
    expect(venue?.skippedReason).toMatch(/Generic profile sets no page limit.*choose a venue/);
    expect(report.status).toBe('skipped');
    expect(exitCodeFor(report, 'error')).toBe(1);
    const sources = await check(unbuilt(), ['references', 'venue'], 'generic');
    expect(sources.status).toBe('skipped');
  });

  it('is not incomplete when the document was built', async () => {
    const report = await check(tempCopy('project'));
    expect(report.checks.find((c) => c.check === 'build')?.status).not.toBe('skipped');
    expect(report.status).not.toBe('incomplete');
  });
});

describe('reportStatus', () => {
  const ran = (check: string, status: 'pass' | 'warn' | 'fail') =>
    ({ check, status, problems: [] }) as never;
  const skippedCheck = (check: string) =>
    ({ check, status: 'skipped', problems: [], skippedReason: 'No main.log' }) as never;

  it('a failure still wins over incomplete', () => {
    expect(
      reportStatus([
        skippedCheck('build'),
        skippedCheck('output'),
        skippedCheck('accessibility'),
        ran('references', 'fail'),
      ]),
    ).toBe('fail');
  });

  it('a warning does not hide that the document was not checked', () => {
    expect(
      reportStatus([skippedCheck('build'), skippedCheck('output'), ran('venue', 'warn')]),
    ).toBe('incomplete');
  });

  it('one document check that ran is enough', () => {
    expect(reportStatus([ran('build', 'pass'), skippedCheck('output'), ran('venue', 'pass')])).toBe(
      'pass',
    );
  });
});
