/** .github/scripts/automerge.sh with a fake gh: safety checks, behind main, what starts after a merge. */
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';
import { fakeGh, type Route, runScript } from './fake-gh.js';

const script = fileURLToPath(new URL('../../.github/scripts/automerge.sh', import.meta.url));
const SHA = 'a'.repeat(40);

interface Options {
  prs?: unknown[];
  checks?: { name: string; status?: string; conclusion?: string | null; suite?: number }[];
  behind?: number;
  files?: string[];
}

function automerge(o: Options = {}, env: Record<string, string> = {}) {
  const routes: Route[] = [
    {
      match: '^pr list',
      out: o.prs ?? [
        {
          number: 12,
          headRefOid: SHA,
          labels: [{ name: 'automerge' }],
          isCrossRepository: false,
          author: { login: 'app/github-actions' },
        },
      ],
    },
    {
      match: '^api repos/owner/repo/commits/a+/check-runs',
      out: {
        check_runs: (o.checks ?? [{ name: 'CI passed' }]).map((c) => ({
          name: c.name,
          status: c.status ?? 'completed',
          conclusion: c.conclusion === undefined ? 'success' : c.conclusion,
          check_suite: { id: c.suite ?? 1 },
        })),
      },
    },
    { match: '^api repos/owner/repo/compare/main\\.\\.\\.a+', out: { behind_by: o.behind ?? 0 } },
    {
      match: '^api repos/owner/repo/pulls/12/files',
      out: (o.files ?? ['crates/overfull-log/src/lib.rs']).map((filename) => ({ filename })),
    },
    {
      match: '^api repos/owner/repo/pulls/12/commits',
      out: [
        {
          author: { login: 'dependabot[bot]' },
          committer: { login: 'dependabot[bot]' },
          commit: { verification: { verified: true } },
        },
      ],
    },
    { match: '^issue list', out: [] },
  ];
  const gh = fakeGh(routes);
  const res = runScript(gh, script, ['automation/pins', SHA, '99'], env);
  expect(res.code, res.out).toBe(0);
  return { calls: gh.calls(), out: res.out };
}

const started = (calls: string[]) =>
  calls.filter((c) => c.startsWith('workflow run')).map((c) => c.split(' ')[2]);

describe.skipIf(process.platform === 'win32')('automerge.sh', () => {
  it('merges an up-to-date pull request whose checks passed', () => {
    const { calls } = automerge();
    expect(calls).toContain(`pr merge 12 --squash --delete-branch --match-head-commit ${SHA}`);
  });

  it('keeps the safety checks: label, same repository, author and head commit', () => {
    const pr = {
      number: 12,
      headRefOid: SHA,
      labels: [{ name: 'automerge' }],
      isCrossRepository: false,
      author: { login: 'app/github-actions' },
    };
    for (const bad of [
      { ...pr, labels: [] },
      { ...pr, isCrossRepository: true },
      { ...pr, author: { login: 'someone' } },
      { ...pr, headRefOid: 'b'.repeat(40) },
    ]) {
      const { calls } = automerge({ prs: [bad] });
      expect(calls.some((c) => c.startsWith('pr merge'))).toBe(false);
    }
  });

  it('does not merge while a check failed or is still running', () => {
    const failed = automerge({ checks: [{ name: 'Analyze', conclusion: 'failure' }] });
    expect(failed.calls.some((c) => c.startsWith('pr merge'))).toBe(false);
    expect(failed.out).toContain('Analyze');
    const pending = automerge({
      checks: [{ name: 'Analyze', status: 'in_progress', conclusion: null }],
    });
    expect(pending.calls.some((c) => c.startsWith('pr merge'))).toBe(false);
    expect(pending.out).toContain('waiting for');
  });

  it("ignores the calling run's own check suite", () => {
    const { calls } = automerge({
      checks: [{ name: 'automation', status: 'in_progress', suite: 99 }],
    });
    expect(calls).toContain(`pr merge 12 --squash --delete-branch --match-head-commit ${SHA}`);
  });

  it('merges a branch behind main as it is and never updates it', () => {
    const { calls } = automerge({ behind: 3 });
    expect(calls).toContain(`pr merge 12 --squash --delete-branch --match-head-commit ${SHA}`);
    expect(calls.some((c) => c.includes('update-branch'))).toBe(false);
  });

  it('starts ci, codeql, regenerate and pages after a merge', () => {
    expect(started(automerge({ files: ['docs/guide/cli.md', 'site/src/x.astro'] }).calls)).toEqual([
      'ci.yml',
      'codeql.yml',
      'regenerate.yml',
      'pages.yml',
    ]);
  });

  it('never merges a bot pull request that changes .github/ or supply-chain settings', () => {
    for (const f of [
      '.github/workflows/ci.yml',
      '.github/scripts/automerge.sh',
      '.npmrc',
      'install.sh',
    ]) {
      const { calls, out } = automerge({ files: ['crates/overfull-log/src/lib.rs', f] });
      expect(
        calls.some((c) => c.startsWith('pr merge')),
        f,
      ).toBe(false);
      expect(out, f).toContain('a person merges it');
    }
  });
});
