import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { main } from '../src/main.js';
import { memIo, tempDir } from './helpers.js';

function project(): string {
  const dir = tempDir();
  mkdirSync(join(dir, 'sections'));
  mkdirSync(join(dir, '.git'));
  writeFileSync(
    join(dir, 'main.tex'),
    '\\documentclass{article}\n% secret note\n\\begin{document}\n\\input{sections/a} % trailing\n\\bibliography{refs}\n\\end{document}\n',
  );
  writeFileSync(join(dir, 'sections/a.tex'), 'Hello 100\\% sure.\n');
  writeFileSync(join(dir, 'sections/unused.tex'), 'unused\n');
  writeFileSync(join(dir, 'refs.bib'), '@misc{a,title={t}}\n');
  writeFileSync(join(dir, 'main.bbl'), '\\begin{thebibliography}{1}\\end{thebibliography}\n');
  writeFileSync(join(dir, 'main.aux'), 'x\n');
  writeFileSync(join(dir, '.git/config'), 'x\n');
  writeFileSync(
    join(dir, 'main.fls'),
    `PWD ${dir}\nINPUT /usr/share/texlive/article.cls\nINPUT main.tex\nINPUT sections/a.tex\nINPUT main.aux\nINPUT ${dir}/refs.bib\nOUTPUT main.pdf\n`,
  );
  return dir;
}

describe('overfull pack', () => {
  it('needs a build first', async () => {
    const dir = tempDir();
    writeFileSync(join(dir, 'main.tex'), '\\documentclass{article}\n');
    const io = memIo(dir);
    expect(await main(['pack'], io)).toBe(2);
    expect(io.stderrText()).toContain('overfull build');
  });

  it('--list prints the plan and writes nothing', async () => {
    const dir = project();
    const io = memIo(dir);
    expect(await main(['pack', '--list', '--json'], io)).toBe(0);
    const out = JSON.parse(io.stdoutText());
    expect(out.archive).toBeNull();
    expect(out.files).toEqual(['main.bbl', 'main.tex', 'sections/a.tex']);
    const left = Object.fromEntries(
      out.excluded.map((e: { path: string; reason: string }) => [e.path, e.reason]),
    );
    expect(left['refs.bib']).toBe('bibliography-in-bbl');
    expect(left['sections/unused.tex']).toBe('not-read');
    expect(existsSync(join(dir, 'overfull-pack.tar.gz'))).toBe(false);
  });

  it('writes an archive, optionally without comments', async () => {
    const dir = project();
    const io = memIo(dir);
    expect(await main(['pack', '--strip-comments', '--json'], io)).toBe(0);
    expect(JSON.parse(io.stdoutText()).strippedComments).toBe(1);
    const dest = mkdtempSync(join(tmpdir(), 'overfull-pack-test-'));
    execFileSync('tar', ['-xzf', join(dir, 'overfull-pack.tar.gz'), '-C', dest]);
    const text = readFileSync(join(dest, 'main.tex'), 'utf8');
    expect(text).not.toContain('secret');
    expect(text).toContain('\\input{sections/a}%');
    expect(readFileSync(join(dest, 'sections/a.tex'), 'utf8')).toBe('Hello 100\\% sure.\n');
    expect(existsSync(join(dest, 'main.aux'))).toBe(false);
    expect(existsSync(join(dest, '.git'))).toBe(false);
  });
});
