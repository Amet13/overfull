/** scripts/lockfile-prereleases.mjs and .github/scripts/prerelease-guard.sh (with a fake gh). */
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
// @ts-expect-error: a plain .mjs script without type declarations
import { addedPrereleases } from '../lockfile-prereleases.mjs';
import { fakeGh, type Route, runScript } from './fake-gh.js';

const guard = fileURLToPath(new URL('../../.github/scripts/prerelease-guard.sh', import.meta.url));
const automerge = fileURLToPath(new URL('../../.github/scripts/automerge.sh', import.meta.url));

/** The shape of the pnpm-lock.yaml diff that broke main (Dependabot, issue 127). */
const BETA_DIFF = `diff --git a/pnpm-lock.yaml b/pnpm-lock.yaml
--- a/pnpm-lock.yaml
+++ b/pnpm-lock.yaml
@@ -254,7 +254,7 @@ importers:
       '@astrojs/check':
         specifier: 0.9.12
-        version: 0.9.12(prettier@3.9.10)(typescript@6.0.3)
+        version: 0.9.12(@emnapi/runtime@2.0.0-beta.2)(prettier@3.9.10)(typescript@6.0.3)
@@ -588,6 +588,9 @@ packages:
   '@emnapi/core@1.11.3':
     resolution: {integrity: sha512-x}
+  '@emnapi/core@2.0.0-beta.2':
+    resolution: {integrity: sha512-y}
+
   '@emnapi/runtime@1.11.3':
@@ -3240,3 +3243,9 @@ snapshots:
+  '@rolldown/binding-wasm32-wasi@1.2.19':
+    dependencies:
+      '@emnapi/core': 2.0.0-beta.2
+      '@emnapi/runtime': 2.0.0-beta.2
`;

/** An ordinary update: stable versions only, and a beta that only moves in the file. */
const STABLE_DIFF = `diff --git a/pnpm-lock.yaml b/pnpm-lock.yaml
--- a/pnpm-lock.yaml
+++ b/pnpm-lock.yaml
@@ -10,7 +10,7 @@
-  vite@8.3.7:
+  vite@8.3.8:
-      get-tsconfig: 5.0.0-beta.6
+      get-tsconfig: 5.0.0-beta.6
+  '@types/node@26.6.6':
+  fast-check@4.11.0:
diff --git a/package.json b/package.json
--- a/package.json
+++ b/package.json
@@ -1 +1 @@
+    "left-pad": "2.0.0-beta.1"
`;

describe('lockfile-prereleases', () => {
  it('finds each pre-release version the diff adds', () => {
    expect(addedPrereleases(BETA_DIFF)).toEqual([
      '@emnapi/core@2.0.0-beta.2',
      '@emnapi/runtime@2.0.0-beta.2',
    ]);
  });

  it('finds none in a stable update, a moved beta, or a file other than the lock file', () => {
    expect(addedPrereleases(STABLE_DIFF)).toEqual([]);
  });

  it('knows each pre-release tag, and not a removed one', () => {
    const diff = [
      "+  'a@1.0.0-alpha.1':",
      '+  b@2.0.0-rc.3(c@1.0.0):',
      "+      'd': 3.0.0-canary.20261101",
      '+        version: 4.0.0-next.2',
      '+        version: 1.0.0(g@6.0.0-beta.2)',
      '-  e@5.0.0-beta.1:',
      '+  f@1.0.0-build.7:',
    ].join('\n');
    expect(addedPrereleases(diff)).toEqual([
      'a@1.0.0-alpha.1',
      'b@2.0.0-rc.3',
      'd@3.0.0-canary.20261101',
      'g@6.0.0-beta.2',
    ]);
  });
});

const BASE_LOCK = "packages:\n  '@emnapi/core@1.11.3':\n    resolution: {}\n";
const BETA_LOCK = `${BASE_LOCK}  '@emnapi/core@2.0.0-beta.2':\n    resolution: {}\n`;

function routes(head: string, files = ['pnpm-lock.yaml'], comments: unknown[] = []): Route[] {
  return [
    { match: '^api repos/owner/repo/pulls/12/files', out: files.map((filename) => ({ filename })) },
    { match: '^api repos/owner/repo/pulls/12$', out: { head: { sha: 'h'.repeat(40) } } },
    {
      match: '^api repos/owner/repo/compare/main\\.\\.\\.h+',
      out: { merge_base_commit: { sha: 'b'.repeat(40) }, behind_by: 0 },
    },
    { match: 'contents/pnpm-lock.yaml\\?ref=b+', out: BASE_LOCK },
    { match: 'contents/pnpm-lock.yaml\\?ref=h+', out: head },
    { match: '^api repos/owner/repo/issues/12/comments', out: comments },
  ];
}

describe.skipIf(process.platform === 'win32')('prerelease-guard.sh', () => {
  it('removes the label and comments once with the versions when the lock file gains a beta', () => {
    const gh = fakeGh(routes(BETA_LOCK));
    const res = runScript(gh, guard, ['12']);
    expect(res.code, res.out).toBe(3);
    expect(res.out).toContain('@emnapi/core@2.0.0-beta.2');
    expect(gh.calls()).toContain('pr edit 12 --remove-label automerge');
    expect(gh.calls().some((c) => c.startsWith('pr comment 12'))).toBe(true);
  });

  it('does not comment a second time', () => {
    const gh = fakeGh(
      routes(BETA_LOCK, ['pnpm-lock.yaml'], [{ body: '<!-- overfull:prerelease-guard -->' }]),
    );
    expect(runScript(gh, guard, ['12']).code).toBe(3);
    expect(gh.calls().some((c) => c.startsWith('pr comment'))).toBe(false);
  });

  it('passes a lock file without a new pre-release, and a pull request that does not change it', () => {
    const stable = fakeGh(routes(`${BASE_LOCK}  vite@8.3.8:\n    resolution: {}\n`));
    expect(runScript(stable, guard, ['12']).code).toBe(0);
    expect(stable.calls().some((c) => c.startsWith('pr '))).toBe(false);
    const other = fakeGh(routes(BETA_LOCK, ['README.md']));
    expect(runScript(other, guard, ['12']).code).toBe(0);
    expect(other.calls().some((c) => c.includes('contents/'))).toBe(false);
  });

  it('keeps automerge.sh from merging such a pull request', () => {
    const gh = fakeGh([
      {
        match: '^pr list',
        out: [
          {
            number: 12,
            headRefOid: 'h'.repeat(40),
            labels: [{ name: 'automerge' }],
            isCrossRepository: false,
            author: { login: 'app/dependabot' },
          },
        ],
      },
      { match: 'check-runs', out: { check_runs: [] } },
      ...routes(BETA_LOCK),
    ]);
    const res = runScript(gh, automerge, ['dependabot/npm', 'h'.repeat(40)]);
    expect(res.code, res.out).toBe(0);
    expect(res.out).toContain('Not merging #12');
    expect(gh.calls().some((c) => c.startsWith('pr merge'))).toBe(false);
  });
});
