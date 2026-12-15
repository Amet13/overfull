/** .github/scripts/ci-changes.sh: which CI job groups a commit needs, from the files it changes. */
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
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

const FOUR = ['code', 'tex', 'corpus', 'site'];

/** The four original groups (or every group with `all`). */
function groups(event: string, files: string[], all = false): Record<string, boolean> {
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
      .map(([k, v]) => [k, v === 'true'])
      .filter(([k]) => all || FOUR.includes(k as string)),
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

  it('a CLI change needs code, tex and the site but not the corpus', () => {
    expect(groups('pull_request', ['crates/overfull-cli/src/check.rs'])).toEqual({
      code: true,
      tex: true,
      corpus: false,
      site: true,
    });
  });

  it('a log rule or a corpus case needs the corpus', () => {
    expect(groups('push', ['crates/overfull-log/src/rules.rs'])).toEqual(ALL);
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
    const everything =
      'code=true\ntex=true\ncorpus=true\nsite=true\nrust=true\nwindows=true\narm64=true\n';
    expect(run('0'.repeat(40))).toBe(everything);
    expect(run('f'.repeat(40))).toBe(everything);
  });

  it('the Rust, Windows and arm64 groups follow their own paths', () => {
    const only = (files: string[], key: string) =>
      Object.entries(groups('pull_request', files, true))
        .filter(([, v]) => v)
        .map(([k]) => k)
        .includes(key);
    expect(only(['crates/overfull-log/src/lib.rs'], 'rust')).toBe(true);
    expect(only(['npm/bin/overfull.js'], 'rust')).toBe(true);
    expect(only(['README.md'], 'rust')).toBe(false);
    expect(only(['install.ps1'], 'windows')).toBe(true);
    expect(only(['crates/overfull-cli/src/check.rs'], 'windows')).toBe(false);
    expect(only(['docker/Dockerfile'], 'arm64')).toBe(true);
    expect(only(['crates/overfull-cli/src/check.rs'], 'arm64')).toBe(false);
  });

  it('ci.yml uses the groups, and macOS runs only on the schedule', () => {
    const ci = readFileSync(new URL('../../.github/workflows/ci.yml', import.meta.url), 'utf8');
    expect(ci).toContain("needs.changes.outputs.corpus == 'true'");
    expect(ci).toContain("needs.changes.outputs.site == 'true'");
    expect(ci).toContain(
      `fromJSON('["macos-26", "windows-2025"]') || fromJSON('["windows-2025"]')`,
    );
    expect(ci).toContain("needs.changes.outputs.rust == 'true'");
  });
});
