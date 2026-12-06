/**
 * The browser check picks the venue from the uploaded sources, as `overfull check` does
 * without overfull.yml, and never shows a venue "pass" for a profile that has no venue
 * rules. A .bib checked alone gets a headline about the references.
 */
import type { CheckResult, Report } from '@overfull/core';
import { describe, expect, it } from 'vitest';
import { stampOf } from '../src/lib/sheet';
import {
  chooseProfile,
  DETECT_PROFILE,
  type Loaded,
  runBrowserCheck,
} from '../src/scripts/pipeline';

const tex = (name: string, text: string): Loaded => ({ name, kind: 'tex', text });
const noPdfjs = async () => {
  throw new Error('no PDF in this test');
};

const ICLR = [
  '\\documentclass{article}',
  '\\usepackage{iclr2027_conference,times}',
  '\\begin{document}',
  'Text.',
  '\\end{document}',
].join('\n');

describe('chooseProfile', () => {
  it('keeps the profile chosen in the menu', () => {
    expect(chooseProfile('thesis', [tex('main.tex', ICLR)], [])).toEqual({ id: 'thesis' });
  });

  it('detects a venue from \\usepackage, or from a style file in the project', () => {
    const fromSource = chooseProfile(DETECT_PROFILE, [tex('main.tex', ICLR)], ['main.tex']);
    expect(fromSource.id).toBe('iclr-2027');
    expect(fromSource.how).toMatch(/style file of the "iclr-2027" venue/);
    const fromFile = chooseProfile(
      DETECT_PROFILE,
      [tex('main.tex', '\\documentclass{article}\n')],
      ['paper/main.tex', 'paper/iclr2027_conference.sty'],
    );
    expect(fromFile.id).toBe('iclr-2027');
  });

  it('ignores a commented-out \\usepackage', () => {
    const r = chooseProfile(
      DETECT_PROFILE,
      [tex('main.tex', '\\documentclass{article}\n% \\usepackage{iclr2027_conference}\n')],
      [],
    );
    expect(r.id).toBe('generic');
  });

  it('takes a chaptered report as a thesis, and nothing else as Generic', () => {
    const thesis = chooseProfile(
      DETECT_PROFILE,
      [
        tex(
          'thesis.tex',
          '\\documentclass{report}\n\\begin{document}\\chapter{One}\\end{document}',
        ),
      ],
      [],
    );
    expect(thesis.id).toBe('thesis');
    expect(chooseProfile(DETECT_PROFILE, [], ['refs.bib'])).toEqual({ id: 'generic' });
  });
});

describe('runBrowserCheck with the detected venue', () => {
  it('runs the detected venue’s rules and says how it was found', async () => {
    const result = await runBrowserCheck([tex('main.tex', ICLR)], {
      profile: DETECT_PROFILE,
      online: false,
      target: 'main.tex',
      loadPdfjs: noPdfjs,
    });
    expect(result?.profile).toMatchObject({ id: 'iclr-2027', name: 'ICLR 2027' });
    expect(result?.profile.how).toBeTruthy();
    const venue = result?.report.checks.find((c) => c.check === 'venue');
    expect(venue?.summary).toContain('profile iclr-2027');
  });

  it('on Generic, the venue is not checked rather than passed', async () => {
    const result = await runBrowserCheck(
      [tex('main.tex', '\\documentclass{article}\n\\begin{document}Hi\\end{document}\n')],
      { profile: DETECT_PROFILE, online: false, target: 'main.tex', loadPdfjs: noPdfjs },
    );
    expect(result?.profile.id).toBe('generic');
    const venue = result?.report.checks.find((c) => c.check === 'venue');
    expect(venue?.status).toBe('skipped');
    expect(venue?.skippedReason).toMatch(/choose a venue profile/);
    expect(result?.report.status).not.toBe('pass');
  });
});

describe('stampOf', () => {
  const check = (name: string, status: CheckResult['status']): CheckResult => ({
    check: name as CheckResult['check'],
    status,
    problems: [],
  });
  const report = (status: Report['status'], checks: CheckResult[]): Report => ({
    tool: 'overfull',
    version: '0',
    status,
    checks,
  });
  const others = ['build', 'output', 'accessibility', 'venue'].map((c) => check(c, 'skipped'));

  it('is about the references when they are all that ran', () => {
    expect(stampOf(report('incomplete', [check('references', 'pass'), ...others]))).toEqual({
      status: 'pass',
      text: 'References OK',
    });
    expect(stampOf(report('incomplete', [check('references', 'warn'), ...others])).text).toBe(
      'References: corrections',
    );
    expect(stampOf(report('fail', [check('references', 'fail'), ...others])).text).toBe(
      'References: revise',
    );
  });

  it('is the overall status otherwise', () => {
    const r = report('incomplete', [check('references', 'pass'), check('venue', 'pass')]);
    expect(stampOf(r)).toEqual({ status: 'incomplete', text: 'Partly proofed: no PDF' });
    expect(stampOf(report('skipped', others)).text).toBe('Nothing to proof');
  });
});
