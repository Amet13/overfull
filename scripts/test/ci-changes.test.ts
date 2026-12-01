/** .github/scripts/ci-changes.sh: which CI job groups a commit needs, from the files it changes. */
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const script = fileURLToPath(new URL('../../.github/scripts/ci-changes.sh', import.meta.url));

function repo(): { dir: string; base: string; commit: (files: string[]) => string } {
  const dir = mkdtempSync(join(tmpdir(), 'overfull-ci-changes-'));
  const git = (...args: string[]) =>
    execFileSync('git', ['-c', 'user.email=t@t', '-c', 'user.name=t', ...args], {
      cwd: dir,
      encoding: 'utf8',
    }).trim();
  git('init', '-q');
  writeFileSync(join(dir, 'README.md'), 'start\n');
  git('add', '.');
  git('commit', '-qm', 'start');
  const commit = (files: string[]) => {
    for (const f of files) {
      mkdirSync(dirname(join(dir, f)), { recursive: true });
      writeFileSync(join(dir, f), `${Math.random()}\n`);
    }
    git('add', '.');
    git('commit', '-qm', 'change');
    return git('rev-parse', 'HEAD');
  };
  return { dir, base: git('rev-parse', 'HEAD'), commit };
}

function groups(event: string, files: string[]): Record<string, boolean> {
  const r = repo();
  const head = r.commit(files);
  const out = execFileSync('bash', [script, event, r.base, head], {
    cwd: r.dir,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'ignore'],
  });
  return Object.fromEntries(
    out
      .trim()
      .split('\n')
      .map((l) => l.split('='))
      .map(([k, v]) => [k, v === 'true']),
  );
}

const ALL = { code: true, tex: true, corpus: true, site: true };

describe.skipIf(process.platform === 'win32')('ci-changes.sh', () => {
  it('a README or prose change needs only the website (and the Linux job, always)', () => {
    expect(groups('push', ['README.md'])).toEqual({
      code: false,
      tex: false,
      corpus: false,
      site: true,
    });
    expect(groups('pull_request', ['CONTRIBUTING.md'])).toEqual({
      code: false,
      tex: false,
      corpus: false,
      site: false,
    });
    expect(groups('push', ['docs/guide/faq.md']).site).toBe(true);
  });

  it('a CLI change needs code and tex but not the corpus', () => {
    expect(groups('pull_request', ['packages/cli/src/check.ts'])).toEqual({
      code: true,
      tex: true,
      corpus: false,
      site: false,
    });
  });

  it('a log rule or a corpus case needs the corpus', () => {
    expect(groups('push', ['packages/core/src/log/rules.ts'])).toEqual(ALL);
    expect(groups('push', ['corpus/overfull-box/main.tex']).corpus).toBe(true);
  });

  it('a lock file change needs everything but the corpus', () => {
    expect(groups('push', ['pnpm-lock.yaml'])).toEqual({
      code: true,
      tex: true,
      corpus: false,
      site: true,
    });
  });

  it('a change to ci.yml, a schedule, a manual run or an unknown base runs everything', () => {
    expect(groups('pull_request', ['.github/workflows/ci.yml'])).toEqual(ALL);
    expect(groups('schedule', ['README.md'])).toEqual(ALL);
    expect(groups('workflow_dispatch', ['README.md'])).toEqual(ALL);
    const r = repo();
    const head = r.commit(['README.md']);
    const run = (base: string) =>
      execFileSync('bash', [script, 'push', base, head], {
        cwd: r.dir,
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      });
    expect(run('0'.repeat(40))).toBe('code=true\ntex=true\ncorpus=true\nsite=true\n');
    expect(run('f'.repeat(40))).toBe('code=true\ntex=true\ncorpus=true\nsite=true\n');
  });

  it('ci.yml uses the groups, and macOS runs only on the schedule', () => {
    const ci = execFileSync(
      'cat',
      [fileURLToPath(new URL('../../.github/workflows/ci.yml', import.meta.url))],
      {
        encoding: 'utf8',
      },
    );
    expect(ci).toContain("needs.changes.outputs.corpus == 'true'");
    expect(ci).toContain("needs.changes.outputs.site == 'true'");
    expect(ci).toContain(
      `fromJSON('["macos-26", "windows-2025"]') || fromJSON('["windows-2025"]')`,
    );
  });
});
