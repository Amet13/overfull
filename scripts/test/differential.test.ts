import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { expect, test } from 'vitest';

const script = resolve(import.meta.dirname, '../differential.mjs');
const run = (...args: string[]) =>
  spawnSync(process.execPath, [script, ...args], {
    encoding: 'utf8',
    env: { ...process.env, OVERFULL_BIN: '' },
  });

test('the reference build agrees with itself on a corpus case', () => {
  const r = run('--self', 'clean-document', '--formats', 'json');
  expect(r.stderr).toBe('');
  expect(r.stdout).toContain('all agree');
  expect(r.status).toBe(0);
});

test('without a binary under test the script is a usage error', () => {
  expect(run('clean-document').status).toBe(2);
});

test('a binary that disagrees fails the run', () => {
  const r = spawnSync(process.execPath, [script, 'clean-document', '--formats', 'json'], {
    encoding: 'utf8',
    env: { ...process.env, OVERFULL_BIN: 'echo' },
  });
  expect(r.status).toBe(1);
  expect(r.stderr).toContain('differs: clean-document --json');
});
