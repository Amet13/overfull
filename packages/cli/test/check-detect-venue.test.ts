/**
 * Without overfull.yml, check used the `generic` profile, which checks almost nothing: an
 * ICLR paper with no AI-use statement passed. It now assumes the profile `init --here`
 * would choose, from the venue's style files, and says so.
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { main } from '../src/main.js';
import { memIo, rules, tempDir } from './helpers.js';

function iclrPaper(): string {
  const dir = tempDir();
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n\\usepackage{iclr2027_conference}\n\\begin{document}\nText.\n\\end{document}\n',
  );
  return dir;
}

const check = (cwd: string, profile?: string) =>
  runCheck({
    cwd,
    offline: true,
    checks: ['venue'],
    ...(profile ? { profile } : {}),
    env: { PATH: process.env.PATH },
  });

describe('check without overfull.yml', () => {
  it('assumes the venue of the style file and runs its rules', async () => {
    const report = await check(iclrPaper());
    expect(report.assumed?.profile).toBe('iclr-2027');
    expect(report.assumed?.profileHow).toContain('style file of the "iclr-2027" venue');
    expect(rules(report)).toContain('disclosure-missing');
  });

  it('says which profile it assumed and why', async () => {
    const io = memIo(iclrPaper());
    await main(['check', '--checks', 'venue', '--offline'], io);
    expect(io.stderrText()).toContain(
      'profile iclr-2027 (the project uses a style file of the "iclr-2027" venue)',
    );
  });

  it('keeps generic when no venue style file is used, and says so', async () => {
    const dir = tempDir();
    writeFileSync(
      join(dir, 'main.tex'),
      '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n',
    );
    const report = await check(dir);
    expect(report.assumed?.profile).toBe('generic');
    expect(report.assumed?.profileHow).toContain('no known venue style file');
  });

  it('a --profile flag or an overfull.yml decides; nothing is detected', async () => {
    const flagged = await check(iclrPaper(), 'generic');
    expect(flagged.assumed?.profile).toBe('generic');
    expect(flagged.assumed?.profileHow).toBeUndefined();
    expect(rules(flagged)).not.toContain('disclosure-missing');

    const dir = iclrPaper();
    writeFileSync(join(dir, 'overfull.yml'), 'main: main.tex\n');
    const configured = await check(dir);
    expect(configured.assumed).toBeUndefined();
    expect(rules(configured)).not.toContain('disclosure-missing');
  });
});
