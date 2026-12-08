import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { expect, test } from 'vitest';

const script = resolve(import.meta.dirname, '../contract.mjs');
const run = (bin: string) =>
  spawnSync(process.execPath, [script], {
    encoding: 'utf8',
    env: { ...process.env, OVERFULL_BIN: bin },
  });

test('the reference build keeps the v4 contract', () => {
  const bin = resolve(import.meta.dirname, '../../packages/cli/dist/bin.js');
  const r = run(`${process.execPath} ${bin}`);
  expect(r.stderr).toBe('');
  expect(r.stdout).toContain('contract holds');
  expect(r.status).toBe(0);
}, 60000);

test('a binary that is not Overfull fails the contract', () => {
  const r = run('false');
  expect(r.status).toBe(1);
  expect(r.stderr).toContain('contract: command init: --help does not exit 0');
}, 60000);
