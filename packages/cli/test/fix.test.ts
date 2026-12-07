import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { main } from '../src/main.js';
import { memIo, tempDir } from './helpers.js';

const corpus = (id: string) => new URL(`../../../corpus/${id}/`, import.meta.url);

/** A project folder made of one corpus case (its main.tex and the log LaTeX wrote). */
function project(id: string): string {
  const dir = tempDir();
  for (const f of ['main.tex', 'main.log']) cpSync(new URL(f, corpus(id)), join(dir, f));
  return dir;
}

const git = (dir: string, ...args: string[]) =>
  execFileSync('git', ['-c', 'user.email=a@b.c', '-c', 'user.name=t', ...args], { cwd: dir });

describe('overfull fix', () => {
  it('previews by default and writes nothing', async () => {
    const dir = project('ampersand-in-text');
    const before = readFileSync(join(dir, 'main.tex'), 'utf8');
    const io = memIo(dir);
    expect(await main(['fix'], io)).toBe(0);
    expect(io.stdoutText()).toContain(
      '-This work was funded by the Research & Development office.',
    );
    expect(io.stdoutText()).toContain(
      '+This work was funded by the Research \\& Development office.',
    );
    expect(io.stdoutText()).toContain('Nothing was written');
    expect(readFileSync(join(dir, 'main.tex'), 'utf8')).toBe(before);
  });

  it('--json lists the patches, what was skipped and what remains', async () => {
    const dir = project('underscore-in-text');
    const io = memIo(dir);
    expect(await main(['fix', '--json'], io)).toBe(0);
    const out = JSON.parse(io.stdoutText());
    expect(out).toMatchObject({ applied: false, remaining: 0, skipped: [] });
    expect(out.patches).toMatchObject([
      { rule: 'missing-dollar', file: 'main.tex', line: 4, applied: false },
    ]);
  });

  it('--apply outside git saves main.tex.orig and writes the corpus fixed.tex', async () => {
    const dir = project('ampersand-in-text');
    const was = readFileSync(join(dir, 'main.tex'), 'utf8');
    const io = memIo(dir);
    expect(await main(['fix', '--apply'], io)).toBe(0);
    expect(readFileSync(join(dir, 'main.tex'), 'utf8')).toBe(
      readFileSync(new URL('fixed.tex', corpus('ampersand-in-text')), 'utf8'),
    );
    expect(readFileSync(join(dir, 'main.tex.orig'), 'utf8')).toBe(was);
  });

  it('--apply in a clean git work tree writes without a copy; a dirty file is refused', async () => {
    const dir = project('underscore-in-text');
    git(dir, 'init', '-q');
    git(dir, 'add', '.');
    git(dir, 'commit', '-qm', 'x');
    writeFileSync(join(dir, 'main.tex'), `${readFileSync(join(dir, 'main.tex'), 'utf8')}% edit\n`);
    const refused = memIo(dir);
    await expect(main(['fix', '--apply'], refused)).resolves.toBe(2);
    expect(refused.stderrText()).toContain('uncommitted changes');
    git(dir, 'commit', '-qam', 'y');
    const io = memIo(dir);
    expect(await main(['fix', '--apply'], io)).toBe(0);
    expect(readFileSync(join(dir, 'main.tex'), 'utf8')).toContain('output\\_file.csv');
    expect(existsSync(join(dir, 'main.tex.orig'))).toBe(false);
  });

  it('--force writes over uncommitted changes', async () => {
    const dir = project('underscore-in-text');
    git(dir, 'init', '-q');
    git(dir, 'add', '.');
    git(dir, 'commit', '-qm', 'x');
    writeFileSync(join(dir, 'main.tex'), `${readFileSync(join(dir, 'main.tex'), 'utf8')}% edit\n`);
    expect(await main(['fix', '--apply', '--force'], memIo(dir))).toBe(0);
    expect(readFileSync(join(dir, 'main.tex'), 'utf8')).toContain('output\\_file.csv');
  });

  it('exits 1 and says so when the errors have no mechanical fix', async () => {
    const dir = project('undefined-control-sequence');
    const io = memIo(dir);
    expect(await main(['fix'], io)).toBe(1);
    expect(io.stdoutText()).toContain('Nothing to fix by machine');
    expect(io.stdoutText()).toContain('no mechanical fix');
  });

  it('--rule limits the run, and usage mistakes exit 2', async () => {
    const dir = project('ampersand-in-text');
    const io = memIo(dir);
    expect(await main(['fix', '--rule', 'missing-dollar'], io)).toBe(0);
    expect(io.stdoutText()).toContain('Nothing to fix by machine');
    expect(await main(['fix', '--force'], memIo(dir))).toBe(2);
    expect(await main(['fix', 'main.tex'], memIo(dir))).toBe(2);
  });

  it('refuses when the file changed since the log was written', async () => {
    const dir = project('ampersand-in-text');
    const io = memIo(dir);
    // The log points at line 3; with the file shortened there is no `&` there to fix.
    writeFileSync(join(dir, 'main.tex'), '\\documentclass{article}\n');
    expect(await main(['fix', '--apply'], io)).toBe(1);
    expect(readFileSync(join(dir, 'main.tex'), 'utf8')).toBe('\\documentclass{article}\n');
  });

  it('--html shows the diff in a "Proposed fixes" section and writes nothing', async () => {
    const dir = project('ampersand-in-text');
    const before = readFileSync(join(dir, 'main.tex'), 'utf8');
    const io = memIo(dir);
    expect(await main(['fix', '--html'], io)).toBe(0);
    const html = io.stdoutText();
    expect(html).toContain('<h2>Proposed fixes</h2>');
    expect(html).toContain(
      '<span class="add">+This work was funded by the Research \\&#38; Development',
    );
    expect(html).toContain('<span class="del">-This work');
    expect(readFileSync(join(dir, 'main.tex'), 'utf8')).toBe(before);
    expect(await main(['fix', '--html', '--json'], memIo(dir))).toBe(2);
  });

  it('check --html --with-fixes adds the section; --with-fixes alone is a usage error', async () => {
    const dir = project('ampersand-in-text');
    const io = memIo(dir);
    await main(['check', '--html', '--with-fixes', '--offline', '--checks', 'build'], io);
    expect(io.stdoutText()).toContain('Proposed fixes');
    const plain = memIo(dir);
    await main(['check', '--html', '--offline', '--checks', 'build'], plain);
    expect(plain.stdoutText()).not.toContain('Proposed fixes');
    expect(await main(['check', '--with-fixes', '--offline'], memIo(dir))).toBe(2);
  });
});
