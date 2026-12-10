import { execFileSync } from 'node:child_process';
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  writeFileSync,
} from 'node:fs';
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

describe('overfull pack --verify', () => {
  function withEngine(script: string): string {
    const bin = tempDir();
    const p = join(bin, 'pdflatex');
    writeFileSync(p, `#!/bin/sh\n${script}\n`);
    chmodSync(p, 0o755);
    return bin;
  }
  const env = (bin: string) => ({ PATH: `${bin}:${process.env.PATH}` });

  it.skipIf(process.platform === 'win32')(
    'compiles the unpacked archive twice and reports success',
    async () => {
      const dir = project();
      const bin = withEngine('test -f main.bbl || exit 3\n: > main.pdf');
      const io = memIo(dir, env(bin));
      expect(await main(['pack', '--verify', '--json'], io)).toBe(0);
      const out = JSON.parse(io.stdoutText());
      expect(out.verify).toMatchObject({ ok: true, command: 'pdflatex main.tex', passes: 2 });
    },
  );

  it.skipIf(process.platform === 'win32')(
    'fails with the engine error when the archive does not build alone',
    async () => {
      const dir = project();
      const bin = withEngine(
        'echo "./main.tex:4: Emergency stop."; echo "! LaTeX Error: File x.sty not found."; exit 1',
      );
      const io = memIo(dir, env(bin));
      expect(await main(['pack', '--verify'], io)).toBe(1);
      expect(io.stderrText()).toContain('Verification failed');
      expect(io.stderrText()).toContain('x.sty');
    },
  );

  it.skipIf(process.platform === 'win32')(
    'then runs check --profile arxiv on the rebuilt archive',
    async () => {
      const dir = project();
      const bin = withEngine(
        'test -f main.bbl || exit 3\n: > main.pdf\nprintf "This is pdfTeX\\n" > main.log',
      );
      const io = memIo(dir, env(bin));
      const code = await main(['pack', '--verify', '--json'], io);
      const out = JSON.parse(io.stdoutText());
      expect(out.verify.ok).toBe(true);
      expect(out.verify.check.profile).toBe('arxiv');
      expect(typeof out.verify.check.status).toBe('string');
      expect(Array.isArray(out.verify.check.problems)).toBe(true);
      expect(code).toBe(out.verify.check.status === 'fail' ? 1 : 0);
    },
  );

  it('is a failed verification, not a crash, when pdflatex is missing', async () => {
    const dir = project();
    const io = memIo(dir, { PATH: tempDir() });
    expect(await main(['pack', '--verify', '--json'], io)).toBe(1);
    expect(JSON.parse(io.stdoutText()).verify.ok).toBe(false);
  });

  it('refuses --verify with --list', async () => {
    const io = memIo(project());
    expect(await main(['pack', '--verify', '--list'], io)).toBe(2);
  });
});

describe('overfull pack: author names in comments', () => {
  it('warns about the git user name and \\author names written in comments', async () => {
    const dir = project();
    writeFileSync(
      join(dir, 'main.tex'),
      '\\documentclass{article}\n\\author{Jane Doe}\n\\begin{document}\n% ask Jane Doe\n\\input{sections/a}\n\\end{document}\n',
    );
    writeFileSync(join(dir, 'sections/a.tex'), 'text % Sam Lee said so\n');
    writeFileSync(join(dir, '.git/config'), '[user]\n\tname = Sam Lee\n');
    const io = memIo(dir);
    expect(await main(['pack', '--list', '--json'], io)).toBe(0);
    const w = JSON.parse(io.stdoutText()).warnings.filter(
      (x: { rule: string }) => x.rule === 'comment-author-name',
    );
    expect(w.map((x: { path: string }) => x.path)).toEqual(['main.tex', 'sections/a.tex']);
  });

  it('is quiet with --strip-comments', async () => {
    const dir = project();
    writeFileSync(
      join(dir, 'main.tex'),
      '\\documentclass{article}\n\\author{Jane Doe}\n% ask Jane Doe\n\\input{sections/a}\n',
    );
    const io = memIo(dir);
    expect(await main(['pack', '--list', '--strip-comments', '--json'], io)).toBe(0);
    expect(JSON.parse(io.stdoutText()).warnings).toEqual([]);
  });
});
