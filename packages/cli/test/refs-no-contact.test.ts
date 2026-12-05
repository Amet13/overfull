/**
 * In CI, lookups without a contact e-mail go to CrossRef's public pool, which rate-limits
 * shared runners: the report says so once, as an info note, and how to fix it.
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { runCheck } from '../src/check.js';
import { rules, tempDir } from './helpers.js';

const failingFetch = (async () => {
  throw new TypeError('fetch failed');
}) as typeof fetch;

function project(): string {
  const dir = tempDir();
  writeFileSync(join(dir, 'overfull.yml'), 'bib: [refs.bib]\n');
  writeFileSync(join(dir, 'refs.bib'), '@article{a, title = {A title}, doi = {10.1234/x}}\n');
  return dir;
}

const run = (env: Record<string, string>, offline = false) =>
  runCheck({
    cwd: project(),
    checks: ['references'],
    offline,
    fetch: failingFetch,
    env: { PATH: process.env.PATH, ...env },
  });

describe('refs-no-contact', () => {
  it('is an info note in CI without a contact e-mail or an OpenAlex key', async () => {
    const report = await run({ CI: 'true' });
    const note = report.checks[0]?.problems.filter((p) => p.rule === 'refs-no-contact');
    expect(note).toHaveLength(1);
    expect(note?.[0]?.severity).toBe('info');
    expect(note?.[0]?.fix).toContain('OVERFULL_MAILTO');
  });

  it('is not reported with a contact, a key, offline, or outside CI', async () => {
    for (const [env, offline] of [
      [{ CI: 'true', OVERFULL_MAILTO: 'me@example.org' }, false],
      [{ CI: 'true', OPENALEX_API_KEY: 'k' }, false],
      [{ CI: 'true' }, true],
      [{}, false],
      [{ CI: 'true', OVERFULL_MAILTO: '' }, true],
    ] as const) {
      expect(rules(await run(env, offline)), JSON.stringify(env)).not.toContain('refs-no-contact');
    }
  });

  it('an empty variable (an unset repository variable in the workflow) counts as none', async () => {
    expect(rules(await run({ CI: 'true', OVERFULL_MAILTO: '', OPENALEX_API_KEY: '' }))).toContain(
      'refs-no-contact',
    );
  });
});
