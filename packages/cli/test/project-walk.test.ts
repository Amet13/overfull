/**
 * The project walk lists the files the venue checks read. A big folder that is not the
 * paper (a Python virtualenv, a data set) must neither hide the sources nor drop files
 * without saying so: until 4.1, a `.venv` with 5000 files sorted before `main.tex` used
 * up the file cap, the venue check read no source and passed.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { listProjectFiles, MAX_ENTRIES } from '../src/project.js';
import { rules, tempDir } from './helpers.js';

function fill(dir: string, count: number, ext = '.txt'): void {
  mkdirSync(dir, { recursive: true });
  for (let i = 0; i < count; i++) writeFileSync(join(dir, `f${i}${ext}`), '');
}

/** An arXiv paper whose only source-level problem (minted) sits in a chapter file. */
function paper(): string {
  const dir = tempDir();
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n\\begin{document}\n\\input{sections/intro}\n\\end{document}\n',
  );
  mkdirSync(join(dir, 'sections'));
  writeFileSync(join(dir, 'sections/intro.tex'), '\\usepackage{minted}\n');
  return dir;
}

const venue = (cwd: string) =>
  runCheck({
    cwd,
    checks: ['venue'],
    profile: 'arxiv',
    offline: true,
    env: { PATH: process.env.PATH },
  });

describe('listProjectFiles', () => {
  it('skips Python virtualenvs and caches, whatever their name', () => {
    const dir = tempDir();
    writeFileSync(join(dir, 'main.tex'), '');
    fill(join(dir, 'env/lib'), 3, '.py');
    writeFileSync(join(dir, 'env/pyvenv.cfg'), 'home = /usr/bin\n');
    fill(join(dir, 'scripts/__pycache__'), 2, '.pyc');
    writeFileSync(join(dir, 'scripts/plot.py'), '');
    expect(listProjectFiles(dir)).toEqual({
      files: ['main.tex', 'scripts/plot.py'],
      truncated: false,
    });
  });

  it('lists the folders nearest the top first and says when it stopped early', () => {
    const dir = tempDir();
    writeFileSync(join(dir, 'main.tex'), '');
    // A deep folder that sorts first, bigger than the walk's budget.
    fill(join(dir, 'a-data/deep/deeper'), 300);
    mkdirSync(join(dir, 'sections'));
    writeFileSync(join(dir, 'sections/intro.tex'), '');
    const { files, truncated } = listProjectFiles(dir, { maxEntries: 100 });
    expect(truncated).toBe(true);
    expect(files).toContain('main.tex');
    expect(files).toContain('sections/intro.tex');
  });
});

describe('the venue check reads the sources behind a big folder', () => {
  it('a .venv with thousands of files does not hide the chapters', async () => {
    const dir = paper();
    fill(join(dir, '.venv/lib/python3.13/site-packages'), 5100, '.py');
    writeFileSync(join(dir, '.venv/pyvenv.cfg'), 'home = /usr/bin\n');
    const report = await venue(dir);
    expect(rules(report)).toContain('arxiv-shell-escape');
    expect(rules(report)).not.toContain('project-files-truncated');
  });

  it('a data folder of 5000+ files does not hide the chapters', async () => {
    const dir = paper();
    fill(join(dir, 'data'), 5100, '.csv');
    expect(rules(await venue(dir))).toContain('arxiv-shell-escape');
  });

  it('warns when the walk stopped before the end of the project', async () => {
    const dir = paper();
    fill(join(dir, 'a-data/deep'), MAX_ENTRIES + 10);
    const report = await venue(dir);
    const problem = report.checks
      .flatMap((c) => c.problems)
      .find((p) => p.rule === 'project-files-truncated');
    expect(problem?.severity).toBe('warning');
    expect(report.status).toBe('warn');
  });
});
